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
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Input::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub type Rt = Runtime<Win>;

const TIMER_ID: usize = 1;
const MOTION_TIMER_ID: usize = 2;
const FRAME_MS: u32 = 16;
const WM_APP_RUN: u32 = WM_APP + 1;
const WM_APP_QUIT: u32 = WM_APP + 2;
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const MUTEX_NAME: &str = "Local\\TraverseApp";

thread_local! {
    static RT: RefCell<Option<Rt>> = const { RefCell::new(None) };
}
static MAIN_HWND: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(null_mut());
static MOTION_FLUSH: AtomicBool = AtomicBool::new(false);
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

/// Relance Traverse pour une petite fenêtre (question, choix de fichiers, bulle) : chaque
/// fenêtre vit dans son propre processus et disparaît une fois fermée.
fn run_self(args: &[&str], wait: bool) -> Option<std::process::ExitStatus> {
    let me = std::env::current_exe().ok()?;
    let mut cmd = std::process::Command::new(me);
    cmd.args(args);
    if wait {
        cmd.status().ok()
    } else {
        cmd.spawn().ok();
        None
    }
}

/// Message avec un bouton OK, au style de Traverse.
fn message_box(text: &str) {
    run_self(&["--dialog", text, crate::i18n::tr("OK"), ""], true);
}

// ---------------------------------------------------------------- installation

const UNINSTALL_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Traverse";

/// Lance une commande PowerShell sans fenêtre et attend la fin.
fn powershell(script: &str) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

/// Ferme les autres processus « Traverse.exe » (petites fenêtres restées ouvertes, ancienne
/// version bloquée) : ils peuvent retenir le port réseau ou le fichier à remplacer.
/// À n'appeler qu'une fois l'instance principale précédente terminée ou remplacée.
fn kill_others(exe: &Path) {
    use std::os::windows::process::CommandExt;
    let Some(name) = exe.file_name() else { return };
    let _ = std::process::Command::new("taskkill")
        .args(["/F", "/FI", &format!("PID ne {}", std::process::id()), "/IM"])
        .arg(name)
        .creation_flags(0x0800_0000)
        .output();
    // Le temps que Windows libère leurs fichiers et leurs ports.
    std::thread::sleep(std::time::Duration::from_millis(400));
}

/// Note dans le journal qui tient le port, et les ports réservés par Windows.
fn log_port_owner() {
    use std::os::windows::process::CommandExt;
    let run = |exe: &str, args: &[&str]| {
        std::process::Command::new(exe).args(args).creation_flags(0x0800_0000).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    };
    let port = format!(":{} ", crate::proto::PORT);
    for l in run("netstat", &["-ano", "-p", "UDP"]).lines().filter(|l| l.contains(&port)) {
        let pid = l.split_whitespace().last().unwrap_or("");
        let who = run("tasklist", &["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"]);
        config::log(&format!("port occupé : {} → {}", l.trim(), who.trim()));
    }
    let reserved: Vec<String> = run("netsh", &["int", "ipv4", "show", "excludedportrange", "protocol=udp"])
        .lines()
        .filter(|l| l.trim_start().starts_with(|c: char| c.is_ascii_digit()))
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join("-"))
        .collect();
    config::log(&format!("ports réservés par Windows : {}", reserved.join(", ")));
}

fn ps_quote(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', "''"))
}

fn set_reg_str(key: &str, name: &str, value: &str) {
    let (k, n, v) = (wide(key), wide(name), wide(value));
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), REG_SZ, v.as_ptr() as *const _, (v.len() * 2) as u32);
    }
}

fn set_reg_dword(key: &str, name: &str, value: u32) {
    let (k, n) = (wide(key), wide(name));
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), REG_DWORD, &value as *const u32 as *const _, 4);
    }
}

/// Appli "comme les autres" : raccourcis menu Démarrer + Bureau, et entrée dans
/// Paramètres › Applications installées (avec Désinstaller). Refait à chaque démarrage
/// pour que la version affichée suive les mises à jour.
fn register_app(first_install: bool) {
    register_app_with(first_install, true);
}

fn register_app_with(first_install: bool, want_desktop: bool) {
    let exe = install_path();
    let exe_s = exe.display().to_string();
    set_reg_str(UNINSTALL_KEY, "DisplayName", "Traverse");
    set_reg_str(UNINSTALL_KEY, "DisplayVersion", env!("CARGO_PKG_VERSION"));
    set_reg_str(UNINSTALL_KEY, "Publisher", "NeyRox");
    set_reg_str(UNINSTALL_KEY, "DisplayIcon", &exe_s);
    set_reg_str(UNINSTALL_KEY, "InstallLocation", &install_dir().display().to_string());
    set_reg_str(UNINSTALL_KEY, "UninstallString", &format!("\"{exe_s}\" --uninstall"));
    set_reg_dword(UNINSTALL_KEY, "NoModify", 1);
    set_reg_dword(UNINSTALL_KEY, "NoRepair", 1);
    let size_kb = std::fs::metadata(&exe).map(|m| (m.len() / 1024) as u32).unwrap_or(0);
    set_reg_dword(UNINSTALL_KEY, "EstimatedSize", size_kb);

    let appdata = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default();
    let programs = appdata.join("Microsoft\\Windows\\Start Menu\\Programs");
    let start_lnk = programs.join("Traverse.lnk");
    // Clic droit › Envoyer vers › Traverse.
    let sendto = appdata.join("Microsoft\\Windows\\SendTo\\Traverse.lnk");
    if !sendto.exists() {
        powershell(&format!(
            "$s = (New-Object -ComObject WScript.Shell).CreateShortcut({}); $s.TargetPath = {}; $s.Arguments = '--send'; $s.IconLocation = {}; $s.Save()",
            ps_quote(&sendto),
            ps_quote(&exe),
            ps_quote(&exe)
        ));
    }
    // Raccourci Bureau seulement à la 1re installation (si on le supprime, il ne revient pas).
    let first_install = first_install || !start_lnk.exists();
    let desktop = if first_install && want_desktop { "[Environment]::GetFolderPath('Desktop') + '\\Traverse.lnk'".to_string() } else { String::new() };
    if start_lnk.exists() && desktop.is_empty() {
        return;
    }
    let mut targets = vec![ps_quote(&start_lnk)];
    if !desktop.is_empty() {
        targets.push(format!("({desktop})"));
    }
    let script = format!(
        "$w = New-Object -ComObject WScript.Shell; foreach ($l in @({})) {{ $s = $w.CreateShortcut($l); $s.TargetPath = {}; $s.WorkingDirectory = {}; $s.IconLocation = {}; $s.Description = 'Une souris et un clavier pour plusieurs ordinateurs'; $s.Save() }}",
        targets.join(", "),
        ps_quote(&exe),
        ps_quote(&install_dir()),
        ps_quote(&exe),
    );
    powershell(&script);
}

/// Un seul lancement au démarrage : retire les autres entrées qui lancent un Traverse
/// (anciennes copies, raccourcis du dossier Démarrage), garde la nôtre à jour.
fn clean_autostart() {
    unsafe {
        let key = wide(RUN_KEY);
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, KEY_READ | KEY_SET_VALUE, &mut hkey) == ERROR_SUCCESS {
            let mut stale: Vec<Vec<u16>> = Vec::new();
            let mut i = 0;
            loop {
                let mut name = [0u16; 256];
                let mut name_len = name.len() as u32;
                let mut data = [0u8; 2048];
                let mut data_len = data.len() as u32;
                let mut ty = 0u32;
                let r = RegEnumValueW(hkey, i, name.as_mut_ptr(), &mut name_len, null(), &mut ty, data.as_mut_ptr(), &mut data_len);
                if r != ERROR_SUCCESS {
                    break;
                }
                i += 1;
                let n = String::from_utf16_lossy(&name[..name_len as usize]);
                let words: Vec<u16> = data[..data_len as usize].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                let v = String::from_utf16_lossy(&words).to_lowercase();
                if n != "Traverse" && v.contains("traverse") && v.contains(".exe") {
                    stale.push(name[..=name_len as usize].to_vec());
                }
            }
            for n in stale {
                config::log(&format!("démarrage en double retiré : {}", String::from_utf16_lossy(&n[..n.len() - 1])));
                RegDeleteValueW(hkey, n.as_ptr());
            }
            RegCloseKey(hkey);
        }
    }
    let startup = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join("Microsoft\\Windows\\Start Menu\\Programs\\Startup");
    if let Ok(rd) = std::fs::read_dir(&startup) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if n.contains("traverse") && n.ends_with(".lnk") {
                config::log(&format!("raccourci de démarrage en double retiré : {n}"));
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    if autostart_enabled() {
        set_autostart(true); // ajoute --autostart aux anciennes entrées
    }
}

/// Traverse.exe --uninstall : retire tout (réglages gardés dans %APPDATA%\Traverse).
fn uninstall() {
    let yes = run_self(
        &["--dialog", crate::i18n::tr("Uninstall Traverse from this computer?"), crate::i18n::tr("Uninstall"), crate::i18n::tr("Cancel")],
        true,
    );
    if !yes.is_some_and(|s| s.success()) {
        return;
    }
    // Arrêter l'instance en cours.
    crate::ctl::request("quit");
    std::thread::sleep(std::time::Duration::from_millis(1500));
    set_autostart(false);
    let k = wide(UNINSTALL_KEY);
    unsafe {
        RegDeleteTreeW(HKEY_CURRENT_USER, k.as_ptr());
    }
    let programs = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join("Microsoft\\Windows\\Start Menu\\Programs");
    let _ = std::fs::remove_file(programs.join("Traverse.lnk"));
    let _ = std::fs::remove_file(
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join("Microsoft\\Windows\\SendTo\\Traverse.lnk"),
    );
    powershell("Remove-Item -LiteralPath ([Environment]::GetFolderPath('Desktop') + '\\Traverse.lnk') -ErrorAction SilentlyContinue");
    // L'exe en cours ne peut pas s'effacer lui-même : un cmd le fait une fois qu'on a quitté.
    use std::os::windows::process::CommandExt;
    let dir = install_dir();
    let _ = std::process::Command::new("cmd")
        .args(["/C", &format!("ping -n 3 127.0.0.1 >nul & rmdir /s /q \"{}\"", dir.display())])
        .creation_flags(0x0800_0000)
        .spawn();
    message_box(crate::i18n::tr("Traverse has been uninstalled."));
}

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
            let value = wide(&format!("\"{}\" --autostart", install_path().display()));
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
        // Une version plus ancienne tourne déjà (fichier téléchargé ouvert à la main) : on
        // l'arrête, et on prend sa place. Sinon, on montre simplement ses réglages.
        let running = crate::ctl::request("status")
            .and_then(|s| s.lines().find_map(|l| l.strip_prefix("version=")).and_then(crate::proto::version_code));
        let mine = crate::proto::app_version_code();
        if running.is_none_or(|v| v >= mine) {
            if !std::env::args().any(|a| a == "--autostart") {
                crate::ctl::request("open-settings");
            }
            return true;
        }
        config::log(&format!("version {} en cours : remplacée par {}", running.map(crate::proto::version_text).unwrap_or_default(), env!("CARGO_PKG_VERSION")));
        crate::ctl::request("quit");
        for _ in 0..50 {
            if !mutex_exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    // Une petite fenêtre de l'ancienne version empêcherait de remplacer le fichier.
    kill_others(&target);
    // Sans fenêtre (--silent) : installation directe, comme avant.
    if std::env::args().any(|a| a == "--silent") {
        if let Err(e) = install_to(&me, true, true) {
            message_box(&crate::i18n::trf("Installation failed: {}", &[&e]));
            return true;
        }
        let _ = std::process::Command::new(&target).spawn();
        return true;
    }
    let me2 = me.clone();
    crate::settings::run_installer(
        std::sync::Arc::new(move |autostart, desktop| install_to(&me2, autostart, desktop)),
        std::sync::Arc::new(|| {
            let _ = std::process::Command::new(install_path()).spawn();
        }),
    );
    true
}

