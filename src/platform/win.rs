//! Windows : hooks bas niveau (capture), Raw Input (détection), SendInput (injection),
//! fenêtre superposée transparente (animation).

use crate::app::Runtime;
use crate::config::{self, Config};
use crate::detect::Edge;
use crate::engine::{Backend, Engine, Rect};
use crate::keymap;
use crate::net::Net;
use crate::overlay::{self, Fx};
use crate::ui::Tray;
use crate::update;
use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Input::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub type Rt = Runtime<Win>;

const TIMER_ID: usize = 1;
const FRAME_MS: u32 = 16;
const WM_APP_RUN: u32 = WM_APP + 1;
const WM_APP_QUIT: u32 = WM_APP + 2;
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const MUTEX_NAME: &str = "Local\\TraverseApp";

thread_local! {
    static RT: RefCell<Option<Rt>> = const { RefCell::new(None) };
}
static MAIN_HWND: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(null_mut());
type Job = Box<dyn FnOnce() + Send>;
static QUEUE: Mutex<Vec<Job>> = Mutex::new(Vec::new());

/// Accès à l'état. `None` si déjà emprunté (réentrance) : on ignore alors l'évènement.
pub fn with_rt<R>(f: impl FnOnce(&mut Rt) -> R) -> Option<R> {
    RT.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

/// Exécute `f` sur le thread principal (depuis n'importe quel thread).
pub fn run_on_main(f: impl FnOnce() + Send + 'static) {
    QUEUE.lock().unwrap().push(Box::new(f));
    unsafe { PostMessageW(MAIN_HWND.load(Ordering::Relaxed), WM_APP_RUN, 0, 0) };
}

pub fn quit() {
    unsafe { PostMessageW(MAIN_HWND.load(Ordering::Relaxed), WM_APP_QUIT, 0, 0) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn message_box(text: &str) {
    let (t, c) = (wide(text), wide("Traverse"));
    unsafe { MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONINFORMATION) };
}

// ---------------------------------------------------------------- installation

fn install_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| config::dir());
    base.join("Programs").join("Traverse")
}

fn install_path() -> PathBuf {
    install_dir().join("Traverse.exe")
}

pub fn autostart_enabled() -> bool {
    let (key, name) = (wide(RUN_KEY), wide("Traverse"));
    let mut size = 0u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), &mut size)
            == ERROR_SUCCESS
    }
}

pub fn set_autostart(on: bool) {
    let (key, name) = (wide(RUN_KEY), wide("Traverse"));
    unsafe {
        if on {
            let value = wide(&format!("\"{}\"", install_path().display()));
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr() as *const _,
                (value.len() * 2) as u32,
            );
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr());
        }
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    let n = |p: &Path| p.to_string_lossy().to_lowercase().replace('/', "\\");
    n(a) == n(b)
}

fn mutex_exists() -> bool {
    let name = wide(MUTEX_NAME);
    unsafe {
        let h = CreateMutexW(null(), 0, name.as_ptr());
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        if !h.is_null() {
            CloseHandle(h);
        }
        exists
    }
}

/// Premier lancement depuis "Téléchargements" : copie dans %LOCALAPPDATA%\Programs\Traverse,
/// active le démarrage auto et relance depuis là. Renvoie vrai si ce processus doit s'arrêter.
fn ensure_installed() -> bool {
    let Ok(me) = std::env::current_exe() else { return false };
    let target = install_path();
    if same_path(&me, &target) || std::env::args().any(|a| a == "--portable") {
        return false;
    }
    if mutex_exists() {
        // Déjà lancé : on ouvre simplement les réglages.
        crate::ctl::request("open-settings");
        return true;
    }
    let _ = std::fs::create_dir_all(install_dir());
    if let Err(e) = std::fs::copy(&me, &target) {
        message_box(&format!("Installation impossible : {e}"));
        return true;
    }
    set_autostart(true);
    let _ = std::process::Command::new(&target).spawn();
    true
}