/// Copie l'exe à sa place, démarrage avec Windows au choix, raccourcis.
fn install_to(me: &Path, autostart: bool, desktop: bool) -> Result<(), String> {
    std::fs::create_dir_all(install_dir()).map_err(|e| e.to_string())?;
    std::fs::copy(me, install_path()).map_err(|e| e.to_string())?;
    set_autostart(autostart);
    register_app_with(true, desktop);
    config::log(&format!("installé (démarrage auto : {autostart}, raccourci Bureau : {desktop})"));
    Ok(())
}

/// Remplace l'exe en cours (Windows autorise à renommer un exe lancé) puis relance.
pub fn install_update(file: &Path) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    // Un « .old » encore ouvert par une ancienne fenêtre ne peut pas être effacé : autre nom.
    let mut old = me.with_extension("old");
    if old.exists() && std::fs::remove_file(&old).is_err() {
        old = me.with_extension(format!("{}.old", std::process::id()));
    }
    std::fs::rename(&me, &old).map_err(|e| format!("renommage : {e}"))?;
    if let Err(e) = std::fs::copy(file, &me) {
        let _ = std::fs::rename(&old, &me);
        return Err(format!("copie : {e}"));
    }
    let portable = std::env::args().any(|a| a == "--portable");
    spawn_clean(&me, if portable { "--after-update --portable" } else { "--after-update" })?;
    quit();
    // Filet de sécurité : l'ancienne instance doit disparaître pour libérer le port.
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(3));
        std::process::exit(0);
    });
    Ok(())
}

/// Lance l'exe sans lui transmettre nos handles (sockets compris) : sinon la nouvelle
/// instance garde le port UDP de l'ancienne et ne peut plus l'ouvrir elle-même.
fn spawn_clean(exe: &Path, args: &str) -> Result<(), String> {
    use windows_sys::Win32::System::Threading::{CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW};
    let mut cmdline = wide(&format!("\"{}\" {args}", exe.display()));
    unsafe {
        let mut si: STARTUPINFOW = zeroed();
        si.cb = size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = zeroed();
        let ok = CreateProcessW(null(), cmdline.as_mut_ptr(), null(), null(), 0, 0, null(), null(), &si, &mut pi);
        if ok == 0 {
            return Err(format!("relance : erreur {}", GetLastError()));
        }
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
    }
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

    /// Contenu brut d'un format du presse-papier (presse-papier déjà ouvert).
    unsafe fn bytes(format: u32) -> Option<Vec<u8>> {
        let h: HANDLE = GetClipboardData(format);
        if h.is_null() {
            return None;
        }
        let p = GlobalLock(h as HGLOBAL) as *const u8;
        if p.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(p, GlobalSize(h as HGLOBAL)).to_vec();
        GlobalUnlock(h as HGLOBAL);
        Some(v)
    }

    unsafe fn alloc(bytes: &[u8]) -> Option<HGLOBAL> {
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1));
        if mem.is_null() {
            return None;
        }
        let p = GlobalLock(mem) as *mut u8;
        if p.is_null() {
            GlobalFree(mem);
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        GlobalUnlock(mem);
        Some(mem)
    }

    unsafe fn put(format: u32, bytes: &[u8]) {
        if let Some(mem) = alloc(bytes) {
            if SetClipboardData(format, mem as HANDLE).is_null() {
                GlobalFree(mem);
            }
        }
    }

    fn png_format() -> u32 {
        let name: Vec<u16> = "PNG".encode_utf16().chain(Some(0)).collect();
        unsafe { RegisterClipboardFormatW(name.as_ptr()) }
    }

    const CF_DIB: u32 = 8;
    const CF_HDROP: u32 = 15;

    /// DIB 24/32 bits (BITMAPINFOHEADER) → PNG.
    fn dib_to_png(dib: &[u8]) -> Option<Vec<u8>> {
        let u32_at = |i: usize| dib.get(i..i + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
        let i32_at = |i: usize| u32_at(i).map(|v| v as i32);
        let header = u32_at(0)? as usize;
        let w = i32_at(4)?;
        let h = i32_at(8)?;
        let bits = dib.get(14..16).map(|b| u16::from_le_bytes([b[0], b[1]]))?;
        let compression = u32_at(16)?;
        let colors = u32_at(32)? as usize;
        if w <= 0 || h == 0 || !(bits == 24 || bits == 32) || !(compression == 0 || compression == 3) {
            return None;
        }
        let (w, top_down, h) = (w as usize, h < 0, h.unsigned_abs() as usize);
        // BI_BITFIELDS avec un en-tête de 40 octets : 3 masques à la suite.
        let masks = if compression == 3 && header == 40 { 12 } else { 0 };
        let start = header + masks + colors * 4;
        let stride = (w * bits as usize / 8 + 3) & !3;
        let px = dib.get(start..start + stride * h)?;
        let mut rgba = vec![0u8; w * h * 4];
        let mut any_alpha = false;
        for y in 0..h {
            let row = &px[(if top_down { y } else { h - 1 - y }) * stride..];
            for x in 0..w {
                let (b, g, r, a) = if bits == 32 {
                    let p = &row[x * 4..x * 4 + 4];
                    (p[0], p[1], p[2], p[3])
                } else {
                    let p = &row[x * 3..x * 3 + 3];
                    (p[0], p[1], p[2], 255)
                };
                any_alpha |= bits == 32 && a != 0;
                rgba[(y * w + x) * 4..][..4].copy_from_slice(&[r, g, b, a]);
            }
        }
        if !any_alpha {
            // 32 bits sans alpha (cas courant) : opaque.
            rgba.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        }
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().ok()?.write_image_data(&rgba).ok()?;
        }
        Some(out)
    }

    /// PNG → DIB 32 bits (de bas en haut), pour les applis qui ne lisent pas le PNG.
    fn png_to_dib(png_bytes: &[u8]) -> Option<Vec<u8>> {
        let mut dec = png::Decoder::new(png_bytes);
        dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = dec.read_info().ok()?;
        let mut buf = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).ok()?;
        let (w, h) = (info.width as usize, info.height as usize);
        let ch = info.color_type.samples();
        let mut dib = Vec::with_capacity(40 + w * h * 4);
        for v in [40u32, w as u32, h as u32] {
            dib.extend_from_slice(&v.to_le_bytes());
        }
        dib.extend_from_slice(&1u16.to_le_bytes());
        dib.extend_from_slice(&32u16.to_le_bytes());
        dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
        dib.extend_from_slice(&((w * h * 4) as u32).to_le_bytes());
        dib.extend_from_slice(&[0u8; 16]);
        for y in (0..h).rev() {
            for x in 0..w {
                let p = &buf[(y * w + x) * ch..][..ch];
                let (r, g, b, a) = match ch {
                    4 => (p[0], p[1], p[2], p[3]),
                    3 => (p[0], p[1], p[2], 255),
                    2 => (p[0], p[0], p[0], p[1]),
                    _ => (p[0], p[0], p[0], 255),
                };
                dib.extend_from_slice(&[b, g, r, a]);
            }
        }
        Some(dib)
    }

    pub fn read() -> Option<crate::bulk::Clip> {
        use crate::bulk::Clip;
        use windows_sys::Win32::UI::Shell::{DragQueryFileW, HDROP};
        unsafe {
            if IsClipboardFormatAvailable(CF_HDROP) != 0 && open() {
                let mut files = Vec::new();
                let h = GetClipboardData(CF_HDROP);
                if !h.is_null() {
                    let n = DragQueryFileW(h as HDROP, u32::MAX, std::ptr::null_mut(), 0);
                    for i in 0..n {
                        let len = DragQueryFileW(h as HDROP, i, std::ptr::null_mut(), 0);
                        let mut buf = vec![0u16; len as usize + 1];
                        DragQueryFileW(h as HDROP, i, buf.as_mut_ptr(), buf.len() as u32);
                        files.push(std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])));
                    }
                }
                CloseClipboard();
                if !files.is_empty() {
                    return Some(Clip::Files(files));
                }
            }
        }
        // Pièces jointes Outlook copiées, fichiers d'un ZIP… : fichiers "virtuels".
        unsafe {
            let name: Vec<u16> = "FileGroupDescriptorW".encode_utf16().chain(Some(0)).collect();
            if IsClipboardFormatAvailable(RegisterClipboardFormatW(name.as_ptr())) != 0 {
                #[link(name = "ole32")]
                extern "system" {
                    fn OleInitialize(reserved: *mut core::ffi::c_void) -> i32;
                }
                OleInitialize(std::ptr::null_mut());
                let mut obj: *mut core::ffi::c_void = std::ptr::null_mut();
                if super::dnd::OleGetClipboard(&mut obj) >= 0 && !obj.is_null() {
                    let files = super::dnd::virtual_files(obj);
                    // IDataObject::Release (3e entrée de la table).
                    let vt = *(obj as *const *const [usize; 3]);
                    let release: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32 = std::mem::transmute((*vt)[2]);
                    release(obj);
                    if !files.is_empty() {
                        return Some(Clip::Files(files));
                    }
                }
            }
        }
        if let Some(t) = text().filter(|t| !t.is_empty()) {
            return Some(Clip::Text(t));
        }
        unsafe {
            let png = png_format();
            let has_png = IsClipboardFormatAvailable(png) != 0;
            if !has_png && IsClipboardFormatAvailable(CF_DIB) == 0 {
                return None;
            }
            if !open() {
                return None;
            }
            let out = if has_png { bytes(png) } else { bytes(CF_DIB).and_then(|d| dib_to_png(&d)) };
            CloseClipboard();
            out.map(Clip::Image)
        }
    }

    pub fn write(clip: &crate::bulk::Clip) {
        use crate::bulk::Clip;
        match clip {
            Clip::Text(t) => set_text(t),
            Clip::Image(png_bytes) => unsafe {
                let dib = png_to_dib(png_bytes);
                if !open() {
                    return;
                }
                EmptyClipboard();
                put(png_format(), png_bytes);
                if let Some(d) = dib {
                    put(CF_DIB, &d);
                }
                CloseClipboard();
            },
            Clip::Files(paths) => unsafe {
                // DROPFILES (20 octets) puis les chemins UTF-16, chacun terminé par 0, puis un 0 final.
                let mut data = Vec::new();
                data.extend_from_slice(&20u32.to_le_bytes()); // pFiles
                data.extend_from_slice(&[0u8; 8]); // pt
                data.extend_from_slice(&0u32.to_le_bytes()); // fNC
                data.extend_from_slice(&1u32.to_le_bytes()); // fWide
                for p in paths {
                    for c in p.to_string_lossy().encode_utf16().chain(Some(0)) {
                        data.extend_from_slice(&c.to_le_bytes());
                    }
                }
                data.extend_from_slice(&[0, 0]);
                if !open() {
                    return;
                }
                EmptyClipboard();
                put(CF_HDROP, &data);
                // "Copier" (pas "couper") quand on colle dans l'Explorateur.
                let name: Vec<u16> = "Preferred DropEffect".encode_utf16().chain(Some(0)).collect();
                put(RegisterClipboardFormatW(name.as_ptr()), &1u32.to_le_bytes());
                CloseClipboard();
            },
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


pub fn clipboard_read() -> Option<crate::bulk::Clip> {
    clip::read()
}

pub fn clipboard_write(c: &crate::bulk::Clip) {
    clip::write(c)
}

// ---------------------------------------------------------------- verrouillage / veille

#[link(name = "wtsapi32")]
extern "system" {
    fn WTSRegisterSessionNotification(hwnd: HWND, flags: u32) -> i32;
}

#[link(name = "powrprof")]
extern "system" {
    fn SetSuspendState(hibernate: u8, force: u8, wakeup_events_disabled: u8) -> u8;
}

#[link(name = "user32")]
extern "system" {
    fn LockWorkStation() -> i32;
    fn RegisterSuspendResumeNotification(recipient: HANDLE, flags: u32) -> *mut core::ffi::c_void;
}

const WM_WTSSESSION_CHANGE: u32 = 0x02B1;
const WTS_SESSION_LOCK: usize = 7;
const WTS_SESSION_UNLOCK: usize = 8;
const PBT_APMSUSPEND: usize = 4;

/// Sur Windows, le verrouillage arrive par message (WM_WTSSESSION_CHANGE) : pas de sondage.
pub fn screen_locked() -> Option<bool> {
    None
}

/// Secondes depuis la dernière action de l'utilisateur (clavier, souris).
pub fn idle_secs() -> f64 {
    unsafe {
        let mut li = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if GetLastInputInfo(&mut li) == 0 {
            return 0.0;
        }
        windows_sys::Win32::System::SystemInformation::GetTickCount().wrapping_sub(li.dwTime) as f64 / 1000.0
    }
}

/// Rallume l'écran (sans déverrouiller) : un mouvement de souris nul suffit.
pub fn wake_screen() {
    unsafe {
        let mut i: INPUT = zeroed();
        i.r#type = INPUT_MOUSE;
        i.Anonymous.mi = MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: MOUSEEVENTF_MOVE, time: 0, dwExtraInfo: 0 };
        SendInput(1, &i, size_of::<INPUT>() as i32);
    }
}

pub fn lock_screen() {
    unsafe {
        LockWorkStation();
    }
}

pub fn sleep_now() {
    use windows_sys::Win32::Security::{
        AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES,
        TOKEN_PRIVILEGES, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        // La mise en veille demande le privilège "arrêt du système", présent mais désactivé.
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token) != 0 {
            let mut tp: TOKEN_PRIVILEGES = zeroed();
            let name = wide("SeShutdownPrivilege");
            if LookupPrivilegeValueW(null(), name.as_ptr(), &mut tp.Privileges[0].Luid) != 0 {
                tp.PrivilegeCount = 1;
                tp.Privileges[0] = LUID_AND_ATTRIBUTES { Luid: tp.Privileges[0].Luid, Attributes: SE_PRIVILEGE_ENABLED };
                AdjustTokenPrivileges(token, 0, &tp, 0, null_mut(), null_mut());
            }
            CloseHandle(token);
        }
        if SetSuspendState(0, 0, 0) == 0 {
            config::log("mise en veille refusée par Windows");
        }
    }
}

/// Messages de verrouillage et de veille envoyés à `hwnd`.
fn watch_power(hwnd: HWND) {
    unsafe {
        if WTSRegisterSessionNotification(hwnd, 0) == 0 {
            config::log("verrouillage : surveillance impossible");
        }
        // Veille moderne (portables) : sinon PBT_APMSUSPEND n'arrive pas toujours.
        RegisterSuspendResumeNotification(hwnd as HANDLE, 0);
    }
}

/// Question à deux boutons, au style de Traverse (sans bloquer l'appli).
pub fn ask_choice(message: String, yes: &'static str, no: &'static str, done: impl FnOnce(bool) + Send + 'static) {
    std::thread::spawn(move || {
        let r = run_self(&["--dialog", &message, yes, no], true);
        done(r.is_some_and(|s| s.success()));
    });
}

/// Question Accepter / Refuser.
pub fn ask_yes_no(message: String, done: impl FnOnce(bool) + Send + 'static) {
    ask_choice(message, crate::i18n::tr("Accept"), crate::i18n::tr("Decline"), done);
}

/// Désinstaller : même chose que depuis « Applications installées ».
pub fn uninstall_self() {
    let _ = spawn_clean(&install_path(), "--uninstall");
}

/// Choisir des fichiers à envoyer (fenêtre de l'Explorateur, sans bloquer l'appli).
pub fn pick_files(done: impl FnOnce(Vec<PathBuf>) + Send + 'static) {
    let title = crate::i18n::tr("Files to send to the other computer");
    std::thread::spawn(move || done(pick_with(title, false)));
}

/// Choix de fichiers (ou d'un dossier) avec l'Explorateur de Windows ; bloque jusqu'au choix.
pub fn pick_with(title: &str, folder: bool) -> Vec<PathBuf> {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
    let mut out = Vec::new();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(dlg) = CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) else { return out };
        let opts = dlg.GetOptions().unwrap_or_default() | FOS_FORCEFILESYSTEM | if folder { FOS_PICKFOLDERS } else { FOS_ALLOWMULTISELECT };
        let _ = dlg.SetOptions(opts);
        let _ = dlg.SetTitle(&HSTRING::from(title));
        if dlg.Show(None).is_err() {
            return out; // annulé
        }
        let Ok(items) = dlg.GetResults() else { return out };
        for i in 0..items.GetCount().unwrap_or(0) {
            if let Ok(item) = items.GetItemAt(i) {
                if let Ok(p) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                    if let Ok(s) = p.to_string() {
                        out.push(PathBuf::from(s));
                    }
                    CoTaskMemFree(Some(p.0 as *const _));
                }
            }
        }
    }
    out
}

/// QR code à scanner avec le téléphone.
/// Fenêtre « Chercher un fichier » sur un autre ordinateur.
pub fn show_search(id: u64, name: &str) {
    run_self(&["--search", &id.to_string(), name], false);
}

/// Fichiers de l'utilisateur dont le nom contient `q` (index Windows Search, sinon parcours
/// du Bureau, des Documents et des Téléchargements), 25 au plus.
pub fn search_files(q: &str) -> Vec<String> {
    use std::os::windows::process::CommandExt;
    let q: String = q.chars().filter(|c| !"'%\"[]*?`$;".contains(*c)).collect();
    let q = q.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let script = format!(
        "$ErrorActionPreference='SilentlyContinue'; $o=@(); try {{ $c=New-Object -ComObject ADODB.Connection; $c.Open(\"Provider=Search.CollatorDSO;Extended Properties='Application=Windows';\"); $r=$c.Execute(\"SELECT TOP 25 System.ItemPathDisplay FROM SYSTEMINDEX WHERE System.FileName LIKE '%{q}%' AND SCOPE='file:$env:USERPROFILE'\"); while(-not $r.EOF){{ $o+=$r.Fields.Item(0).Value; $r.MoveNext() }} }} catch {{}}; if($o.Count -eq 0){{ $o=Get-ChildItem -Path \"$env:USERPROFILE\\Desktop\",\"$env:USERPROFILE\\Documents\",\"$env:USERPROFILE\\Downloads\" -Recurse -Filter '*{q}*' | Select-Object -First 25 -ExpandProperty FullName }}; $o"
    );
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .creation_flags(0x0800_0000)
        .output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    text.lines().map(str::trim).filter(|l| !l.is_empty()).take(25).map(String::from).collect()
}

/// QR code de l'appli du téléphone (adresse permanente, à ajouter à l'écran d'accueil).
/// Étagère au bord de l'écran.
pub fn show_shelf() {
    run_self(&["--shelf"], false);
}

pub fn show_qr_app(url: &str) {
    run_self(&["--qr", url, "--app"], false);
}

pub fn show_qr(url: &str) {
    run_self(&["--qr", url], false);
}

/// Notification : petite bulle Traverse en bas à droite.
pub fn notify(text: &str) {
    if crate::extras::game_on() {
        return; // mode jeu : pas de bulle
    }
    run_self(&["--toast", text], false);
}

/// Ancienne notification système (gardée pour référence, plus utilisée).
#[allow(dead_code)]
fn notify_system(text: &str) {
    let t = text.replace('\'', "''").replace(['<', '>', '&'], " ");
    let script = format!(
        "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null; \
         [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] > $null; \
         $x = New-Object Windows.Data.Xml.Dom.XmlDocument; \
         $x.LoadXml('<toast><visual><binding template=\"ToastGeneric\"><text>Traverse</text><text>{t}</text></binding></visual></toast>'); \
         $app = '{{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}}\\WindowsPowerShell\\v1.0\\powershell.exe'; \
         [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($app).Show([Windows.UI.Notifications.ToastNotification]::new($x))"
    );
    std::thread::spawn(move || powershell(&script));
}

/// Langue de l'interface de Windows ("fr", "en"…).
pub fn system_language() -> String {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
        fn LCIDToLocaleName(lcid: u32, name: *mut u16, cch_name: i32, flags: u32) -> i32;
    }
    let mut buf = [0u16; 85];
    let n = unsafe { LCIDToLocaleName(GetUserDefaultUILanguage() as u32, buf.as_mut_ptr(), buf.len() as i32, 0) };
    if n > 1 {
        let name = String::from_utf16_lossy(&buf[..(n - 1) as usize]);
        if !name.is_empty() {
            return crate::i18n::code_from_locale(&name);
        }
    }
    "en".into()
}

const PERSONALIZE: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";

fn reg_dword(key: &str, name: &str) -> Option<u32> {
    let (k, n) = (wide(key), wide(name));
    let mut v = 0u32;
    let mut len = 4u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_DWORD, null_mut(), &mut v as *mut u32 as *mut _, &mut len) };
    (r == ERROR_SUCCESS).then_some(v)
}

/// Thème sombre des applis.
pub fn is_dark() -> Option<bool> {
    reg_dword(PERSONALIZE, "AppsUseLightTheme").map(|v| v == 0)
}

/// Passe Windows en thème clair ou sombre (applis et barre des tâches), tout de suite.
pub fn set_dark(dark: bool) {
    let v = (!dark) as u32;
    set_reg_dword(PERSONALIZE, "AppsUseLightTheme", v);
    set_reg_dword(PERSONALIZE, "SystemUsesLightTheme", v);
    let what = wide("ImmersiveColorSet");
    unsafe {
        let mut res = 0usize;
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, what.as_ptr() as LPARAM, SMTO_ABORTIFHUNG, 200, &mut res);
    }
}

/// Batterie : (pourcentage, en charge, minutes restantes). None sans batterie (PC fixe).
pub fn battery() -> Option<(u8, bool, Option<u16>)> {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s: SYSTEM_POWER_STATUS = unsafe { zeroed() };
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 || s.BatteryFlag & 128 != 0 || s.BatteryLifePercent > 100 {
        return None;
    }
    let charging = s.ACLineStatus == 1;
    let mins = (s.BatteryLifeTime != u32::MAX && !charging).then(|| (s.BatteryLifeTime / 60).min(u16::MAX as u32 - 1) as u16);
    Some((s.BatteryLifePercent, charging, mins))
}