/// Remplace l'exe en cours (Windows autorise à renommer un exe lancé) puis relance.
pub fn install_update(file: &Path) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let old = me.with_extension("old");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&me, &old).map_err(|e| format!("renommage : {e}"))?;
    if let Err(e) = std::fs::copy(file, &me) {
        let _ = std::fs::rename(&old, &me);
        return Err(format!("copie : {e}"));
    }
    std::process::Command::new(&me).arg("--after-update").spawn().map_err(|e| e.to_string())?;
    quit();
    Ok(())
}

pub fn input_allowed() -> bool {
    true
}

/// Sur Windows, la capture d'écran ne demande pas d'autorisation.
pub fn screen_capture_allowed() -> bool {
    true
}

pub fn request_screen_capture() {}

// ---------------------------------------------------------------- presse-papier

mod clip {
    use windows_sys::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
    use windows_sys::Win32::System::DataExchange::*;
    use windows_sys::Win32::System::Memory::*;

    const CF_UNICODETEXT: u32 = 13;

    /// Ouvre le presse-papier (réessaie : une autre appli peut l'avoir ouvert).
    unsafe fn open() -> bool {
        for _ in 0..10 {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        false
    }

    pub fn change_count() -> u64 {
        unsafe { GetClipboardSequenceNumber() as u64 }
    }

    pub fn text() -> Option<String> {
        unsafe {
            if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 || !open() {
                return None;
            }
            let mut out = None;
            let h: HANDLE = GetClipboardData(CF_UNICODETEXT);
            if !h.is_null() {
                let p = GlobalLock(h as HGLOBAL) as *const u16;
                if !p.is_null() {
                    let max = GlobalSize(h as HGLOBAL) / 2;
                    let mut n = 0;
                    while n < max && *p.add(n) != 0 {
                        n += 1;
                    }
                    out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
                    GlobalUnlock(h as HGLOBAL);
                }
            }
            CloseClipboard();
            out
        }
    }

    pub fn set_text(text: &str) {
        let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        unsafe {
            let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
            if mem.is_null() {
                return;
            }
            let p = GlobalLock(mem) as *mut u16;
            if p.is_null() {
                GlobalFree(mem);
                return;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
            GlobalUnlock(mem);
            if !open() {
                GlobalFree(mem);
                return;
            }
            EmptyClipboard();
            // En cas de succès, le système devient propriétaire de la mémoire.
            if SetClipboardData(CF_UNICODETEXT, mem as HANDLE).is_null() {
                GlobalFree(mem);
            }
            CloseClipboard();
        }
    }
}

/// Compteur qui change à chaque copie (pas besoin de lire le contenu).
pub fn clipboard_change_count() -> u64 {
    clip::change_count()
}

/// Texte actuellement dans le presse-papier, s'il y en a.
pub fn clipboard_text() -> Option<String> {
    clip::text()
}

pub fn set_clipboard_text(text: &str) {
    clip::set_text(text)
}

/// Ouvre la fenêtre de réglages (processus séparé), ou la ramène devant si déjà ouverte.
pub fn open_settings() {
    open_settings_page(false);
}

fn open_settings_page(devices: bool) {
    let title = wide(crate::settings::WINDOW_TITLE);
    unsafe {
        let h = FindWindowW(null(), title.as_ptr());
        if !h.is_null() {
            ShowWindow(h, SW_RESTORE);
            SetForegroundWindow(h);
            return;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut cmd = std::process::Command::new(exe);
        cmd.arg("--settings");
        if devices {
            cmd.arg("--devices");
        }
        let _ = cmd.spawn();
    }
}

// ---------------------------------------------------------------- écran

fn cursor_pos() -> POINT {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    p
}

fn rect(r: RECT) -> Rect {
    Rect { l: r.left, t: r.top, r: r.right, b: r.bottom }
}

fn monitor_rect(p: (i32, i32)) -> RECT {
    unsafe {
        let m = MonitorFromPoint(POINT { x: p.0, y: p.1 }, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(m, &mut mi);
        mi.rcMonitor
    }
}

fn virtual_rect() -> RECT {
    unsafe {
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        RECT {
            left: x,
            top: y,
            right: x + GetSystemMetrics(SM_CXVIRTUALSCREEN),
            bottom: y + GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}

fn on_screen(x: i32, y: i32) -> bool {
    unsafe { !MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL).is_null() }
}

// ---------------------------------------------------------------- backend

pub struct Win {
    overlay: HWND,
    overlay_visible: bool,
    blank: HWND,
    mem_dc: HDC,
    dib: HBITMAP,
    bits: *mut u32,
    ov: (i32, i32),
    mouse_hook: HHOOK,
    kb_hook: HHOOK,
    center: POINT,
    capturing: bool,
    /// Capture de l'écran sous l'overlay (pour la déformation).
    cap_dc: HDC,
    cap_dib: HBITMAP,
    cap_bits: *mut u32,
    /// L'overlay est exclu des captures (Windows 10 2004+) : on peut capturer à chaque image.
    live_capture: bool,
    last_pos: (i32, i32),
}

impl Win {
    fn ensure_surface(&mut self, w: i32, h: i32) {
        if self.ov == (w, h) && !self.bits.is_null() {
            return;
        }
        unsafe {
            if !self.dib.is_null() {
                DeleteObject(self.dib);
            }
            let mut bmi: BITMAPINFO = zeroed();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h; // de haut en bas
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            let mut bits: *mut core::ffi::c_void = null_mut();
            self.dib = CreateDIBSection(self.mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            SelectObject(self.mem_dc, self.dib);
            self.bits = bits as *mut u32;
            if !self.cap_dib.is_null() {
                DeleteObject(self.cap_dib);
            }
            let mut cbits: *mut core::ffi::c_void = null_mut();
            self.cap_dib = CreateDIBSection(self.cap_dc, &bmi, DIB_RGB_COLORS, &mut cbits, null_mut(), 0);
            SelectObject(self.cap_dc, self.cap_dib);
            self.cap_bits = cbits as *mut u32;
        }
        self.ov = (w, h);
    }

    fn send_input(inputs: &[INPUT]) {
        unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) };
    }

    fn mouse_input(dx: i32, dy: i32, data: i32, flags: u32) -> INPUT {
        let mut i: INPUT = unsafe { zeroed() };
        i.r#type = INPUT_MOUSE;
        i.Anonymous.mi = MOUSEINPUT { dx, dy, mouseData: data as _, dwFlags: flags, time: 0, dwExtraInfo: 0 };
        i
    }
}

impl Drop for Win {
    fn drop(&mut self) {
        self.set_capture(false);
    }
}

impl Backend for Win {
    fn cursor(&self) -> (i32, i32) {
        let p = cursor_pos();
        (p.x, p.y)
    }

    fn warp(&mut self, p: (i32, i32)) {
        unsafe { SetCursorPos(p.0, p.1) };
    }

    fn screen_at(&self, p: (i32, i32)) -> Rect {
        rect(monitor_rect(p))
    }

    fn desktop(&self) -> Rect {
        rect(virtual_rect())
    }

    fn at_outer_edge(&self, edge: Edge, p: (i32, i32)) -> bool {
        let m = monitor_rect(p);
        let (x, y) = p;
        match edge {
            Edge::Right => x >= m.right - 1 && !on_screen(m.right, y),
            Edge::Left => x <= m.left && !on_screen(m.left - 1, y),
            Edge::Bottom => y >= m.bottom - 1 && !on_screen(x, m.bottom),
            Edge::Top => y <= m.top && !on_screen(x, m.top - 1),
        }
    }

    fn input_free(&self) -> bool {
        unsafe {
            let mut ci: CURSORINFO = zeroed();
            ci.cbSize = size_of::<CURSORINFO>() as u32;
            if GetCursorInfo(&mut ci) == 0 || ci.flags & CURSOR_SHOWING == 0 {
                return false;
            }
            let mut clip: RECT = zeroed();
            GetClipCursor(&mut clip);
            let v = virtual_rect();
            clip.left <= v.left && clip.top <= v.top && clip.right >= v.right && clip.bottom >= v.bottom
        }
    }

    fn set_capture(&mut self, on: bool) {
        if on == self.capturing {
            return;
        }
        self.capturing = on;
        unsafe {
            if on {
                let m = monitor_rect(self.cursor());
                self.center = POINT { x: (m.left + m.right) / 2, y: (m.top + m.bottom) / 2 };
                let hinst = GetModuleHandleW(null());
                self.mouse_hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hinst, 0);
                self.kb_hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_proc), hinst, 0);
                // Curseur parqué au centre, sous une fenêtre quasi invisible qui le cache.
                SetWindowPos(
                    self.blank,
                    HWND_TOPMOST,
                    self.center.x - 32,
                    self.center.y - 32,
                    64,
                    64,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                SetCursorPos(self.center.x, self.center.y);
            } else {
                if !self.mouse_hook.is_null() {
                    UnhookWindowsHookEx(self.mouse_hook);
                }
                if !self.kb_hook.is_null() {
                    UnhookWindowsHookEx(self.kb_hook);
                }
                self.mouse_hook = null_mut();
                self.kb_hook = null_mut();
                ShowWindow(self.blank, SW_HIDE);
            }
        }
    }

    fn inject_motion(&mut self, dx: i32, dy: i32) {
        let c = cursor_pos();
        let (mut x, mut y) = (c.x + dx, c.y + dy);
        if !on_screen(x, y) {
            let m = monitor_rect((c.x, c.y));
            x = x.clamp(m.left, m.right - 1);
            y = y.clamp(m.top, m.bottom - 1);
        }
        let v = virtual_rect();
        let nx = ((x - v.left) as i64 * 65535 / (v.right - v.left - 1).max(1) as i64) as i32;
        let ny = ((y - v.top) as i64 * 65535 / (v.bottom - v.top - 1).max(1) as i64) as i32;
        Self::send_input(&[Self::mouse_input(
            nx,
            ny,
            0,
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        )]);
    }

    fn inject_button(&mut self, button: u8, down: bool) {
        let (flags, data) = match (button, down) {
            (0, true) => (MOUSEEVENTF_LEFTDOWN, 0),
            (0, false) => (MOUSEEVENTF_LEFTUP, 0),
            (1, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
            (1, false) => (MOUSEEVENTF_RIGHTUP, 0),
            (2, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
            (2, false) => (MOUSEEVENTF_MIDDLEUP, 0),
            (3, d) => (if d { MOUSEEVENTF_XDOWN } else { MOUSEEVENTF_XUP }, 1),
            (4, d) => (if d { MOUSEEVENTF_XDOWN } else { MOUSEEVENTF_XUP }, 2),
            _ => return,
        };
        Self::send_input(&[Self::mouse_input(0, 0, data, flags)]);
    }

    fn inject_wheel(&mut self, dx: i32, dy: i32) {
        if dy != 0 {
            Self::send_input(&[Self::mouse_input(0, 0, dy, MOUSEEVENTF_WHEEL)]);
        }
        if dx != 0 {
            Self::send_input(&[Self::mouse_input(0, 0, dx, MOUSEEVENTF_HWHEEL)]);
        }
    }

    fn inject_key(&mut self, hid: u16, down: bool) {
        let Some(scan) = keymap::win_from_hid(hid) else { return };
        let mut flags = KEYEVENTF_SCANCODE;
        if scan & 0xFF00 == 0xE000 {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if !down {
            flags |= KEYEVENTF_KEYUP;
        }
        let mut i: INPUT = unsafe { zeroed() };
        i.r#type = INPUT_KEYBOARD;
        i.Anonymous.ki = KEYBDINPUT { wVk: 0, wScan: scan & 0xFF, dwFlags: flags, time: 0, dwExtraInfo: 0 };
        Self::send_input(&[i]);
    }

    fn show_fx(&mut self, fx: Option<(Fx, Edge, (i32, i32))>) {
        let Some((fx, edge, at)) = fx else {
            if self.overlay_visible {
                unsafe { ShowWindow(self.overlay, SW_HIDE) };
                self.overlay_visible = false;
            }
            return;
        };
        let (w, h) = overlay::size(edge);
        self.ensure_surface(w, h);
        let m = monitor_rect(at);
        let (x, y) = match edge {
            Edge::Right => (m.right - w, (at.1 - h / 2).clamp(m.top, m.bottom - h)),
            Edge::Left => (m.left, (at.1 - h / 2).clamp(m.top, m.bottom - h)),
            Edge::Bottom => ((at.0 - w / 2).clamp(m.left, m.right - w), m.bottom - h),
            Edge::Top => ((at.0 - w / 2).clamp(m.left, m.right - w), m.top),
        };
        // Capture de ce qu'il y a sous l'overlay, pour le déformer.
        if self.live_capture || !self.overlay_visible || self.last_pos != (x, y) {
            if self.live_capture || !self.overlay_visible {
                unsafe {
                    let screen = GetDC(null_mut());
                    BitBlt(self.cap_dc, 0, 0, w, h, screen, x, y, SRCCOPY | CAPTUREBLT);
                    ReleaseDC(null_mut(), screen);
                }
            }
            self.last_pos = (x, y);
        }
        let buf = unsafe { std::slice::from_raw_parts_mut(self.bits, (w * h) as usize) };
        let src = unsafe { std::slice::from_raw_parts(self.cap_bits, (w * h) as usize) };
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        let s0 = if edge.is_vertical() { at.1 - (y + h / 2) } else { at.0 - (x + w / 2) };
        overlay::render(
            buf,
            &overlay::Frame { w, h, edge, fx, t: (t.as_millis() % 100_000) as f32 / 1000.0, s0: s0 as f32, scale: 1.0, src: Some(src) },
        );
        unsafe {
            let dst = POINT { x, y };
            let size = SIZE { cx: w, cy: h };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(self.overlay, null_mut(), &dst, &size, self.mem_dc, &src, 0, &blend, ULW_ALPHA);
            if !self.overlay_visible {
                ShowWindow(self.overlay, SW_SHOWNOACTIVATE);
                self.overlay_visible = true;
            }
        }
    }

    fn set_panic_hotkey(&mut self, on: bool, mods: u8, hid: u16) {
        unsafe {
            UnregisterHotKey(self.overlay, 1);
            if !on {
                return;
            }
            let Some(scan) = keymap::win_from_hid(hid) else { return };
            let vk = MapVirtualKeyW(scan as u32, MAPVK_VSC_TO_VK_EX);
            let mut m = MOD_NOREPEAT;
            if mods & 1 != 0 {
                m |= MOD_CONTROL;
            }
            if mods & 2 != 0 {
                m |= MOD_ALT;
            }
            if mods & 4 != 0 {
                m |= MOD_SHIFT;
            }
            if mods & 8 != 0 {
                m |= MOD_WIN;
            }
            if RegisterHotKey(self.overlay, 1, m, vk) == 0 {
                config::log("touche panique locale indisponible (déjà prise par une autre appli)");
            }
        }
    }

    fn set_ticking(&mut self, on: bool) {
        unsafe {
            if on {
                SetTimer(self.overlay, TIMER_ID, FRAME_MS, None);
            } else {
                KillTimer(self.overlay, TIMER_ID);
            }
        }
    }
}

// ---------------------------------------------------------------- callbacks Win32

unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let ms = &*(lp as *const MSLLHOOKSTRUCT);
        if ms.flags & LLMHF_INJECTED == 0 {
            let swallow = with_rt(|rt| {
                let e = &mut rt.engine;
                let x = (ms.mouseData >> 16) as u16;
                let r = match wp as u32 {
                    WM_MOUSEMOVE => {
                        let c = rt.backend.center;
                        e.on_captured_motion(ms.pt.x - c.x, ms.pt.y - c.y);
                        true
                    }
                    WM_LBUTTONDOWN => e.on_captured_button(0, true),
                    WM_LBUTTONUP => e.on_captured_button(0, false),
                    WM_RBUTTONDOWN => e.on_captured_button(1, true),
                    WM_RBUTTONUP => e.on_captured_button(1, false),
                    WM_MBUTTONDOWN => e.on_captured_button(2, true),
                    WM_MBUTTONUP => e.on_captured_button(2, false),
                    WM_XBUTTONDOWN => e.on_captured_button(if x == 2 { 4 } else { 3 }, true),
                    WM_XBUTTONUP => e.on_captured_button(if x == 2 { 4 } else { 3 }, false),
                    WM_MOUSEWHEEL => e.on_captured_wheel(0, x as i16 as i32),
                    WM_MOUSEHWHEEL => e.on_captured_wheel(x as i16 as i32, 0),
                    _ => rt.backend.capturing,
                };
                rt.after();
                r
            });
            if swallow == Some(true) {
                return 1;
            }
        }
    }
    CallNextHookEx(null_mut(), code, wp, lp)
}

unsafe extern "system" fn kb_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let kb = &*(lp as *const KBDLLHOOKSTRUCT);
        if kb.flags & LLKHF_INJECTED == 0 {
            let down = matches!(wp as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let ext = if kb.flags & LLKHF_EXTENDED != 0 { 0xE000 } else { 0 };
            let scan = (kb.scanCode as u16 & 0xFF) | ext;
            let swallow = with_rt(|rt| match keymap::hid_from_win(scan) {
                Some(hid) => rt.on_captured_key(hid, down),
                None => rt.backend.capturing, // touche inconnue : avalée pendant le pilotage
            });
            if swallow == Some(true) {
                return 1;
            }
        }
    }
    CallNextHookEx(null_mut(), code, wp, lp)
}

unsafe extern "system" fn main_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_INPUT => {
            let mut raw: RAWINPUT = zeroed();
            let mut size = size_of::<RAWINPUT>() as u32;
            let got = GetRawInputData(
                lp as HRAWINPUT,
                RID_INPUT,
                &mut raw as *mut _ as *mut _,
                &mut size,
                size_of::<RAWINPUTHEADER>() as u32,
            );
            if got != u32::MAX && raw.header.dwType == RIM_TYPEMOUSE {
                let m = raw.data.mouse;
                // Bit 0 = mouvement absolu (tablette, bureau à distance) : ignoré.
                if m.usFlags & 1 == 0 && (m.lLastX != 0 || m.lLastY != 0) {
                    with_rt(|rt| {
                        if !rt.backend.capturing {
                            rt.on_local_motion(m.lLastX, m.lLastY);
                        }
                    });
                }
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_TIMER => {
            with_rt(|rt| rt.on_tick());
            0
        }
        WM_HOTKEY => {
            with_rt(|rt| {
                rt.engine.local_panic(&mut rt.backend);
                rt.after();
            });
            0
        }
        WM_APP_RUN => {
            let jobs = std::mem::take(&mut *QUEUE.lock().unwrap());
            for j in jobs {
                j();
            }
            0
        }
        WM_APP_QUIT => {
            // Rend la main (hooks retirés, icône supprimée) avant de sortir.
            let rt = RT.with(|r| r.try_borrow_mut().ok().and_then(|mut g| g.take()));
            drop(rt);
            PostQuitMessage(0);
            0
        }
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn blank_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_SETCURSOR {
        SetCursor(null_mut());
        return 1;
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

// ---------------------------------------------------------------- démarrage

pub fn main() {
    if std::env::args().any(|a| a == "--settings") {
        let name = wide("Local\\TraverseSettings");
        unsafe {
            CreateMutexW(null(), 0, name.as_ptr());
            if GetLastError() == ERROR_ALREADY_EXISTS {
                open_settings();
                return;
            }
        }
        crate::settings::run();
        return;
    }
    if ensure_installed() {
        return;
    }
    let first_run = !config::dir().join("config.txt").exists();
    let after_update = std::env::args().any(|a| a == "--after-update");
    unsafe {
        // Une seule instance. Après une mise à jour, on attend que l'ancienne se ferme.
        let name = wide(MUTEX_NAME);
        let mut tries = 0;
        let _mutex = loop {
            let h = CreateMutexW(null(), 0, name.as_ptr());
            if GetLastError() != ERROR_ALREADY_EXISTS {
                break h;
            }
            CloseHandle(h);
            tries += 1;
            if !after_update || tries > 50 {
                crate::ctl::request("open-settings");
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        };
        if let Ok(me) = std::env::current_exe() {
            let _ = std::fs::remove_file(me.with_extension("old"));
        }

        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let hinst = GetModuleHandleW(null());
        let main_class = wide("TraverseOverlay");
        let blank_class = wide("TraverseBlank");
        let mut wc: WNDCLASSW = zeroed();
        wc.hInstance = hinst;
        wc.lpfnWndProc = Some(main_proc);
        wc.lpszClassName = main_class.as_ptr();
        RegisterClassW(&wc);
        wc.lpfnWndProc = Some(blank_proc);
        wc.lpszClassName = blank_class.as_ptr();
        RegisterClassW(&wc);

        let title = wide("Traverse");
        let overlay = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            main_class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        let blank = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            blank_class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            64,
            64,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        SetLayeredWindowAttributes(blank, 0, 1, LWA_ALPHA);
        // WDA_EXCLUDEFROMCAPTURE : l'overlay n'apparaît pas dans ses propres captures.
        let live_capture = SetWindowDisplayAffinity(overlay, 0x11) != 0;
        config::log(&format!("capture en direct de l'écran : {live_capture}"));
        MAIN_HWND.store(overlay, Ordering::Relaxed);

        // Mouvements bruts de la souris, même sans le focus.
        let rid = RAWINPUTDEVICE { usUsagePage: 0x01, usUsage: 0x02, dwFlags: RIDEV_INPUTSINK, hwndTarget: overlay };
        RegisterRawInputDevices(&rid, 1, size_of::<RAWINPUTDEVICE>() as u32);

        let cfg = Config::load();
        config::log(&format!("démarrage v{} ({})", env!("CARGO_PKG_VERSION"), cfg.name));
        let tray = match Tray::new() {
            Ok(t) => Some(t),
            Err(e) => {
                config::log(&format!("icône impossible : {e}"));
                None
            }
        };
        let mut engine = Engine::new(cfg);
        match Net::start(&engine.cfg, |ev| run_on_main(move || {
            with_rt(|rt| rt.on_net(ev));
        })) {
            Ok(n) => engine.net = Some(n),
            Err(e) => {
                config::log(&format!("réseau impossible : {e}"));
                message_box(&format!("Réseau indisponible (port UDP {} occupé ?) : {e}", crate::proto::PORT));
            }
        }

        let backend = Win {
            overlay,
            overlay_visible: false,
            blank,
            mem_dc: CreateCompatibleDC(null_mut()),
            dib: null_mut(),
            bits: null_mut(),
            ov: (0, 0),
            mouse_hook: null_mut(),
            kb_hook: null_mut(),
            center: POINT { x: 0, y: 0 },
            capturing: false,
            cap_dc: CreateCompatibleDC(null_mut()),
            cap_dib: null_mut(),
            cap_bits: null_mut(),
            live_capture,
            last_pos: (i32::MIN, 0),
        };
        RT.with(|r| *r.borrow_mut() = Some(Runtime { engine, backend, tray }));
        with_rt(|rt| rt.after());

        tray_icon::menu::MenuEvent::set_event_handler(Some(std::sync::Arc::new(|e: tray_icon::menu::MenuEvent| {
            run_on_main(move || {
                with_rt(|rt| rt.on_menu(e.id));
            });
        })));
        crate::app::start_control();
        update::spawn_auto();
        if first_run {
            open_settings_page(true);
        }

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