/// Adresse matérielle de la carte réseau qui porte notre adresse IP locale.
pub fn mac_address() -> Option<[u8; 6]> {
    use std::os::windows::process::CommandExt;
    let ip = crate::net::local_ip()?;
    let out = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!("(Get-NetIPAddress -AddressFamily IPv4 -IPAddress {ip} | Get-NetAdapter).MacAddress"),
        ])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    crate::extras::parse_mac(String::from_utf8_lossy(&out.stdout).trim())
}

/// Coupe (ou remet) le son de la sortie par défaut. Renvoie l'état d'avant.
/// La capture du son (bouclage) continue de recevoir le son même coupé.
pub fn set_output_muted(mute: bool) -> Option<bool> {
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let vol: IAudioEndpointVolume = dev.Activate(CLSCTX_ALL, None).ok()?;
        let was = vol.GetMute().ok()?.as_bool();
        vol.SetMute(mute, std::ptr::null()).ok()?;
        Some(was)
    }
}

/// Applis coupées par nous (pour ne remettre que celles-là).
static SILENCED: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// Coupe le son de toutes les applis sauf Traverse (on n'entend que l'ordinateur piloté),
/// ou le remet. À rappeler régulièrement pendant la coupure : une appli qui commence à
/// jouer ensuite est coupée à son tour.
pub fn silence_others(on: bool) {
    use windows::core::Interface;
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    let me = std::process::id();
    let mut silenced = SILENCED.lock().unwrap();
    let r = (|| -> windows::core::Result<()> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let mgr: IAudioSessionManager2 = dev.Activate(CLSCTX_ALL, None)?;
            let list = mgr.GetSessionEnumerator()?;
            for i in 0..list.GetCount()? {
                let ctl = list.GetSession(i)?;
                let Ok(ctl2) = ctl.cast::<IAudioSessionControl2>() else { continue };
                let pid = ctl2.GetProcessId().unwrap_or(0);
                if pid == 0 || pid == me {
                    continue; // sons du système, et Traverse lui-même
                }
                let Ok(vol) = ctl.cast::<ISimpleAudioVolume>() else { continue };
                if on {
                    if !vol.GetMute()?.as_bool() && vol.SetMute(true, std::ptr::null()).is_ok() && !silenced.contains(&pid) {
                        silenced.push(pid);
                    }
                } else if silenced.contains(&pid) {
                    let _ = vol.SetMute(false, std::ptr::null());
                }
            }
        }
        Ok(())
    })();
    if !on {
        silenced.clear();
    }
    if let Err(e) = r {
        config::log(&format!("son : coupure des applis impossible ({e})"));
    }
}

/// Micro virtuel : sur Windows, VB-Cable (gratuit) ; on ne détecte que sa présence.
pub fn mic_driver_installed() -> bool {
    false
}

/// Pas de pilote fourni sur Windows : page de VB-Cable.
pub fn install_mic_driver() {
    open_url("https://vb-audio.com/Cable/");
}

/// Caractère tapé par cette touche, avec la disposition du clavier de l'appli au premier plan.
/// \u{8} = effacement, \0 = touche qui interrompt (flèches, raccourcis…).
fn typed_char(vk: u16, scan: u16) -> char {
    unsafe {
        let down = |v: i32| GetAsyncKeyState(v) as u16 & 0x8000 != 0;
        match vk {
            0x08 => return '\u{8}',
            0x0D => return '\n',
            0x09 => return '\t',
            0x20 => return ' ',
            0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x14 => return '\u{1}', // modificateurs seuls : ignorés
            _ => {}
        }
        let altgr = down(0xA5);
        if (down(0x11) && !altgr) || (down(0x12) && !altgr) || down(0x5B) || down(0x5C) {
            return '\0';
        }
        let mut state = [0u8; 256];
        if down(0x10) {
            state[0x10] = 0x80;
        }
        if GetKeyState(0x14) & 1 != 0 {
            state[0x14] = 1;
        }
        if altgr {
            state[0x11] = 0x80;
            state[0x12] = 0x80;
        }
        let fg = GetForegroundWindow();
        let hkl = GetKeyboardLayout(GetWindowThreadProcessId(fg, null_mut()));
        let mut buf = [0u16; 4];
        // 0x4 : ne pas toucher à l'état des touches mortes de l'appli.
        let n = ToUnicodeEx(vk as u32, scan as u32, state.as_ptr(), buf.as_mut_ptr(), 4, 0x4, hkl);
        if n == 1 {
            char::from_u32(buf[0] as u32).filter(|c| !c.is_control()).unwrap_or('\0')
        } else {
            '\0'
        }
    }
}

/// Raccourci texte : efface `erase` caractères puis tape `text`.
pub fn type_replace(erase: usize, text: String) {
    std::thread::spawn(move || unsafe {
        std::thread::sleep(std::time::Duration::from_millis(30));
        let key = |vk: u16, up: bool| {
            let mut i: INPUT = zeroed();
            i.r#type = INPUT_KEYBOARD;
            i.Anonymous.ki = KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 };
            i
        };
        let mut inputs = Vec::new();
        for _ in 0..erase {
            inputs.push(key(0x08, false));
            inputs.push(key(0x08, true));
        }
        for ch in text.encode_utf16() {
            if ch == 10 {
                inputs.push(key(0x0D, false));
                inputs.push(key(0x0D, true));
                continue;
            }
            for up in [false, true] {
                let mut i: INPUT = zeroed();
                i.r#type = INPUT_KEYBOARD;
                i.Anonymous.ki = KEYBDINPUT { wVk: 0, wScan: ch, dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 };
                inputs.push(i);
            }
        }
        SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32);
    });
}

/// Décalage horaire local (secondes).
pub fn utc_offset_secs() -> i64 {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    let mut tz: TIME_ZONE_INFORMATION = unsafe { zeroed() };
    let r = unsafe { GetTimeZoneInformation(&mut tz) };
    let bias = tz.Bias + if r == 2 { tz.DaylightBias } else { tz.StandardBias };
    -(bias as i64) * 60
}

/// Capture de tous les écrans en PNG.
pub fn capture_screen(path: &Path) -> bool {
    capture_scaled(path, i32::MAX)
}

/// Image d'aperçu de l'écran (réduite à 1280 px de large).
pub fn capture_preview(path: &Path) -> bool {
    capture_scaled(path, 1280)
}

/// Fenêtre d'aperçu de l'écran d'un autre ordinateur ; rend la main à sa fermeture.
pub fn show_preview(image: &Path, name: &str) {
    run_self(&["--viewer", &image.display().to_string(), name], true);
}

/// Pixels BGRA de tous les écrans, réduits à `max_w` de large.
/// `cursor` : avec la souris dessinée dessus (Windows ne la met pas dans les captures).
fn grab_bgra(max_w: i32, cursor: bool) -> Option<(Vec<u8>, i32, i32)> {
    let v = virtual_rect();
    let (sw, sh) = (v.right - v.left, v.bottom - v.top);
    if sw <= 0 || sh <= 0 {
        return None;
    }
    let (w, h) = if sw > max_w { (max_w, (sh as i64 * max_w as i64 / sw as i64) as i32) } else { (sw, sh) };
    let mut px = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let screen = GetDC(null_mut());
        let dc = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(dc, bmp as _);
        if (w, h) == (sw, sh) {
            BitBlt(dc, 0, 0, w, h, screen, v.left, v.top, SRCCOPY | CAPTUREBLT);
        } else {
            SetStretchBltMode(dc, HALFTONE);
            StretchBlt(dc, 0, 0, w, h, screen, v.left, v.top, sw, sh, SRCCOPY | CAPTUREBLT);
        }
        if cursor {
            draw_cursor(dc, &v, w as f32 / sw as f32);
        }
        let mut bi: BITMAPINFO = zeroed();
        bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h; // de haut en bas
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        GetDIBits(dc, bmp, 0, h as u32, px.as_mut_ptr() as *mut _, &mut bi, DIB_RGB_COLORS);
        SelectObject(dc, old);
        DeleteObject(bmp as _);
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);
    }
    Some((px, w, h))
}

/// Dessine le vrai curseur de Windows (flèche, main, barre de texte…) à l'échelle `k`.
unsafe fn draw_cursor(dc: HDC, v: &RECT, k: f32) {
    let mut ci: CURSORINFO = zeroed();
    ci.cbSize = size_of::<CURSORINFO>() as u32;
    let mut ii: ICONINFO = zeroed();
    if GetCursorInfo(&mut ci) == 0 || ci.flags & CURSOR_SHOWING == 0 || GetIconInfo(ci.hCursor as _, &mut ii) == 0 {
        return;
    }
    let mut bm: BITMAP = zeroed();
    let color = !ii.hbmColor.is_null();
    GetObjectW(if color { ii.hbmColor } else { ii.hbmMask } as _, size_of::<BITMAP>() as i32, &mut bm as *mut _ as *mut _);
    DeleteObject(ii.hbmMask as _);
    if color {
        DeleteObject(ii.hbmColor as _);
    }
    // Curseur monochrome : masque et image sont empilés, d'où la moitié de la hauteur.
    let (cw, ch) = (bm.bmWidth, if color { bm.bmHeight } else { bm.bmHeight / 2 });
    let at = |p: i32, hot: u32, origin: i32| ((p - hot as i32 - origin) as f32 * k) as i32;
    let size = |s: i32| ((s as f32 * k) as i32).max(12);
    DrawIconEx(dc, at(ci.ptScreenPos.x, ii.xHotspot, v.left), at(ci.ptScreenPos.y, ii.yHotspot, v.top), ci.hCursor as _, size(cw), size(ch), 0, null_mut(), DI_NORMAL);
}

/// Écran en direct, souris comprise. Rien n'est renvoyé tant que l'image ne change pas.
pub struct ScreenStream {
    max_w: i32,
    every: std::time::Duration,
    last: std::time::Instant,
    seen: Vec<u8>,
}

impl ScreenStream {
    pub fn open(max_w: usize, fps: u64) -> Option<ScreenStream> {
        Some(ScreenStream { max_w: max_w as i32, every: std::time::Duration::from_millis(1000 / fps), last: std::time::Instant::now(), seen: Vec::new() })
    }

    /// Prochaine image ; `Ok(None)` si rien n'a bougé ; `Err` si la capture échoue.
    pub fn next(&mut self, _wait: std::time::Duration) -> Result<Option<crate::app::Frame>, ()> {
        std::thread::sleep(self.every.saturating_sub(self.last.elapsed()));
        self.last = std::time::Instant::now();
        let (px, w, h) = grab_bgra(self.max_w, true).ok_or(())?;
        if px == self.seen {
            return Ok(None);
        }
        self.seen.clone_from(&px);
        Ok(Some(crate::app::Frame { px, w: w as usize, h: h as usize }))
    }
}

fn capture_scaled(path: &Path, max_w: i32) -> bool {
    let Some((mut px, w, h)) = grab_bgra(max_w, false) else { return false };
    // BGRA → RGBA, opaque.
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
        p[3] = 255;
    }
    let Ok(f) = std::fs::File::create(path) else { return false };
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().and_then(|mut wr| wr.write_image_data(&px)).is_ok()
}

/// Applis du menu Démarrer (nom → raccourci), pour les ouvrir depuis un autre ordinateur.
pub fn app_list() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let roots = [
        std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("Microsoft\\Windows\\Start Menu\\Programs")),
        std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("Microsoft\\Windows\\Start Menu\\Programs")),
    ];
    fn walk(dir: &Path, depth: u8, out: &mut Vec<(String, PathBuf)>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() && depth < 2 {
                walk(&p, depth + 1, out);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                let low = name.to_lowercase();
                if ["uninstall", "désinstaller", "desinstaller", "readme", "help", "aide", "documentation", "website"].iter().any(|w| low.contains(w)) {
                    continue;
                }
                out.push((name, p));
            }
        }
    }
    for r in roots.into_iter().flatten() {
        walk(&r, 0, &mut out);
    }
    out.sort_by_key(|(n, _)| n.to_lowercase());
    out.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
    out
}

/// Ouvre une appli de la liste par son nom.
pub fn launch_app(name: &str) -> bool {
    match app_list().into_iter().find(|(n, _)| n == name) {
        Some((_, p)) => {
            open_path(&p);
            true
        }
        None => false,
    }
}

/// Raccourci global (RegisterHotKey) : id 1 touche panique, id 2 changer d'ordinateur.
fn register_hotkey(hwnd: HWND, id: i32, on: bool, mods: u8, hid: u16, what: &str) {
    unsafe {
        UnregisterHotKey(hwnd, id);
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
        if RegisterHotKey(hwnd, id, m, vk) == 0 {
            config::log(&format!("{what} indisponible (déjà pris par une autre appli)"));
        }
    }
}

/// Navigateurs dont une fenêtre tirée jusqu'au bord passe sur l'autre ordinateur.
const BROWSERS: [&str; 7] = ["chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "arc"];

/// Ouvre un fichier texte dans le Bloc-notes.
pub fn open_text(path: &Path) {
    let _ = std::process::Command::new("notepad").arg(path).spawn();
}

/// Met un fichier à la corbeille.
pub fn trash(path: &Path) {
    use windows_sys::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW};
    // Liste terminée par deux zéros.
    let mut from: Vec<u16> = path.as_os_str().encode_wide_compat();
    from.extend([0, 0]);
    let mut op: SHFILEOPSTRUCTW = unsafe { zeroed() };
    op.wFunc = FO_DELETE;
    op.pFrom = from.as_ptr();
    op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16;
    if unsafe { SHFileOperationW(&mut op) } != 0 {
        let _ = std::fs::remove_file(path);
    }
}

trait EncodeWideCompat {
    fn encode_wide_compat(&self) -> Vec<u16>;
}

impl EncodeWideCompat for std::ffi::OsStr {
    fn encode_wide_compat(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().collect()
    }
}

/// Sons de Windows (C:\\Windows\\Media) ; le premier sert par défaut.
pub fn sound_list() -> Vec<(String, PathBuf)> {
    let dir = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("Media");
    let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(&dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav"))).map(|p| (p.file_stem().unwrap_or_default().to_string_lossy().into_owned(), p)).collect())
        .unwrap_or_default();
    v.sort_by_key(|(n, _)| (!n.eq_ignore_ascii_case("Alarm01"), n.to_lowercase()));
    v
}

/// Joue un son (wav, mp3…) sans fenêtre.
pub fn play_sound(path: &Path) {
    let p = path.display().to_string().replace('\'', "''");
    let script = format!("Add-Type -AssemblyName PresentationCore; $m = New-Object System.Windows.Media.MediaPlayer; $m.Open([uri]'{p}'); $m.Play(); Start-Sleep -Seconds 8");
    std::thread::spawn(move || powershell(&script));
}

/// Pastille du minuteur Pomodoro (une seule à la fois).
pub fn show_clock() {
    run_self(&["--clock"], false);
}

/// Ouvre un fichier avec l'appli par défaut.
/// Dossier où se trouve ce point de l'écran : fenêtre de l'Explorateur, ou bureau. None
/// au-dessus d'une autre appli. À appeler hors du fil principal (demande à l'Explorateur).
pub fn folder_at(at: (i32, i32)) -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    let (root, class) = unsafe {
        let w = WindowFromPoint(POINT { x: at.0, y: at.1 });
        let root = GetAncestor(w, GA_ROOT);
        let mut buf = [0u16; 64];
        let n = GetClassNameW(root, buf.as_mut_ptr(), buf.len() as i32);
        (root, String::from_utf16_lossy(&buf[..n.max(0) as usize]))
    };
    let script = match class.as_str() {
        "Progman" | "WorkerW" => "[Environment]::GetFolderPath('Desktop')".to_string(),
        "CabinetWClass" => format!(
            "(New-Object -ComObject Shell.Application).Windows() | Where-Object {{ $_.HWND -eq {} }} | Select-Object -First 1 | ForEach-Object {{ $_.Document.Folder.Self.Path }}",
            root as isize
        ),
        _ => return None,
    };
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    let p = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    p.is_dir().then_some(p)
}

/// Imprime avec l'appli associée au type de fichier (verbe « print » de l'Explorateur).
pub fn print_file(path: &Path) {
    use std::os::windows::ffi::OsStrExt;
    let file: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let verb: Vec<u16> = "print\0".encode_utf16().collect();
    unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(null_mut(), verb.as_ptr(), file.as_ptr(), null(), null(), 0);
    }
}

pub fn open_path(path: &Path) {
    let _ = std::process::Command::new("rundll32").arg("url.dll,FileProtocolHandler").arg(path).spawn();
}

/// Touches (codes HID) tapées hors de toute session (fil de travail).
fn tap_keys(keys: &[(u16, bool)]) {
    let inputs: Vec<INPUT> = keys
        .iter()
        .filter_map(|&(hid, down)| {
            let scan = keymap::win_from_hid(hid)?;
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
            Some(i)
        })
        .collect();
    unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) };
}

/// Adresse de l'onglet affiché, lue dans la barre d'adresse du navigateur (accessibilité de
/// Windows). Chrome n'active son arbre d'accessibilité qu'à la première demande : on réessaie.
fn browser_url_uia(hwnd: HWND) -> Option<String> {
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationValuePattern, TreeScope_Descendants, UIA_ControlTypePropertyId, UIA_EditControlTypeId,
        UIA_ValuePatternId,
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let root = uia.ElementFromHandle(windows::Win32::Foundation::HWND(hwnd)).ok()?;
        let cond = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_EditControlTypeId.0)).ok()?;
        for _ in 0..4 {
            if let Ok(el) = root.FindFirst(TreeScope_Descendants, &cond) {
                if let Ok(vp) = el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) {
                    if let Ok(v) = vp.CurrentValue() {
                        if let Some(u) = normalize_url(&v.to_string()) {
                            return Some(u);
                        }
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        None
    }
}

/// La barre d'adresse cache souvent « https:// » : on le remet.
fn normalize_url(s: &str) -> Option<String> {
    let s = s.trim();
    if s.is_empty() || s.contains(' ') {
        return None;
    }
    let u = if s.contains("://") { s.to_string() } else if s.contains('.') || s.starts_with("localhost") { format!("https://{s}") } else { return None };
    crate::proto::safe_url(&u).is_some().then_some(u)
}

/// Fenêtre de navigateur tirée jusqu'au bord : on copie l'adresse de l'onglet affiché
/// (Ctrl+L, Ctrl+C), on rend le presse-papier tel qu'il était, puis on ferme la fenêtre.
pub fn handoff_window(w: crate::engine::WindowGrab, done: impl FnOnce(crate::engine::Handoff) + Send + 'static) {
    std::thread::spawn(move || unsafe {
        let hwnd = w.token as HWND;
        std::thread::sleep(std::time::Duration::from_millis(150));
        // D'abord par l'accessibilité de Windows : on lit la barre d'adresse, sans clavier.
        if let Some(url) = browser_url_uia(hwnd) {
            config::log(&format!("fenêtre de {} : adresse lue ({} caractères)", w.app, url.len()));
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
            done(crate::engine::Handoff { urls: vec![url], files: Vec::new() });
            return;
        }
        config::log(&format!("fenêtre de {} : barre d'adresse illisible, essai au clavier", w.app));
        SetForegroundWindow(hwnd);
        std::thread::sleep(std::time::Duration::from_millis(80));
        let old = clip::text();
        const CTRL: u16 = 0xE0;
        tap_keys(&[(CTRL, true), (0x0F, true), (0x0F, false), (CTRL, false)]); // Ctrl+L
        std::thread::sleep(std::time::Duration::from_millis(90));
        tap_keys(&[(CTRL, true), (0x06, true), (0x06, false), (CTRL, false)]); // Ctrl+C
        std::thread::sleep(std::time::Duration::from_millis(220));
        let url = clip::text().unwrap_or_default().trim().to_string();
        if let Some(o) = old {
            clip::set_text(&o);
        }
        tap_keys(&[(0x29, true), (0x29, false)]); // Échap : quitte la barre d'adresse
        if crate::proto::safe_url(&url).is_none() {
            config::log(&format!("fenêtre de {} : adresse introuvable", w.app));
            return;
        }
        PostMessageW(hwnd, WM_CLOSE, 0, 0);
        done(crate::engine::Handoff { urls: vec![url], files: Vec::new() });
    });
}

/// Ouvre un lien dans le navigateur par défaut.
pub fn open_url(url: &str) {
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
}

/// Montre un fichier dans l'Explorateur.
/// Ouvre la petite fenêtre de progression des transferts (processus séparé, une seule).
pub fn show_transfers() {
    if let Ok(me) = std::env::current_exe() {
        let _ = spawn_clean(&me, "--transfers");
    }
}

pub fn reveal(path: &Path) {
    let mut arg = std::ffi::OsString::from("/select,");
    arg.push(path.as_os_str());
    let _ = std::process::Command::new("explorer").arg(arg).spawn();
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
    /// Bande "cible de dépôt" au bord (glisser-déposer), et si elle est affichée.
    drop_strip: HWND,
    strip_visible: bool,
}

impl Win {
    /// Montre la bande de dépôt sous le curseur, au bord, pendant un glisser.
    fn update_strip(&mut self, at: Option<(Edge, (i32, i32))>) {
        let Some((edge, at)) = at.filter(|_| !self.drop_strip.is_null() && left_button_down()) else {
            if self.strip_visible {
                unsafe { ShowWindow(self.drop_strip, SW_HIDE) };
                self.strip_visible = false;
            }
            return;
        };
        let m = monitor_rect(at);
        let (x, y, w, h) = match edge {
            Edge::Right => (m.right - DROP_STRIP, at.1 - DROP_LEN / 2, DROP_STRIP, DROP_LEN),
            Edge::Left => (m.left, at.1 - DROP_LEN / 2, DROP_STRIP, DROP_LEN),
            Edge::Bottom => (at.0 - DROP_LEN / 2, m.bottom - DROP_STRIP, DROP_LEN, DROP_STRIP),
            Edge::Top => (at.0 - DROP_LEN / 2, m.top, DROP_LEN, DROP_STRIP),
        };
        unsafe {
            SetWindowPos(self.drop_strip, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            if !self.strip_visible {
                self.strip_visible = true;
                // Petit mouvement du curseur : le glisser en cours "voit" la bande tout de suite.
                let mut p: POINT = zeroed();
                GetCursorPos(&mut p);
                let (dx, dy) = match edge {
                    Edge::Right => (-1, 0),
                    Edge::Left => (1, 0),
                    Edge::Bottom => (0, -1),
                    Edge::Top => (0, 1),
                };
                SetCursorPos(p.x + dx, p.y + dy);
                SetCursorPos(p.x, p.y);
            }
        }
    }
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
            if clip.left <= v.left && clip.top <= v.top && clip.right >= v.right && clip.bottom >= v.bottom {
                return true;
            }
            // Fenêtre déplacée par sa barre de titre : Windows limite le curseur à l'écran
            // pendant le déplacement. Ce n'est pas un jeu qui bloque la souris.
            let m = monitor_rect(self.cursor());
            let (cw, ch) = ((clip.right - clip.left) as i64, (clip.bottom - clip.top) as i64);
            let (mw, mh) = ((m.right - m.left) as i64, (m.bottom - m.top) as i64);
            left_button_down() && cw * ch * 10 >= mw * mh * 8
        }
    }

    fn foreground_app(&self) -> Vec<String> {
        use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return Vec::new();
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return Vec::new();
            }
            let mut buf = [0u16; 512];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
            CloseHandle(h);
            if !ok {
                return Vec::new();
            }
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            let file = path.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
            vec![file.strip_suffix(".exe").unwrap_or(&file).to_string()]
        }
    }

    fn foreground_fullscreen(&self) -> bool {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return false;
            }
            let mut cls = [0u16; 64];
            let n = GetClassNameW(hwnd, cls.as_mut_ptr(), cls.len() as i32).max(0) as usize;
            if matches!(String::from_utf16_lossy(&cls[..n]).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
                return false; // bureau, barre des tâches
            }
            // Fenêtre normale (même agrandie) : elle a une barre de titre.
            if GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION {
                return false;
            }
            let mut r: RECT = zeroed();
            if GetWindowRect(hwnd, &mut r) == 0 {
                return false;
            }
            let mut mi: MONITORINFO = zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
                return false;
            }
            let m = mi.rcMonitor;
            r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
        }
    }

    fn dragged_files(&mut self) -> Vec<PathBuf> {
        if !left_button_down() {
            return Vec::new();
        }
        dnd::take_recent()
    }

    fn char_of(&self, hid: u16) -> Option<char> {
        let scan = keymap::win_from_hid(hid)?;
        unsafe {
            let hkl = foreground_layout();
            let vk = MapVirtualKeyExW(scan as u32, MAPVK_VSC_TO_VK_EX, hkl);
            let ch = MapVirtualKeyExW(vk, MAPVK_VK_TO_CHAR, hkl) & 0x7FFF;
            char::from_u32(ch).filter(|c| c.is_alphanumeric()).map(|c| c.to_ascii_lowercase())
        }
    }

    fn typed_char(&self, hid: u16, shift: bool, alt: bool) -> Option<char> {
        let scan = keymap::win_from_hid(hid)?;
        unsafe {
            let hkl = foreground_layout();
            let vk = MapVirtualKeyExW(scan as u32, MAPVK_VSC_TO_VK_EX, hkl);
            let mut state = [0u8; 256];
            if shift {
                state[0x10] = 0x80;
            }
            if alt {
                // AltGr = Ctrl + Alt.
                state[0x11] = 0x80;
                state[0x12] = 0x80;
            }
            let mut buf = [0u16; 4];
            // 0x4 : ne pas toucher à l'état des touches mortes. -1 = touche morte : None.
            let n = ToUnicodeEx(vk, scan as u32, state.as_ptr(), buf.as_mut_ptr(), 4, 0x4, hkl);
            if n == 1 {
                char::from_u32(buf[0] as u32)
            } else {
                None
            }
        }
    }

    fn inject_text(&mut self, text: &str) {
        let mut inputs = Vec::new();
        for ch in text.encode_utf16() {
            for up in [false, true] {
                let mut i: INPUT = unsafe { zeroed() };
                i.r#type = INPUT_KEYBOARD;
                i.Anonymous.ki = KEYBDINPUT { wVk: 0, wScan: ch, dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 };
                inputs.push(i);
            }
        }
        Self::send_input(&inputs);
    }

    fn hid_for_char(&self, c: char) -> Option<u16> {
        unsafe {
            let hkl = foreground_layout();
            let r = VkKeyScanExW(c as u16, hkl);
            if r == -1 {
                return keymap::us_hid(c);
            }
            let scan = MapVirtualKeyExW((r & 0xFF) as u32, MAPVK_VK_TO_VSC, hkl);
            keymap::hid_from_win(scan as u16).or_else(|| keymap::us_hid(c))
        }
    }

    fn dragged_url(&mut self) -> Option<String> {
        if !left_button_down() {
            return None;
        }
        dnd::take_recent_url()
    }

    fn window_drag(&mut self) -> Option<crate::engine::WindowGrab> {
        if !left_button_down() {
            return None;
        }
        let app = self.foreground_app().into_iter().next()?;
        if !BROWSERS.contains(&app.as_str()) {
            config::log(&format!("fenêtre tirée : {app} n'est pas un navigateur pris en charge"));
            return None;
        }
        unsafe {
            let hwnd = GetForegroundWindow();
            let mut r: RECT = zeroed();
            if hwnd.is_null() || GetWindowRect(hwnd, &mut r) == 0 {
                return None;
            }
            let (x, y) = self.cursor();
            // Le curseur tient la barre de titre / les onglets (haut de la fenêtre).
            let band = 90 * GetDpiForWindow(hwnd).max(96) as i32 / 96;
            if x < r.left - 4 || x > r.right + 4 || y < r.top - 4 || y > r.top + band {
                config::log(&format!("fenêtre tirée : le curseur ({x},{y}) n'est pas sur la barre du haut ({},{} → {})", r.left, r.top, r.top + band));
                return None;
            }
            Some(crate::engine::WindowGrab { token: hwnd as u64, app, x: x as f64, y: y as f64 })
        }
    }

    fn end_window_drag(&mut self) {
        // Échap termine le déplacement en cours (la fenêtre reprend sa place, puis se ferme).
        self.inject_key(0x29, true);
        self.inject_key(0x29, false);
    }

    fn cancel_drag(&mut self) {
        self.update_strip(None);
        // Échap annule le glisser de l'Explorateur.
        self.inject_key(0x29, true);
        self.inject_key(0x29, false);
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

    fn refresh_capture(&mut self) {
        // Windows retire en silence un crochet qui a tardé à répondre (LowLevelHooksTimeout).
        // On ne le réinstalle que s'il a vraiment disparu : la souris bouge (entrée brute)
        // mais le crochet ne reçoit plus rien depuis un moment.
        if !self.capturing {
            return;
        }
        unsafe {
            let now = GetTickCount64();
            let raw = LAST_RAW_MS.load(Ordering::Relaxed);
            let hook = LAST_HOOK_MS.load(Ordering::Relaxed);
            let moving = now.saturating_sub(raw) < 300;
            let hook_dead = raw.saturating_sub(hook) > 600;
            if !(moving && hook_dead) {
                return;
            }
            config::log("capture Windows perdue : réinstallée");
            if !self.mouse_hook.is_null() {
                UnhookWindowsHookEx(self.mouse_hook);
            }
            if !self.kb_hook.is_null() {
                UnhookWindowsHookEx(self.kb_hook);
            }
            // Curseur remis au centre caché : sinon le premier mouvement serait un énorme saut.
            SetCursorPos(self.center.x, self.center.y);
            let hinst = GetModuleHandleW(null());
            self.mouse_hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hinst, 0);
            self.kb_hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_proc), hinst, 0);
            LAST_HOOK_MS.store(now, Ordering::Relaxed);
        }
    }

    fn keep_awake(&mut self, on: bool) {
        use windows_sys::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED};
        unsafe {
            SetThreadExecutionState(if on { ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS });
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
        self.update_strip(match fx {
            Some((Fx::Push(_), edge, at)) => Some((edge, at)),
            _ => None,
        });
        let Some((fx, edge, at)) = fx else {
            if self.overlay_visible {
                unsafe { ShowWindow(self.overlay, SW_HIDE) };
                self.overlay_visible = false;
            }
            return;
        };
        let (w, h) = overlay::size_for(fx, edge);
        let locate = matches!(fx, Fx::Locate(_));
        self.ensure_surface(w, h);
        let m = monitor_rect(at);
        let (x, y) = match edge {
            _ if locate => (at.0 - w / 2, at.1 - h / 2),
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
            &overlay::Frame { w, h, edge, fx, t: (t.as_millis() % 100_000) as f32 / 1000.0, s0: s0 as f32, scale: 1.0, src: (!locate).then_some(src) },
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

    fn set_switch_hotkey(&mut self, on: bool, mods: u8, hid: u16) {
        register_hotkey(self.overlay, 2, on, mods, hid, "raccourci pour changer d'ordinateur");
    }

    fn set_panic_hotkey(&mut self, on: bool, mods: u8, hid: u16) {
        register_hotkey(self.overlay, 1, on, mods, hid, "touche panique locale");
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
            LAST_HOOK_MS.store(GetTickCount64(), Ordering::Relaxed);
            let swallow = with_rt(|rt| {
                let e = &mut rt.engine;
                let x = (ms.mouseData >> 16) as u16;
                let r = match wp as u32 {
                    WM_MOUSEMOVE => {
                        let c = rt.backend.center;
                        let (dx, dy) = (ms.pt.x - c.x, ms.pt.y - c.y);
                        if dx.abs() > MAX_STEP || dy.abs() > MAX_STEP {
                            // Saut aberrant (curseur déplacé hors de Traverse, capture revenue) :
                            // on recentre sans l'envoyer à l'autre ordinateur.
                            SetCursorPos(c.x, c.y);
                        } else if e.on_captured_motion(dx, dy) && !MOTION_FLUSH.swap(true, Ordering::AcqRel) {
                            SetTimer(rt.backend.overlay, MOTION_TIMER_ID, 4, None);
                        }
                        return true;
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
            if got != u32::MAX && raw.header.dwType == RIM_TYPEKEYBOARD && !raw.header.hDevice.is_null() {
                let k = raw.data.keyboard;
                if k.Flags as u32 & RI_KEY_BREAK == 0 {
                    let c = typed_char(k.VKey, k.MakeCode);
                    with_rt(|rt| {
                        if !rt.backend.capturing {
                            rt.on_typed(c);
                        }
                    });
                }
            }
            if got != u32::MAX && raw.header.dwType == RIM_TYPEMOUSE {
                let m = raw.data.mouse;
                if m.Anonymous.Anonymous.usButtonFlags & 0x0001 != 0 {
                    with_rt(|rt| rt.on_typed('\0')); // clic : le mot en cours est abandonné
                }
                // Bit 0 = mouvement absolu (tablette, bureau à distance) : ignoré.
                if m.usFlags & 1 == 0 && (m.lLastX != 0 || m.lLastY != 0) {
                    LAST_RAW_MS.store(GetTickCount64(), Ordering::Relaxed);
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
            if wp == MOTION_TIMER_ID {
                KillTimer(hwnd, MOTION_TIMER_ID);
                MOTION_FLUSH.store(false, Ordering::Release);
                with_rt(|rt| rt.engine.flush_motion());
            } else {
                with_rt(|rt| rt.on_tick());
            }
            0
        }
        WM_WTSSESSION_CHANGE => {
            if wp == WTS_SESSION_LOCK {
                with_rt(|rt| rt.on_local_lock());
            } else if wp == WTS_SESSION_UNLOCK {
                with_rt(|rt| rt.on_local_unlock());
            }
            0
        }
        WM_POWERBROADCAST => {
            if wp == PBT_APMSUSPEND {
                with_rt(|rt| rt.on_local_sleep());
            }
            1
        }
        WM_HOTKEY => {
            with_rt(|rt| {
                if wp == 2 {
                    rt.engine.hotkey_switch(&mut rt.backend);
                } else {
                    rt.engine.local_panic(&mut rt.backend);
                }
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


// ---------------------------------------------------------------- glisser-déposer (ce PC → l'autre)
//
// Une bande quasi invisible apparaît au bord quand on y pousse avec le bouton gauche enfoncé.
// Elle est "cible de dépôt" OLE : quand un glisser de l'Explorateur passe dessus, on note la
// liste des fichiers ; au passage sur l'autre machine, ils partent avec la souris.

mod dnd {
    use core::ffi::c_void;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use windows_sys::core::{GUID, HRESULT};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Shell::{DragQueryFileW, HDROP};

    #[link(name = "ole32")]
    extern "system" {
        pub(super) fn OleGetClipboard(data: *mut *mut c_void) -> HRESULT;
        fn OleInitialize(reserved: *mut c_void) -> HRESULT;
        fn RegisterDragDrop(hwnd: HWND, target: *mut c_void) -> HRESULT;
        fn ReleaseStgMedium(m: *mut StgMedium);
    }

    #[repr(C)]
    struct FormatEtc {
        cf: u16,
        ptd: *mut c_void,
        aspect: u32,
        lindex: i32,
        tymed: u32,
    }

    #[repr(C)]
    struct StgMedium {
        tymed: u32,
        data: *mut c_void,
        release: *mut c_void,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Pt {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct DataObjectVtbl {
        qi: usize,
        add_ref: usize,
        release: usize,
        get_data: unsafe extern "system" fn(*mut c_void, *const FormatEtc, *mut StgMedium) -> HRESULT,
    }

    #[repr(C)]
    struct Target {
        vtbl: *const TargetVtbl,
        refs: AtomicU32,
    }

    #[repr(C)]
    struct TargetVtbl {
        qi: unsafe extern "system" fn(*mut Target, *const GUID, *mut *mut c_void) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut Target) -> u32,
        release: unsafe extern "system" fn(*mut Target) -> u32,
        drag_enter: unsafe extern "system" fn(*mut Target, *mut c_void, u32, Pt, *mut u32) -> HRESULT,
        drag_over: unsafe extern "system" fn(*mut Target, u32, Pt, *mut u32) -> HRESULT,
        drag_leave: unsafe extern "system" fn(*mut Target) -> HRESULT,
        drop: unsafe extern "system" fn(*mut Target, *mut c_void, u32, Pt, *mut u32) -> HRESULT,
    }

    static VTBL: TargetVtbl = TargetVtbl { qi, add_ref, release, drag_enter, drag_over, drag_leave, drop };

    const S_OK: HRESULT = 0;
    const E_NOINTERFACE: HRESULT = 0x8000_4002u32 as i32;
    const DROPEFFECT_NONE: u32 = 0;
    const DROPEFFECT_COPY: u32 = 1;
    const CF_HDROP: u16 = 15;

    /// Derniers fichiers vus en glisser au-dessus de la bande (et quand).
    static FILES: Mutex<Option<(Instant, Vec<PathBuf>)>> = Mutex::new(None);
    /// Dernier lien vu en glisser (onglet, cadenas de la barre d'adresse, lien d'une page).
    static URL: Mutex<Option<(Instant, String)>> = Mutex::new(None);

    unsafe fn global_bytes(h: *mut c_void) -> Vec<u8> {
        use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
        let p = GlobalLock(h) as *const u8;
        if p.is_null() {
            return Vec::new();
        }
        let v = std::slice::from_raw_parts(p, GlobalSize(h)).to_vec();
        GlobalUnlock(h);
        v
    }

    /// Texte d'un format du glisser (UTF-16 si `wide`), ou rien.
    unsafe fn reg_format(n: &str) -> u16 {
        use windows_sys::Win32::System::DataExchange::RegisterClipboardFormatW;
        let w: Vec<u16> = n.encode_utf16().chain(Some(0)).collect();
        RegisterClipboardFormatW(w.as_ptr()) as u16
    }

    #[repr(C)]
    struct StreamVtbl {
        qi: usize,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        read: unsafe extern "system" fn(*mut c_void, *mut c_void, u32, *mut u32) -> HRESULT,
    }

    /// Fichiers "virtuels" (pièces jointes Outlook, fichiers dans un ZIP, téléphone…) : ils
    /// n'existent pas sur le disque, l'appli d'origine les fournit (FileGroupDescriptorW +
    /// FileContents). On les écrit dans un dossier temporaire pour les envoyer comme les autres.
    pub(super) unsafe fn virtual_files(data: *mut c_void) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if data.is_null() {
            return out;
        }
        let vtbl = *(data as *const *const DataObjectVtbl);
        let (cf_desc, cf_contents) = (reg_format("FileGroupDescriptorW"), reg_format("FileContents"));
        let fmt = FormatEtc { cf: cf_desc, ptd: std::ptr::null_mut(), aspect: 1, lindex: -1, tymed: 1 };
        let mut med = StgMedium { tymed: 0, data: std::ptr::null_mut(), release: std::ptr::null_mut() };
        if ((*vtbl).get_data)(data, &fmt, &mut med) != S_OK {
            return out;
        }
        let desc = if med.tymed == 1 && !med.data.is_null() { global_bytes(med.data) } else { Vec::new() };
        ReleaseStgMedium(&mut med);
        let count = desc.get(..4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).unwrap_or(0);
        // Dossier temporaire (les 10 derniers gardés).
        let base = crate::config::dir().join("virtual");
        if let Ok(rd) = std::fs::read_dir(&base) {
            let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            dirs.sort();
            let n = dirs.len();
            for d in dirs.into_iter().take(n.saturating_sub(10)) {
                let _ = std::fs::remove_dir_all(d);
            }
        }
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
        let dest = base.join(format!("{stamp:015}"));
        let mut total: u64 = 0;
        for i in 0..count.min(1000) {
            // FILEDESCRIPTORW : 592 octets ; attributs à +36, taille à +64/+68, nom à +72.
            let Some(fd) = desc.get(4 + i * 592..4 + (i + 1) * 592) else { break };
            let attrs = u32::from_le_bytes(fd[36..40].try_into().unwrap());
            let size = (u32::from_le_bytes(fd[64..68].try_into().unwrap()) as u64) << 32 | u32::from_le_bytes(fd[68..72].try_into().unwrap()) as u64;
            let name: Vec<u16> = fd[72..592].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
            let name = String::from_utf16_lossy(&name);
            let parts: Vec<String> =
                name.split(['\\', '/']).filter(|c| !c.is_empty() && *c != "." && *c != "..").map(crate::bulk::portable_name).collect();
            if parts.is_empty() {
                continue;
            }
            let path = parts.iter().fold(dest.clone(), |p, c| p.join(c));
            let top = dest.join(&parts[0]);
            if !out.contains(&top) {
                out.push(top);
            }
            if attrs & 0x10 != 0 {
                let _ = std::fs::create_dir_all(&path);
                continue;
            }
            total += size;
            if total > 500 << 20 {
                crate::config::log("fichiers virtuels trop gros (> 500 Mo) : arrêt");
                break;
            }
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            // Contenu : HGLOBAL (1) ou IStream (4).
            let fmt = FormatEtc { cf: cf_contents, ptd: std::ptr::null_mut(), aspect: 1, lindex: i as i32, tymed: 1 | 4 };
            let mut med = StgMedium { tymed: 0, data: std::ptr::null_mut(), release: std::ptr::null_mut() };
            if ((*vtbl).get_data)(data, &fmt, &mut med) != S_OK {
                continue;
            }
            let mut bytes = Vec::new();
            if med.tymed == 1 && !med.data.is_null() {
                bytes = global_bytes(med.data);
                if size > 0 && (bytes.len() as u64) > size {
                    bytes.truncate(size as usize);
                }
            } else if med.tymed == 4 && !med.data.is_null() {
                let stream = med.data;
                let svt = *(stream as *const *const StreamVtbl);
                let mut buf = vec![0u8; 1 << 20];
                loop {
                    let mut n = 0u32;
                    let r = ((*svt).read)(stream, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut n);
                    if n == 0 || r < 0 {
                        break;
                    }
                    bytes.extend_from_slice(&buf[..n as usize]);
                    if bytes.len() as u64 > 500 << 20 {
                        break;
                    }
                }
            }
            ReleaseStgMedium(&mut med);
            let _ = std::fs::write(&path, &bytes);
        }
        if !out.is_empty() {
            crate::config::log(&format!("{} élément(s) virtuel(s) préparé(s) pour l'envoi", out.len()));
        }
        out
    }

    unsafe fn text_of(data: *mut c_void, cf: u16, wide: bool) -> Option<String> {
        let vtbl = *(data as *const *const DataObjectVtbl);
        let fmt = FormatEtc { cf, ptd: std::ptr::null_mut(), aspect: 1, lindex: -1, tymed: 1 };
        let mut med = StgMedium { tymed: 0, data: std::ptr::null_mut(), release: std::ptr::null_mut() };
        if ((*vtbl).get_data)(data, &fmt, &mut med) != S_OK {
            return None;
        }
        let bytes = if med.tymed == 1 && !med.data.is_null() { global_bytes(med.data) } else { Vec::new() };
        ReleaseStgMedium(&mut med);
        let text = if wide {
            let u: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
            String::from_utf16_lossy(&u)
        } else {
            String::from_utf8_lossy(bytes.split(|b| *b == 0).next().unwrap_or(&[])).into_owned()
        };
        Some(text.trim().to_string()).filter(|t| !t.is_empty())
    }

    unsafe fn url_of(data: *mut c_void) -> Option<String> {
        use windows_sys::Win32::System::DataExchange::RegisterClipboardFormatW;
        if data.is_null() {
            return None;
        }
        let reg = |n: &str| {
            let w: Vec<u16> = n.encode_utf16().chain(Some(0)).collect();
            RegisterClipboardFormatW(w.as_ptr()) as u16
        };
        [(reg("UniformResourceLocatorW"), true), (reg("UniformResourceLocator"), false), (13u16, true)]
            .into_iter()
            .filter_map(|(cf, wide)| text_of(data, cf, wide))
            .find(|t| crate::proto::safe_url(t).is_some())
    }

    /// IUnknown {00000000-…-C000-000000000046} ou IDropTarget {00000122-…}.
    fn is_ours(g: &GUID) -> bool {
        (g.data1 == 0 || g.data1 == 0x122) && g.data2 == 0 && g.data3 == 0 && g.data4 == [0xC0, 0, 0, 0, 0, 0, 0, 0x46]
    }

    unsafe extern "system" fn qi(this: *mut Target, riid: *const GUID, out: *mut *mut c_void) -> HRESULT {
        if out.is_null() {
            return E_NOINTERFACE;
        }
        if !riid.is_null() && is_ours(&*riid) {
            add_ref(this);
            *out = this as *mut c_void;
            S_OK
        } else {
            *out = std::ptr::null_mut();
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn add_ref(this: *mut Target) -> u32 {
        (*this).refs.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut Target) -> u32 {
        // Objet unique qui vit autant que l'appli : jamais libéré.
        (*this).refs.fetch_sub(1, Ordering::Relaxed).saturating_sub(1).max(1)
    }

    unsafe fn files_of(data: *mut c_void) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if data.is_null() {
            return out;
        }
        let vtbl = *(data as *const *const DataObjectVtbl);
        let fmt = FormatEtc { cf: CF_HDROP, ptd: std::ptr::null_mut(), aspect: 1, lindex: -1, tymed: 1 };
        let mut med = StgMedium { tymed: 0, data: std::ptr::null_mut(), release: std::ptr::null_mut() };
        if ((*vtbl).get_data)(data, &fmt, &mut med) != S_OK {
            return out;
        }
        if med.tymed == 1 && !med.data.is_null() {
            let h = med.data as HDROP;
            let n = DragQueryFileW(h, u32::MAX, std::ptr::null_mut(), 0);
            for i in 0..n {
                let len = DragQueryFileW(h, i, std::ptr::null_mut(), 0);
                let mut buf = vec![0u16; len as usize + 1];
                DragQueryFileW(h, i, buf.as_mut_ptr(), buf.len() as u32);
                out.push(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])));
            }
        }
        ReleaseStgMedium(&mut med);
        out
    }

    unsafe fn set_effect(effect: *mut u32, has_files: bool) {
        if !effect.is_null() {
            *effect = if has_files && *effect & DROPEFFECT_COPY != 0 { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
        }
    }

    unsafe extern "system" fn drag_enter(_this: *mut Target, data: *mut c_void, _keys: u32, _pt: Pt, effect: *mut u32) -> HRESULT {
        let mut files = files_of(data);
        if files.is_empty() {
            files = virtual_files(data);
        }
        let url = if files.is_empty() { url_of(data) } else { None };
        let has = !files.is_empty() || url.is_some();
        *FILES.lock().unwrap() = (!files.is_empty()).then(|| (Instant::now(), files));
        *URL.lock().unwrap() = url.map(|u| (Instant::now(), u));
        set_effect(effect, has);
        S_OK
    }

    unsafe extern "system" fn drag_over(_this: *mut Target, _keys: u32, _pt: Pt, effect: *mut u32) -> HRESULT {
        let mut f = FILES.lock().unwrap();
        if let Some((t, _)) = f.as_mut() {
            *t = Instant::now();
        }
        let mut u = URL.lock().unwrap();
        if let Some((t, _)) = u.as_mut() {
            *t = Instant::now();
        }
        set_effect(effect, f.is_some() || u.is_some());
        S_OK
    }

    unsafe extern "system" fn drag_leave(_this: *mut Target) -> HRESULT {
        S_OK
    }

    unsafe extern "system" fn drop(_this: *mut Target, _data: *mut c_void, _keys: u32, _pt: Pt, effect: *mut u32) -> HRESULT {
        // Lâché sur la bande sans passer : rien.
        set_effect(effect, false);
        S_OK
    }

    /// À appeler une fois sur le thread principal. Faux si OLE est indisponible.
    pub fn register(strip: HWND) -> bool {
        unsafe {
            let r = OleInitialize(std::ptr::null_mut());
            if r < 0 {
                crate::config::log(&format!("glisser-déposer indisponible (OLE {r:#x})"));
                return false;
            }
            let target = Box::into_raw(Box::new(Target { vtbl: &VTBL, refs: AtomicU32::new(1) }));
            let r = RegisterDragDrop(strip, target as *mut c_void);
            if r < 0 {
                crate::config::log(&format!("glisser-déposer indisponible (RegisterDragDrop {r:#x})"));
            }
            r >= 0
        }
    }

    /// Lien glissé au-dessus de la bande dans les 3 dernières secondes.
    pub fn take_recent_url() -> Option<String> {
        match URL.lock().unwrap().take() {
            Some((t, u)) if t.elapsed() < Duration::from_secs(3) => Some(u),
            _ => None,
        }
    }

    /// Fichiers glissés au-dessus de la bande dans les 3 dernières secondes.
    pub fn take_recent() -> Vec<PathBuf> {
        match FILES.lock().unwrap().take() {
            Some((t, files)) if t.elapsed() < Duration::from_secs(3) => files,
            _ => Vec::new(),
        }
    }
}

const DROP_STRIP: i32 = 6;

/// Dernière entrée brute de la souris et dernier appel du crochet (ms, GetTickCount64).
static LAST_RAW_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static LAST_HOOK_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Au-delà, un déplacement entre deux évènements n'est pas un vrai mouvement de souris.
const MAX_STEP: i32 = 400;
const DROP_LEN: i32 = 400;

/// Disposition de clavier de l'appli au premier plan.
unsafe fn foreground_layout() -> HKL {
    let tid = GetWindowThreadProcessId(GetForegroundWindow(), null_mut());
    GetKeyboardLayout(tid)
}

fn left_button_down() -> bool {
    unsafe { GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000 != 0 }
}

// ---------------------------------------------------------------- démarrage

pub fn main() {
    // Petites fenêtres au style de Traverse (processus à part, qui se ferment après usage).
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        Some("--dialog") => {
            let get = |i: usize| args.get(i).cloned().unwrap_or_default();
            let yes = crate::settings::run_dialog(&get(2), &get(3), &get(4));
            std::process::exit(if yes { 0 } else { 1 });
        }
        Some("--viewer") => {
            let get = |i: usize| args.get(i).cloned().unwrap_or_default();
            crate::settings::run_viewer(std::path::Path::new(&get(2)), &get(3));
            return;
        }
        Some("--shelf") => {
            crate::settings::run_shelf();
            return;
        }
        Some("--search") => {
            let get = |i: usize| args.get(i).cloned().unwrap_or_default();
            crate::settings::run_search(get(2).parse().unwrap_or(0), &get(3));
            return;
        }
        Some("--qr") => {
            crate::settings::run_qr(&args.get(2).cloned().unwrap_or_default(), args.get(3).is_some_and(|a| a == "--app"));
            return;
        }
        Some("--clock") => {
            let name = wide("Local\\TraverseClock");
            unsafe {
                CreateMutexW(null(), 0, name.as_ptr());
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    return;
                }
            }
            crate::settings::run_clock();
            return;
        }
        Some("--toast") => {
            crate::settings::run_toast(&args.get(2).cloned().unwrap_or_default());
            return;
        }
        _ => {}
    }
    if std::env::args().any(|a| a == "--transfers") {
        let name = wide("Local\\TraverseTransfers");
        unsafe {
            CreateMutexW(null(), 0, name.as_ptr());
            if GetLastError() == ERROR_ALREADY_EXISTS {
                return;
            }
        }
        crate::settings::run_transfers();
        return;
    }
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
    // Clic droit › Envoyer vers › Traverse : l'Explorateur passe les fichiers choisis.
    if std::env::args().any(|a| a == "--send") {
        let files: Vec<String> = std::env::args().skip(1).filter(|a| a != "--send").collect();
        let list = std::env::temp_dir().join(format!("traverse-send-{}.txt", std::process::id()));
        if std::fs::write(&list, files.join("\n")).is_ok() {
            crate::ctl::request(&format!("send-files={}", list.display()));
        }
        return;
    }
    if std::env::args().any(|a| a == "--uninstall") {
        uninstall();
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
                if !std::env::args().any(|a| a == "--autostart") {
                    crate::ctl::request("open-settings");
                }
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        };
        if after_update {
            // Fenêtre de réglages de l'ancienne version : fermée (elle se rouvre à jour).
            let title = wide(crate::settings::WINDOW_TITLE);
            let h = FindWindowW(null(), title.as_ptr());
            if !h.is_null() {
                PostMessageW(h, WM_CLOSE, 0, 0);
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            if let Ok(me) = std::env::current_exe() {
                kill_others(&me);
            }
        }
        if let Ok(me) = std::env::current_exe() {
            for f in me.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten() {
                let n = f.file_name().to_string_lossy().to_lowercase();
                if n.starts_with("traverse.") && n.ends_with(".old") {
                    let _ = std::fs::remove_file(f.path());
                }
            }
            if same_path(&me, &install_path()) {
                std::thread::spawn(|| {
                    clean_autostart();
                    register_app(false);
                });
            }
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
        let drop_class = wide("TraverseDrop");
        wc.lpfnWndProc = Some(DefWindowProcW);
        wc.lpszClassName = drop_class.as_ptr();
        RegisterClassW(&wc);
        let mut drop_strip = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            drop_class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            DROP_STRIP,
            DROP_LEN,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        if !drop_strip.is_null() {
            SetLayeredWindowAttributes(drop_strip, 0, 1, LWA_ALPHA);
            if !dnd::register(drop_strip) {
                DestroyWindow(drop_strip);
                drop_strip = null_mut();
            }
        }
        // WDA_EXCLUDEFROMCAPTURE : l'overlay n'apparaît pas dans ses propres captures.
        let live_capture = SetWindowDisplayAffinity(overlay, 0x11) != 0;
        config::log(&format!("capture en direct de l'écran : {live_capture}"));
        MAIN_HWND.store(overlay, Ordering::Relaxed);
        watch_power(overlay);

        // Mouvements bruts de la souris, même sans le focus.
        let rid = [
            RAWINPUTDEVICE { usUsagePage: 0x01, usUsage: 0x02, dwFlags: RIDEV_INPUTSINK, hwndTarget: overlay },
            // Clavier : pour les raccourcis texte (rien n'est gardé au-delà du mot en cours).
            RAWINPUTDEVICE { usUsagePage: 0x01, usUsage: 0x06, dwFlags: RIDEV_INPUTSINK, hwndTarget: overlay },
        ];
        RegisterRawInputDevices(rid.as_ptr(), 2, size_of::<RAWINPUTDEVICE>() as u32);

        let cfg = Config::load();
        crate::i18n::set_lang(&cfg.lang);
        config::log(&format!("démarrage v{} ({})", env!("CARGO_PKG_VERSION"), cfg.name));
        let tray = match Tray::new() {
            Ok(t) => Some(t),
            Err(e) => {
                config::log(&format!("icône impossible : {e}"));
                None
            }
        };
        let mut engine = Engine::new(cfg);
        let start_net = |cfg: &Config| Net::start(cfg, crate::app::enqueue_net);
        let net = start_net(&engine.cfg).or_else(|e| {
            config::log(&format!("port {} indisponible : {e}", crate::proto::PORT));
            log_port_owner();
            // Nous sommes la seule instance (verrou plus haut) : les autres Traverse.exe sont des restes.
            if let Ok(me) = std::env::current_exe() {
                kill_others(&me);
            }
            start_net(&engine.cfg)
        });
        match net {
            Ok(n) => {
                crate::audio::restore_mute();
                crate::audio::start(n.sender());
                crate::extras::init();
                crate::shared::init();
                engine.net = Some(n)
            }
            Err(e) => {
                config::log(&format!("réseau impossible : {e}"));
                // Lancé par une ancienne version qui nous a passé son socket : on se relance proprement.
                if after_update && !std::env::args().any(|a| a == "--clean") {
                    if let Ok(me) = std::env::current_exe() {
                        let portable = std::env::args().any(|a| a == "--portable");
                        let args = if portable { "--after-update --clean --portable" } else { "--after-update --clean" };
                        if spawn_clean(&me, args).is_ok() {
                            CloseHandle(_mutex);
                            std::process::exit(0);
                        }
                    }
                }
                message_box(&crate::i18n::trf("Network unavailable (port {} in use?): {}", &[&crate::proto::PORT.to_string(), &e.to_string()]));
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
            drop_strip,
            strip_visible: false,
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
