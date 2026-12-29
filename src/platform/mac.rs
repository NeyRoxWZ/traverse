//! macOS : CGEventTap (détection + capture), CGEventPost (injection),
//! NSWindow transparente (animation), NSApplication sans icône de Dock.
//!
//! Demande la permission Accessibilité au premier lancement.

#![allow(non_upper_case_globals, non_snake_case, clippy::upper_case_acronyms)]

use crate::app::Runtime;
use crate::config::{self, Config};
use crate::detect::Edge;
use crate::engine::{Backend, Engine, Rect};
use crate::keymap;
use crate::net::Net;
use crate::overlay::{self, Fx};
use crate::ui::Tray;
use crate::update;
use core::ffi::{c_char, c_void};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send, Encode, Encoding};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

pub type Rt = Runtime<Mac>;

// ---------------------------------------------------------------- FFI

type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;
type CGEventRef = *mut c_void;
type CFMachPortRef = *mut c_void;
type CFRunLoopRef = *mut c_void;
type CFRunLoopSourceRef = *mut c_void;
type CFRunLoopTimerRef = *mut c_void;
type CGContextRef = *mut c_void;
type CGImageRef = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct CGPoint {
    x: f64,
    y: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct CGSize {
    width: f64,
    height: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

unsafe impl Encode for CGPoint {
    const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
}
unsafe impl Encode for CGSize {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
}
unsafe impl Encode for CGRect {
    const ENCODING: Encoding = Encoding::Struct("CGRect", &[CGPoint::ENCODING, CGSize::ENCODING]);
}

type TapCallback = extern "C" fn(*mut c_void, u32, CGEventRef, *mut c_void) -> CGEventRef;
type TimerCallback = extern "C" fn(CFRunLoopTimerRef, *mut c_void);

#[link(name = "AppKit", kind = "framework")]
extern "C" {}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopCommonModes: CFStringRef;
    static kCFBooleanTrue: CFTypeRef;
    fn CFNumberCreate(alloc: CFTypeRef, ty: isize, value: *const c_void) -> CFTypeRef;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    fn CFRelease(x: CFTypeRef);
    fn CFRunLoopGetMain() -> CFRunLoopRef;
    fn CFRunLoopAddSource(rl: CFRunLoopRef, src: CFRunLoopSourceRef, mode: CFStringRef);
    fn CFMachPortCreateRunLoopSource(alloc: CFTypeRef, port: CFMachPortRef, order: isize) -> CFRunLoopSourceRef;
    fn CFRunLoopTimerCreate(
        alloc: CFTypeRef,
        fire: f64,
        interval: f64,
        flags: u64,
        order: isize,
        cb: TimerCallback,
        ctx: *mut c_void,
    ) -> CFRunLoopTimerRef;
    fn CFRunLoopAddTimer(rl: CFRunLoopRef, t: CFRunLoopTimerRef, mode: CFStringRef);
    fn CFRunLoopTimerInvalidate(t: CFRunLoopTimerRef);
    fn CFAbsoluteTimeGetCurrent() -> f64;
    fn CFStringCreateWithCString(alloc: CFTypeRef, s: *const c_char, enc: u32) -> CFStringRef;
    fn CFDictionaryCreate(
        alloc: CFTypeRef,
        keys: *const CFTypeRef,
        values: *const CFTypeRef,
        n: isize,
        kcb: *const c_void,
        vcb: *const c_void,
    ) -> CFTypeRef;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventTapCreate(tap: u32, place: u32, options: u32, mask: u64, cb: TapCallback, user: *mut c_void) -> CFMachPortRef;
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    fn CGEventGetIntegerValueField(ev: CGEventRef, field: u32) -> i64;
    fn CGEventGetDoubleValueField(ev: CGEventRef, field: u32) -> f64;
    fn CGEventSetIntegerValueField(ev: CGEventRef, field: u32, v: i64);
    fn CGEventGetFlags(ev: CGEventRef) -> u64;
    fn CGEventSetFlags(ev: CGEventRef, f: u64);
    fn CGEventSetType(ev: CGEventRef, ty: u32);
    fn CGEventGetLocation(ev: CGEventRef) -> CGPoint;
    fn CGEventCreate(src: *mut c_void) -> CGEventRef;
    fn CGEventCreateMouseEvent(src: *mut c_void, ty: u32, pos: CGPoint, button: u32) -> CGEventRef;
    fn CGEventCreateKeyboardEvent(src: *mut c_void, key: u16, down: bool) -> CGEventRef;
    fn CGEventKeyboardGetUnicodeString(ev: CGEventRef, max: usize, actual: *mut usize, buf: *mut u16);
    fn CGEventKeyboardSetUnicodeString(ev: CGEventRef, len: usize, buf: *const u16);
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    fn CGEventCreateScrollWheelEvent2(src: *mut c_void, units: u32, count: u32, w1: i32, w2: i32, w3: i32) -> CGEventRef;
    fn CGEventPost(tap: u32, ev: CGEventRef);
    fn CGWarpMouseCursorPosition(p: CGPoint) -> i32;
    fn CGAssociateMouseAndMouseCursorPosition(connected: u32) -> i32;
    fn CGDisplayHideCursor(d: u32) -> i32;
    fn CGDisplayShowCursor(d: u32) -> i32;
    fn CGMainDisplayID() -> u32;
    fn CGGetActiveDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
    fn CGDisplayBounds(d: u32) -> CGRect;
    fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
    fn CGBitmapContextCreate(data: *mut c_void, w: usize, h: usize, bpc: usize, bpr: usize, cs: *mut c_void, info: u32) -> CGContextRef;
    fn CGBitmapContextCreateImage(ctx: CGContextRef) -> CGImageRef;
    fn CGContextDrawImage(ctx: CGContextRef, rect: CGRect, img: CGImageRef);
    fn CGDisplayCopyDisplayMode(d: u32) -> *mut c_void;
    fn CGDisplayModeGetPixelWidth(mode: *mut c_void) -> usize;
    static kCGDisplayStreamShowCursor: CFStringRef;
    static kCGDisplayStreamMinimumFrameTime: CFStringRef;
    fn CGDisplayStreamCreateWithDispatchQueue(d: u32, w: usize, h: usize, format: i32, props: CFTypeRef, queue: *mut c_void, handler: *const FrameBlock) -> *mut c_void;
    fn CGDisplayStreamStart(s: *mut c_void) -> i32;
    fn CGDisplayStreamStop(s: *mut c_void) -> i32;
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
    fn _CGSDefaultConnection() -> i32;
    fn CGSSetConnectionProperty(cid: i32, target: i32, key: CFStringRef, value: CFTypeRef) -> i32;
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    static kAXTrustedCheckOptionPrompt: CFStringRef;
    fn AXIsProcessTrustedWithOptions(opts: CFTypeRef) -> bool;
    fn AXIsProcessTrusted() -> bool;
}

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn TISCopyCurrentKeyboardLayoutInputSource() -> CFTypeRef;
    fn TISGetInputSourceProperty(src: CFTypeRef, key: CFStringRef) -> CFTypeRef;
    static kTISPropertyUnicodeKeyLayoutData: CFStringRef;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const c_void,
        key_code: u16,
        action: u16,
        modifiers: u32,
        kbd_type: u32,
        options: u32,
        dead_key_state: *mut u32,
        max_len: usize,
        actual_len: *mut usize,
        chars: *mut u16,
    ) -> i32;
    fn CFDataGetBytePtr(d: CFTypeRef) -> *const u8;
}

/// Caractère exact tapé par une touche (code Mac) avec Maj / Option sur la disposition active.
/// None pour une touche morte (^, ¨…) : elle est alors envoyée telle quelle.
fn layout_typed(keycode: u16, shift: bool, option: bool) -> Option<char> {
    unsafe {
        let src = TISCopyCurrentKeyboardLayoutInputSource();
        if src.is_null() {
            return None;
        }
        let data = TISGetInputSourceProperty(src, kTISPropertyUnicodeKeyLayoutData);
        let mut out = None;
        if !data.is_null() {
            let mut dead = 0u32;
            let mut buf = [0u16; 4];
            let mut len = 0usize;
            // Modificateurs Carbon >> 8 : 0x02 Maj, 0x08 Option. 0 = kUCKeyActionDown.
            let mods = (shift as u32) * 0x02 | (option as u32) * 0x08;
            let r = UCKeyTranslate(CFDataGetBytePtr(data) as *const c_void, keycode, 0, mods, LMGetKbdType() as u32, 0, &mut dead, buf.len(), &mut len, buf.as_mut_ptr());
            if r == 0 && len > 0 && dead == 0 {
                out = String::from_utf16_lossy(&buf[..len]).chars().next();
            }
        }
        CFRelease(src);
        out
    }
}

/// Caractère tapé par une touche (code Mac) sur la disposition active.
fn layout_char(keycode: u16) -> Option<char> {
    unsafe {
        let src = TISCopyCurrentKeyboardLayoutInputSource();
        if src.is_null() {
            return None;
        }
        let data = TISGetInputSourceProperty(src, kTISPropertyUnicodeKeyLayoutData);
        let mut out = None;
        if !data.is_null() {
            let mut dead = 0u32;
            let mut buf = [0u16; 4];
            let mut len = 0usize;
            // 3 = kUCKeyActionDisplay, 1 = sans touches mortes.
            let r = UCKeyTranslate(
                CFDataGetBytePtr(data) as *const c_void,
                keycode,
                3,
                0,
                LMGetKbdType() as u32,
                1,
                &mut dead,
                buf.len(),
                &mut len,
                buf.as_mut_ptr(),
            );
            if r == 0 && len > 0 {
                out = String::from_utf16_lossy(&buf[..len]).chars().next().map(|c| c.to_lowercase().next().unwrap_or(c));
            }
        }
        CFRelease(src);
        out
    }
}

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOPMAssertionCreateWithName(ty: CFStringRef, level: u32, name: CFStringRef, id: *mut u32) -> i32;
    fn IOPMAssertionRelease(id: u32) -> i32;
    fn IORegisterForSystemPower(
        refcon: *mut c_void,
        port: *mut *mut c_void,
        callback: extern "C" fn(*mut c_void, u32, u32, *mut c_void),
        notifier: *mut u32,
    ) -> u32;
    fn IONotificationPortGetRunLoopSource(port: *mut c_void) -> CFRunLoopSourceRef;
    fn IOAllowPowerChange(kernel_port: u32, notification_id: isize) -> i32;
}

extern "C" {
    fn CGSessionCopyCurrentDictionary() -> CFTypeRef;
    fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> CFTypeRef;
    fn CGEventSourceSecondsSinceLastEventType(state: i32, ty: u32) -> f64;
    fn CFDictionaryGetValue(dict: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
    fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(queue: *const c_void, ctx: *mut c_void, work: extern "C" fn(*mut c_void));
    fn dispatch_time(when: u64, delta: i64) -> u64;
    fn dispatch_after_f(when: u64, queue: *const c_void, ctx: *mut c_void, work: extern "C" fn(*mut c_void));
}

// Types d'évènements CGEvent.
const LDOWN: u32 = 1;
const LUP: u32 = 2;
const RDOWN: u32 = 3;
const RUP: u32 = 4;
const MOVED: u32 = 5;
const LDRAG: u32 = 6;
const RDRAG: u32 = 7;
const KEYDOWN: u32 = 10;
const KEYUP: u32 = 11;
const FLAGS_CHANGED: u32 = 12;
const SCROLL: u32 = 22;
/// Gestes du trackpad (pincement, rotation…) et gestes du Dock (bureaux, Mission Control).
const GESTURE: u32 = 29;
const DOCK: u32 = 30;
/// Champs des gestes (non documentés, relevés sur macOS) : type HID, phase, sens, avancement, zoom.
const F_GESTURE_TYPE: u32 = 110;
const F_GESTURE_ZOOM: u32 = 113;
const F_SWIPE_MOTION: u32 = 123;
const F_SWIPE_PROGRESS: u32 = 124;
const F_GESTURE_PHASE: u32 = 132;
const ODOWN: u32 = 25;
const OUP: u32 = 26;
const ODRAG: u32 = 27;
const TAP_DISABLED_TIMEOUT: u32 = 0xFFFF_FFFE;
const TAP_DISABLED_USER: u32 = 0xFFFF_FFFF;

// Champs CGEvent.
const F_CLICK_STATE: u32 = 1;
const F_BUTTON_NUMBER: u32 = 3;
const F_DELTA_X: u32 = 4;
const F_DELTA_Y: u32 = 5;
const F_KEYCODE: u32 = 9;
const F_USER_DATA: u32 = 42;
const F_POINT_DELTA_1: u32 = 96;
const F_POINT_DELTA_2: u32 = 97;

/// Marque nos évènements injectés pour que notre propre tap les ignore.
const MAGIC: i64 = 0x5452_4156; // "TRAV"
const HID_TAP: u32 = 0;
const SESSION_TAP: u32 = 1;

// Masques de modificateurs (génériques | gauche/droite).
const M_SHIFT: u64 = 0x20000;
const M_CTRL: u64 = 0x40000;
const M_ALT: u64 = 0x80000;
const M_CMD: u64 = 0x100000;

/// keycode Mac d'un modificateur → (bit gauche/droite, masque générique).
fn modifier_bits(vk: u16) -> Option<(u64, u64)> {
    Some(match vk {
        0x3B => (0x1, M_CTRL),
        0x3E => (0x2000, M_CTRL),
        0x38 => (0x2, M_SHIFT),
        0x3C => (0x4, M_SHIFT),
        0x3A => (0x20, M_ALT),
        0x3D => (0x40, M_ALT),
        0x37 => (0x8, M_CMD),
        0x36 => (0x10, M_CMD),
        _ => return None,
    })
}

// ---------------------------------------------------------------- état global (thread principal)

thread_local! {
    static RT: RefCell<Option<Rt>> = const { RefCell::new(None) };
    static TAP: Cell<CFMachPortRef> = const { Cell::new(null_mut()) };
}

pub fn with_rt<R>(f: impl FnOnce(&mut Rt) -> R) -> Option<R> {
    RT.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

extern "C" fn run_job(ctx: *mut c_void) {
    let job = unsafe { Box::from_raw(ctx as *mut Box<dyn FnOnce() + Send>) };
    job();
}

pub fn run_on_main(f: impl FnOnce() + Send + 'static) {
    let job: Box<Box<dyn FnOnce() + Send>> = Box::new(Box::new(f));
    unsafe { dispatch_async_f(&_dispatch_main_q as *const c_void, Box::into_raw(job) as *mut c_void, run_job) };
}

fn schedule_motion_flush() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static SCHEDULED: AtomicBool = AtomicBool::new(false);
    extern "C" fn flush_cb(_: *mut c_void) {
        SCHEDULED.store(false, Ordering::Release);
        with_rt(|rt| rt.engine.flush_motion());
    }
    if !SCHEDULED.swap(true, Ordering::AcqRel) {
        unsafe {
            let when = dispatch_time(0, 4_000_000);
            dispatch_after_f(when, &_dispatch_main_q as *const c_void, null_mut(), flush_cb);
        }
    }
}

pub fn quit() {
    run_on_main(|| {
        let rt = RT.with(|r| r.try_borrow_mut().ok().and_then(|mut g| g.take()));
        drop(rt);
        std::process::exit(0);
    });
}

fn cfstr(s: &str) -> CFStringRef {
    let c = std::ffi::CString::new(s).unwrap();
    unsafe { CFStringCreateWithCString(null(), c.as_ptr(), 0x0800_0100) }
}

// ---------------------------------------------------------------- installation / système

fn app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let app = exe.parent()?.parent()?.parent()?.to_path_buf();
    (app.extension()? == "app").then_some(app)
}

fn launch_agent() -> PathBuf {
    config::home().join("Library/LaunchAgents/app.traverse.Traverse.plist")
}

pub fn autostart_enabled() -> bool {
    launch_agent().exists()
}

/// Lanceur au démarrage. `AssociatedBundleIdentifiers` : Réglages Système › Ouverture affiche
/// « Traverse » avec son logo (sinon l'icône générique « exec » du programme).
pub fn set_autostart(on: bool) {
    let p = launch_agent();
    if !on {
        let _ = std::fs::remove_file(p);
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\"><dict>\n\
<key>Label</key><string>app.traverse.Traverse</string>\n\
<key>ProgramArguments</key><array><string>{}</string><string>--autostart</string></array>\n\
<key>RunAtLoad</key><true/>\n\
<key>AssociatedBundleIdentifiers</key><string>app.traverse.Traverse</string>\n\
</dict></plist>\n",
        exe.display()
    );
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(p, plist);
}

/// Ouvre l'appli de réglages SwiftUI embarquée (Traverse.app/Contents/Helpers/TraverseSettings.app).
pub fn open_settings() {
    let Some(app) = app_bundle() else {
        config::log("réglages : Traverse ne tourne pas depuis un .app");
        return;
    };
    let helper = app.join("Contents/Helpers/TraverseSettings.app");
    let _ = std::process::Command::new("/usr/bin/open").arg(helper).spawn();
}

/// Remplace le .app par la nouvelle version puis relance.
pub fn install_update(zip: &Path) -> Result<(), String> {
    let app = app_bundle().ok_or("Traverse ne tourne pas depuis un .app")?;
    let tmp = zip.parent().ok_or("dossier invalide")?.join("unzipped");
    let _ = std::fs::remove_dir_all(&tmp);
    let ok = std::process::Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(zip)
        .arg(&tmp)
        .status()
        .map_err(|e| e.to_string())?
        .success();
    let new_app = tmp.join("Traverse.app");
    if !ok || !new_app.exists() {
        return Err("archive invalide".into());
    }
    let old = app.with_extension("app.old");
    let _ = std::fs::remove_dir_all(&old);
    std::fs::rename(&app, &old).map_err(|e| format!("déplacement : {e}"))?;
    if let Err(e) = std::fs::rename(&new_app, &app) {
        let _ = std::fs::rename(&old, &app);
        return Err(format!("remplacement : {e}"));
    }
    let _ = std::fs::remove_dir_all(&old);
    let _ = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(format!("sleep 1; /usr/bin/open -n '{}'", app.display()))
        .spawn();
    quit();
    Ok(())
}

// ---------------------------------------------------------------- écrans

thread_local! {
    static DISPLAYS_CACHE: RefCell<(f64, Vec<Rect>)> = const { RefCell::new((0.0, Vec::new())) };
}

fn invalidate_displays() {
    DISPLAYS_CACHE.with(|c| c.borrow_mut().0 = 0.0);
}

fn with_displays<R>(f: impl FnOnce(&[Rect]) -> R) -> R {
    let now = unsafe { CFAbsoluteTimeGetCurrent() };
    DISPLAYS_CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        if cache.1.is_empty() || now - cache.0 >= 1.0 {
            let mut ids = [0u32; 16];
            let mut n = 0u32;
            unsafe { CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut n) };
            cache.1.clear();
            for &d in &ids[..n as usize] {
                let b = unsafe { CGDisplayBounds(d) };
                cache.1.push(Rect {
                    l: b.origin.x as i32,
                    t: b.origin.y as i32,
                    r: (b.origin.x + b.size.width) as i32,
                    b: (b.origin.y + b.size.height) as i32,
                });
            }
            cache.0 = now;
        }
        f(&cache.1)
    })
}

fn displays() -> Vec<Rect> {
    with_displays(|ds| ds.to_vec())
}

fn on_screen(x: i32, y: i32) -> bool {
    with_displays(|ds| ds.iter().any(|r| x >= r.l && x < r.r && y >= r.t && y < r.b))
}

fn display_for(p: (i32, i32)) -> Rect {
    let dist = |r: &&Rect| {
        let dx = (r.l - p.0).max(0).max(p.0 - (r.r - 1));
        let dy = (r.t - p.1).max(0).max(p.1 - (r.b - 1));
        dx as i64 * dx as i64 + dy as i64 * dy as i64
    };
    with_displays(|ds| ds.iter().min_by_key(dist).copied().unwrap_or(Rect { l: 0, t: 0, r: 1440, b: 900 }))
}

fn primary_height() -> f64 {
    unsafe { CGDisplayBounds(CGMainDisplayID()).size.height }
}

fn cursor_f() -> CGPoint {
    unsafe {
        let ev = CGEventCreate(null_mut());
        let p = CGEventGetLocation(ev);
        CFRelease(ev as CFTypeRef);
        p
    }
}

// ---------------------------------------------------------------- backend

pub struct Mac {
    window: *mut AnyObject,
    layer: *mut AnyObject,
    visible: bool,
    ctx: CGContextRef,
    buf: Vec<u32>,
    ov: (i32, i32),
    timer: CFRunLoopTimerRef,
    capturing: bool,
    held: [bool; 5],
    flags: u64,
    last_click: (u8, f64, i64),
    cap: Vec<u32>,
    cap_ctx: CGContextRef,
    /// Touche panique à surveiller sur le clavier du Mac pendant qu'il est piloté.
    watch_panic: Option<(u8, u16)>,
    /// Raccourci « changer d'ordinateur » (hors pilotage).
    watch_switch: Option<(u8, u16)>,
    /// Compteur du presse-papier "glisser" au dernier clic gauche (pour savoir si un glisser a commencé).
    drag_mark: isize,
    /// Plein écran au premier plan : (heure du test, résultat), pour ne pas le refaire à chaque mouvement.
    fullscreen_cache: Cell<(f64, bool)>,
    /// Assertion « pas de veille » pendant qu'on est piloté (0 = aucune).
    awake: u32,
    /// Reste de molette pas encore injecté (x, y).
    wheel: (i32, i32),
    /// Dernière position demandée au curseur, et quand (voir `at`).
    placed: Option<(CGPoint, f64)>,
}

impl Mac {
    /// Position du curseur. Juste après un mouvement injecté, macOS rend encore l'ancienne :
    /// repartir d'elle annulerait les mouvements qui arrivent groupés (Wi-Fi), et le curseur
    /// n'avancerait presque plus.
    fn at(&self) -> CGPoint {
        match self.placed {
            Some((p, t)) if unsafe { CFAbsoluteTimeGetCurrent() } - t < 0.1 => p,
            _ => cursor_f(),
        }
    }

    fn post(ev: CGEventRef) {
        unsafe {
            CGEventSetIntegerValueField(ev, F_USER_DATA, MAGIC);
            CGEventPost(HID_TAP, ev);
            CFRelease(ev as CFTypeRef);
        }
    }

    fn generic_flags(&self) -> u64 {
        let mut f = self.flags;
        for (lr, generic) in [(0x1 | 0x2000, M_CTRL), (0x2 | 0x4, M_SHIFT), (0x20 | 0x40, M_ALT), (0x8 | 0x10, M_CMD)] {
            if self.flags & lr != 0 {
                f |= generic;
            }
        }
        f
    }
}

type WindowListCreateImage = unsafe extern "C" fn(CGRect, u32, u32, u32) -> CGImageRef;

/// CGWindowListCreateImage, cherché à l'exécution (déprécié par Apple mais toujours présent).
fn window_capture_fn() -> Option<WindowListCreateImage> {
    let p = unsafe { dlsym(-2isize as *mut c_void, c"CGWindowListCreateImage".as_ptr()) };
    (!p.is_null()).then(|| unsafe { std::mem::transmute::<*mut c_void, WindowListCreateImage>(p) })
}

/// Accessibilité accordée (sinon macOS ignore la souris/clavier injectés et le tap).
pub fn input_allowed() -> bool {
    unsafe { AXIsProcessTrusted() }
}

/// L'effet de déformation a besoin de l'autorisation "Enregistrement de l'écran".
pub fn screen_capture_allowed() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
}

pub fn request_screen_capture() {
    unsafe {
        CGRequestScreenCaptureAccess();
    }
}

// ---------------------------------------------------------------- presse-papier

fn nsstring(text: &str) -> *mut AnyObject {
    let c = std::ffi::CString::new(text.replace('\0', "")).unwrap_or_default();
    unsafe { msg_send![class!(NSString), stringWithUTF8String: c.as_ptr()] }
}

fn nsstring_to(s: *mut AnyObject) -> Option<String> {
    if s.is_null() {
        return None;
    }
    let p: *const c_char = unsafe { msg_send![s, UTF8String] };
    (!p.is_null()).then(|| unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned())
}

fn pasteboard() -> *mut AnyObject {
    unsafe { msg_send![class!(NSPasteboard), generalPasteboard] }
}

/// Compteur qui change à chaque copie (pas besoin de lire le contenu).
pub fn clipboard_change_count() -> u64 {
    objc2::rc::autoreleasepool(|_| unsafe {
        let n: isize = msg_send![pasteboard(), changeCount];
        n as u64
    })
}

/// Texte actuellement dans le presse-papier, s'il y en a.
pub fn clipboard_text() -> Option<String> {
    objc2::rc::autoreleasepool(|_| unsafe {
        let s: *mut AnyObject = msg_send![pasteboard(), stringForType: nsstring("public.utf8-plain-text")];
        if s.is_null() {
            return None;
        }
        let p: *const c_char = msg_send![s, UTF8String];
        (!p.is_null()).then(|| std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned())
    })
}

unsafe fn nsdata_bytes(d: *mut AnyObject) -> Option<Vec<u8>> {
    if d.is_null() {
        return None;
    }
    let len: usize = msg_send![d, length];
    let p: *const c_void = msg_send![d, bytes];
    (!p.is_null() && len > 0).then(|| std::slice::from_raw_parts(p as *const u8, len).to_vec())
}

unsafe fn nsdata(bytes: &[u8]) -> *mut AnyObject {
    msg_send![class!(NSData), dataWithBytes: bytes.as_ptr() as *const c_void, length: bytes.len()]
}

/// Fichiers d'un presse-papier (une URL file:// par élément).
unsafe fn pasteboard_files(pb: *mut AnyObject) -> Vec<PathBuf> {
    let items: *mut AnyObject = msg_send![pb, pasteboardItems];
    let mut files = Vec::new();
    if items.is_null() {
        return files;
    }
    let n: usize = msg_send![items, count];
    for i in 0..n {
        let item: *mut AnyObject = msg_send![items, objectAtIndex: i];
        let s: *mut AnyObject = msg_send![item, stringForType: nsstring("public.file-url")];
        if s.is_null() {
            continue;
        }
        let url: *mut AnyObject = msg_send![class!(NSURL), URLWithString: s];
        if url.is_null() {
            continue;
        }
        let path: *mut AnyObject = msg_send![url, path];
        if let Some(p) = nsstring_to(path) {
            files.push(PathBuf::from(p));
        }
    }
    files
}

/// Une fenêtre de l'appli au premier plan occupe exactement tout un écran (jeu, vidéo…).
fn frontmost_fullscreen() -> bool {
    objc2::rc::autoreleasepool(|_| unsafe {
        let ws: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let app: *mut AnyObject = msg_send![ws, frontmostApplication];
        if app.is_null() {
            return false;
        }
        let pid: i32 = msg_send![app, processIdentifier];
        let mut ids = [0u32; 16];
        let mut n = 0u32;
        CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut n);
        let screens: Vec<CGRect> = ids[..n as usize].iter().map(|d| CGDisplayBounds(*d)).collect();
        // Fenêtres visibles, hors bureau (1 = à l'écran, 16 = sans le bureau).
        let list = CGWindowListCopyWindowInfo(1 | 16, 0) as *mut AnyObject;
        if list.is_null() {
            return false;
        }
        let num = |d: *mut AnyObject, k: &str| -> f64 {
            let v: *mut AnyObject = msg_send![d, objectForKey: nsstring(k)];
            if v.is_null() { f64::NAN } else { msg_send![v, doubleValue] }
        };
        let count: usize = msg_send![list, count];
        let mut full = false;
        for i in 0..count {
            let w: *mut AnyObject = msg_send![list, objectAtIndex: i];
            if num(w, "kCGWindowOwnerPID") as i32 != pid || num(w, "kCGWindowLayer") != 0.0 {
                continue;
            }
            let b: *mut AnyObject = msg_send![w, objectForKey: nsstring("kCGWindowBounds")];
            if b.is_null() {
                continue;
            }
            let (x, y, wd, ht) = (num(b, "X"), num(b, "Y"), num(b, "Width"), num(b, "Height"));
            full = screens.iter().any(|s| {
                (x - s.origin.x).abs() < 1.0 && (y - s.origin.y).abs() < 1.0 && (wd - s.size.width).abs() < 1.0 && (ht - s.size.height).abs() < 1.0
            });
            // Fenêtres de devant en premier : seule la plus haute de l'appli compte.
            break;
        }
        CFRelease(list as CFTypeRef);
        full
    })
}

/// Presse-papier du glisser-déposer en cours (rempli par le Finder pendant un glisser).
fn drag_pasteboard() -> *mut AnyObject {
    unsafe { msg_send![class!(NSPasteboard), pasteboardWithName: nsstring("Apple CFPasteboard drag")] }
}

fn drag_change_count() -> isize {
    objc2::rc::autoreleasepool(|_| unsafe { msg_send![drag_pasteboard(), changeCount] })
}

/// Contenu du presse-papier : fichiers, sinon texte, sinon image (PNG).
pub fn clipboard_read() -> Option<crate::bulk::Clip> {
    use crate::bulk::Clip;
    objc2::rc::autoreleasepool(|_| unsafe {
        let pb = pasteboard();
        let files = pasteboard_files(pb);
        if !files.is_empty() {
            return Some(Clip::Files(files));
        }
        if let Some(t) = clipboard_text().filter(|t| !t.is_empty()) {
            return Some(Clip::Text(t));
        }
        let png: *mut AnyObject = msg_send![pb, dataForType: nsstring("public.png")];
        if let Some(b) = nsdata_bytes(png) {
            return Some(Clip::Image(b));
        }
        // Captures d'écran et la plupart des applis : TIFF → converti en PNG.
        let tiff: *mut AnyObject = msg_send![pb, dataForType: nsstring("public.tiff")];
        if !tiff.is_null() {
            let rep: *mut AnyObject = msg_send![class!(NSBitmapImageRep), imageRepWithData: tiff];
            if !rep.is_null() {
                let props: *mut AnyObject = msg_send![class!(NSDictionary), dictionary];
                // NSBitmapImageFileTypePNG = 4
                let png: *mut AnyObject = msg_send![rep, representationUsingType: 4usize, properties: props];
                if let Some(b) = nsdata_bytes(png) {
                    return Some(Clip::Image(b));
                }
            }
        }
        None
    })
}

pub fn clipboard_write(clip: &crate::bulk::Clip) {
    use crate::bulk::Clip;
    match clip {
        Clip::Text(t) => set_clipboard_text(t),
        Clip::Image(png) => objc2::rc::autoreleasepool(|_| unsafe {
            let pb = pasteboard();
            let _: isize = msg_send![pb, clearContents];
            let data = nsdata(png);
            let _: bool = msg_send![pb, setData: data, forType: nsstring("public.png")];
            // TIFF en plus : certaines applis ne collent que ça.
            let rep: *mut AnyObject = msg_send![class!(NSBitmapImageRep), imageRepWithData: data];
            if !rep.is_null() {
                let tiff: *mut AnyObject = msg_send![rep, TIFFRepresentation];
                if !tiff.is_null() {
                    let _: bool = msg_send![pb, setData: tiff, forType: nsstring("public.tiff")];
                }
            }
        }),
        Clip::Files(paths) => objc2::rc::autoreleasepool(|_| unsafe {
            let pb = pasteboard();
            let _: isize = msg_send![pb, clearContents];
            let arr: *mut AnyObject = msg_send![class!(NSMutableArray), array];
            for p in paths {
                let url: *mut AnyObject = msg_send![class!(NSURL), fileURLWithPath: nsstring(&p.to_string_lossy())];
                if !url.is_null() {
                    let _: () = msg_send![arr, addObject: url];
                }
            }
            let _: bool = msg_send![pb, writeObjects: arr];
        }),
    }
}

// ---------------------------------------------------------------- verrouillage / veille

/// Écran verrouillé ? (sondé régulièrement)
pub fn screen_locked() -> Option<bool> {
    unsafe {
        let d = CGSessionCopyCurrentDictionary();
        if d.is_null() {
            return Some(false);
        }
        let key = cfstr("CGSSessionScreenIsLocked");
        let v = CFDictionaryGetValue(d, key as CFTypeRef);
        let locked = !v.is_null() && v == kCFBooleanTrue;
        CFRelease(key as CFTypeRef);
        CFRelease(d);
        Some(locked)
    }
}

/// Secondes depuis la dernière action de l'utilisateur (clavier, souris).
pub fn idle_secs() -> f64 {
    // État du matériel (HID), tous types d'évènements.
    unsafe { CGEventSourceSecondsSinceLastEventType(1, u32::MAX) }
}

/// Rallume l'écran (sans déverrouiller).
pub fn wake_screen() {
    let _ = std::process::Command::new("caffeinate").args(["-u", "-t", "2"]).spawn();
}

pub fn lock_screen() {
    unsafe {
        // Même chose que Ctrl+Cmd+Q.
        let h = dlopen(c"/System/Library/PrivateFrameworks/login.framework/Versions/Current/login".as_ptr(), 1);
        let f = if h.is_null() { null_mut() } else { dlsym(h, c"SACLockScreenImmediate".as_ptr()) };
        if !f.is_null() {
            let lock: extern "C" fn() -> i32 = std::mem::transmute(f);
            lock();
            return;
        }
    }
    let _ = std::process::Command::new("pmset").arg("displaysleepnow").spawn();
}

pub fn sleep_now() {
    let _ = std::process::Command::new("pmset").arg("sleepnow").spawn();
}

static POWER_PORT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

extern "C" fn power_cb(_refcon: *mut c_void, _service: u32, msg: u32, arg: *mut c_void) {
    const CAN_SLEEP: u32 = 0xE000_0270;
    const WILL_SLEEP: u32 = 0xE000_0280;
    let port = POWER_PORT.load(std::sync::atomic::Ordering::Relaxed);
    match msg {
        CAN_SLEEP => unsafe {
            IOAllowPowerChange(port, arg as isize);
        },
        WILL_SLEEP => {
            with_rt(|rt| rt.on_local_sleep());
            unsafe { IOAllowPowerChange(port, arg as isize) };
        }
        _ => {}
    }
}

/// Prévenu juste avant la mise en veille du Mac.
fn watch_sleep() {
    unsafe {
        let mut port: *mut c_void = null_mut();
        let mut notifier = 0u32;
        let root = IORegisterForSystemPower(null_mut(), &mut port, power_cb, &mut notifier);
        if root == 0 || port.is_null() {
            config::log("veille : surveillance impossible");
            return;
        }
        POWER_PORT.store(root, std::sync::atomic::Ordering::Relaxed);
        CFRunLoopAddSource(CFRunLoopGetMain(), IONotificationPortGetRunLoopSource(port), kCFRunLoopCommonModes);
    }
}

/// Question Oui/Non dans une fenêtre système (sans bloquer l'appli).
pub fn ask_yes_no(message: String, done: impl FnOnce(bool) + Send + 'static) {
    ask_choice(message, crate::i18n::tr("Accept"), crate::i18n::tr("Decline"), done);
}

/// Question à deux boutons (fenêtre système du Mac).
pub fn ask_choice(message: String, yes: &'static str, no: &'static str, done: impl FnOnce(bool) + Send + 'static) {
    std::thread::spawn(move || {
        // Les textes passent en arguments : pas d'injection possible dans le script.
        let out = std::process::Command::new("osascript")
            .args([
                "-e",
                "on run argv",
                "-e",
                "display dialog (item 1 of argv) with title \"Traverse\" buttons {item 2 of argv, item 3 of argv} default button (item 3 of argv) giving up after 60",
                "-e",
                "end run",
                &message,
                no,
                yes,
            ])
            .output();
        let reply = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        // Fenêtre expirée ("gave up:true") ou fermée : refus.
        done(reply.contains(&format!("button returned:{yes}")) && !reply.contains("gave up:true"));
    });
}

/// Désinstaller : plus de démarrage automatique, appli à la Corbeille, puis on quitte.
/// (Les réglages restent dans ~/Library/Application Support/Traverse.)
pub fn uninstall_self() {
    set_autostart(false);
    let _ = std::process::Command::new("pkill").args(["-x", "TraverseSettings"]).status();
    if let Some(app) = app_bundle() {
        objc2::rc::autoreleasepool(|_| unsafe {
            let fm: *mut AnyObject = msg_send![class!(NSFileManager), defaultManager];
            let url: *mut AnyObject = msg_send![class!(NSURL), fileURLWithPath: nsstring(&app.display().to_string())];
            let ok: bool = msg_send![fm, trashItemAtURL: url, resultingItemURL: null_mut::<*mut AnyObject>(), error: null_mut::<*mut AnyObject>()];
            config::log(&format!("désinstallation : appli mise à la Corbeille ({ok})"));
        });
    }
    quit();
}

/// Choisir des fichiers ou dossiers à envoyer (fenêtre du Finder).
pub fn pick_files(done: impl FnOnce(Vec<PathBuf>) + Send + 'static) {
    let paths = objc2::rc::autoreleasepool(|_| unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, activateIgnoringOtherApps: true];
        let panel: *mut AnyObject = msg_send![class!(NSOpenPanel), openPanel];
        let _: () = msg_send![panel, setCanChooseFiles: true];
        let _: () = msg_send![panel, setCanChooseDirectories: true];
        let _: () = msg_send![panel, setAllowsMultipleSelection: true];
        let _: () = msg_send![panel, setMessage: nsstring(crate::i18n::tr("Files to send to the other computer"))];
        let _: () = msg_send![panel, setPrompt: nsstring(crate::i18n::tr("Send"))];
        let r: isize = msg_send![panel, runModal];
        let mut out = Vec::new();
        if r == 1 {
            let urls: *mut AnyObject = msg_send![panel, URLs];
            let n: usize = msg_send![urls, count];
            for i in 0..n {
                let u: *mut AnyObject = msg_send![urls, objectAtIndex: i];
                let p: *mut AnyObject = msg_send![u, path];
                out.extend(nsstring_to(p).map(PathBuf::from));
            }
        }
        out
    });
    done(paths);
}

/// Bascule Verr. Maj (comme la touche physique).
fn toggle_caps_lock() {
    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IOServiceMatching(name: *const c_char) -> CFTypeRef;
        fn IOServiceGetMatchingService(main_port: u32, matching: CFTypeRef) -> u32;
        fn IOServiceOpen(service: u32, task: u32, kind: u32, connect: *mut u32) -> i32;
        fn IOServiceClose(connect: u32) -> i32;
        fn IOObjectRelease(obj: u32) -> i32;
        fn IOHIDGetModifierLockState(connect: u32, selector: i32, state: *mut bool) -> i32;
        fn IOHIDSetModifierLockState(connect: u32, selector: i32, state: bool) -> i32;
    }
    extern "C" {
        static mach_task_self_: u32;
    }
    unsafe {
        let service = IOServiceGetMatchingService(0, IOServiceMatching(c"IOHIDSystem".as_ptr()));
        if service == 0 {
            return;
        }
        let mut conn = 0u32;
        // 1 = kIOHIDParamConnectType ; sélecteur 1 = kIOHIDCapsLockState.
        if IOServiceOpen(service, mach_task_self_, 1, &mut conn) == 0 {
            let mut on = false;
            IOHIDGetModifierLockState(conn, 1, &mut on);
            IOHIDSetModifierLockState(conn, 1, !on);
            IOServiceClose(conn);
        }
        IOObjectRelease(service);
    }
}

/// Notification : bulle au style de Traverse, avec son logo, en haut à droite (aide SwiftUI).
/// Le centre de notifications de macOS refuse les applis signées par nous-mêmes, et
/// osascript les montre avec l'icône de l'Éditeur de script.
pub fn notify(text: &str) {
    if crate::extras::game_on() {
        return; // mode jeu : pas de bulle
    }
    static LAST: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);
    if let Some(helper) = app_bundle().map(|a| a.join("Contents/Helpers/TraverseSettings.app/Contents/MacOS/TraverseSettings")) {
        let mut last = LAST.lock().unwrap();
        // Une bulle à la fois : la nouvelle remplace l'ancienne.
        if let Some(mut c) = last.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        if let Ok(c) = std::process::Command::new(helper).arg("--toast").arg(text).spawn() {
            *last = Some(c);
            return;
        }
    }
    let _ = std::process::Command::new("osascript")
        .args(["-e", "on run argv", "-e", "display notification (item 1 of argv) with title \"Traverse\"", "-e", "end run", text])
        .spawn();
}

/// Langue préférée de l'utilisateur ("fr", "en"…).
pub fn system_language() -> String {
    objc2::rc::autoreleasepool(|_| unsafe {
        let langs: *mut AnyObject = msg_send![class!(NSLocale), preferredLanguages];
        if langs.is_null() {
            return "en".into();
        }
        let n: usize = msg_send![langs, count];
        if n == 0 {
            return "en".into();
        }
        let first: *mut AnyObject = msg_send![langs, objectAtIndex: 0usize];
        nsstring_to(first).map(|s| crate::i18n::code_from_locale(&s)).unwrap_or_else(|| "en".into())
    })
}

/// Ouvre un lien dans le navigateur par défaut.
pub fn open_url(url: &str) {
    let _ = std::process::Command::new("open").arg(url).spawn();
}

/// Capture de l'écran principal en PNG (autorisation « Enregistrement de l'écran »).
pub fn capture_screen(path: &Path) -> bool {
    std::process::Command::new("screencapture").args(["-x", "-t", "png"]).arg(path).status().is_ok_and(|s| s.success()) && path.exists()
}

#[link(name = "IOSurface", kind = "framework")]
extern "C" {
    fn IOSurfaceLock(s: *mut c_void, options: u32, seed: *mut u32) -> i32;
    fn IOSurfaceUnlock(s: *mut c_void, options: u32, seed: *mut u32) -> i32;
    fn IOSurfaceGetBaseAddress(s: *mut c_void) -> *const u8;
    fn IOSurfaceGetBytesPerRow(s: *mut c_void) -> usize;
    fn IOSurfaceGetWidth(s: *mut c_void) -> usize;
    fn IOSurfaceGetHeight(s: *mut c_void) -> usize;
}

extern "C" {
    static _NSConcreteGlobalBlock: c_void;
    fn dispatch_queue_create(label: *const c_char, attr: *const c_void) -> *mut c_void;
    fn dispatch_release(q: *mut c_void);
}

/// Bloc Objective-C sans variable capturée (donc global : aucune question de durée de vie).
#[repr(C)]
struct FrameBlock {
    isa: *const c_void,
    flags: i32,
    reserved: i32,
    invoke: extern "C" fn(*const FrameBlock, i32, u64, *mut c_void, *mut c_void),
    desc: &'static [usize; 2],
}
unsafe impl Sync for FrameBlock {}
static FRAME_BLOCK: FrameBlock = FrameBlock {
    isa: &raw const _NSConcreteGlobalBlock,
    flags: 1 << 28,
    reserved: 0,
    invoke: on_frame,
    desc: &[0, size_of::<FrameBlock>()],
};

/// Dernière image du flux d'écran (un seul flux à la fois), et si le flux est arrêté.
static FRAME: std::sync::Mutex<(Option<crate::app::Frame>, bool)> = std::sync::Mutex::new((None, true));
static FRAME_READY: std::sync::Condvar = std::sync::Condvar::new();

extern "C" fn on_frame(_b: *const FrameBlock, status: i32, _time: u64, surface: *mut c_void, _update: *mut c_void) {
    const COMPLETE: i32 = 0;
    const STOPPED: i32 = 3;
    let mut frame = None;
    if status == COMPLETE && !surface.is_null() {
        unsafe {
            if IOSurfaceLock(surface, 1, null_mut()) == 0 {
                let (w, h, row) = (IOSurfaceGetWidth(surface), IOSurfaceGetHeight(surface), IOSurfaceGetBytesPerRow(surface));
                let base = IOSurfaceGetBaseAddress(surface);
                if !base.is_null() && row >= w * 4 {
                    let mut px = Vec::with_capacity(w * h * 4);
                    for y in 0..h {
                        px.extend_from_slice(std::slice::from_raw_parts(base.add(y * row), w * 4));
                    }
                    frame = Some(crate::app::Frame { px, w, h });
                }
                IOSurfaceUnlock(surface, 1, null_mut());
            }
        }
    }
    let mut g = FRAME.lock().unwrap_or_else(|e| e.into_inner());
    if frame.is_some() {
        g.0 = frame;
    }
    if status == STOPPED {
        g.1 = true;
    }
    FRAME_READY.notify_all();
}

/// Écran principal en direct, souris comprise. macOS réduit l'image lui-même et n'en envoie
/// une que si quelque chose a changé : presque rien à calculer.
pub struct ScreenStream {
    stream: *mut c_void,
    queue: *mut c_void,
}

impl ScreenStream {
    pub fn open(max_w: usize, fps: u64) -> Option<ScreenStream> {
        unsafe {
            let d = CGMainDisplayID();
            let mode = CGDisplayCopyDisplayMode(d);
            if mode.is_null() {
                return None;
            }
            let real = CGDisplayModeGetPixelWidth(mode);
            CFRelease(mode as CFTypeRef);
            let b = CGDisplayBounds(d).size;
            let w = real.min(max_w);
            let h = (w as f64 * b.height / b.width) as usize;
            let every = 1.0 / fps as f64;
            const DOUBLE: isize = 13; // kCFNumberDoubleType
            let every = CFNumberCreate(null(), DOUBLE, &every as *const f64 as *const c_void);
            let keys = [kCGDisplayStreamShowCursor as *const c_void, kCGDisplayStreamMinimumFrameTime as *const c_void];
            let vals = [kCFBooleanTrue as *const c_void, every as *const c_void];
            let props = CFDictionaryCreate(null(), keys.as_ptr() as _, vals.as_ptr() as _, 2, &kCFTypeDictionaryKeyCallBacks as *const _ as _, &kCFTypeDictionaryValueCallBacks as *const _ as _);
            let queue = dispatch_queue_create(c"traverse.ecran".as_ptr(), null());
            *FRAME.lock().unwrap_or_else(|e| e.into_inner()) = (None, false);
            let stream = CGDisplayStreamCreateWithDispatchQueue(d, w, h, i32::from_be_bytes(*b"BGRA"), props as CFTypeRef, queue, &FRAME_BLOCK);
            CFRelease(props as CFTypeRef);
            CFRelease(every as CFTypeRef);
            if stream.is_null() || CGDisplayStreamStart(stream) != 0 {
                if !stream.is_null() {
                    CFRelease(stream as CFTypeRef);
                }
                dispatch_release(queue);
                return None;
            }
            Some(ScreenStream { stream, queue })
        }
    }

    /// Prochaine image ; `Ok(None)` si rien n'a bougé pendant `wait` ; `Err` si le flux est mort.
    pub fn next(&mut self, wait: std::time::Duration) -> Result<Option<crate::app::Frame>, ()> {
        let g = FRAME.lock().unwrap_or_else(|e| e.into_inner());
        let (mut g, _) = FRAME_READY.wait_timeout_while(g, wait, |g| g.0.is_none() && !g.1).unwrap_or_else(|e| e.into_inner());
        match g.0.take() {
            None if g.1 => Err(()),
            f => Ok(f),
        }
    }
}

impl Drop for ScreenStream {
    fn drop(&mut self) {
        unsafe { CGDisplayStreamStop(self.stream) };
        // Le flux ne peut être libéré qu'une fois l'arrêt confirmé ; sinon on le laisse en mémoire.
        let g = FRAME.lock().unwrap_or_else(|e| e.into_inner());
        let (g, _) = FRAME_READY.wait_timeout_while(g, std::time::Duration::from_secs(1), |g| !g.1).unwrap_or_else(|e| e.into_inner());
        if g.1 {
            unsafe {
                CFRelease(self.stream as CFTypeRef);
                dispatch_release(self.queue);
            }
        }
    }
}

/// Image d'aperçu de l'écran (réduite à 1280 px de large).
pub fn capture_preview(path: &Path) -> bool {
    capture_screen(path)
        && std::process::Command::new("sips").args(["-Z", "1280"]).arg(path).output().is_ok_and(|o| o.status.success())
}

/// Assistant qui filme et écrit les images sur sa sortie (voir camera.rs). Lancé directement, pas
/// par `open` : l'autorisation Caméra est alors celle de Traverse.
pub fn camera_process() -> Option<std::process::Child> {
    let bin = app_bundle()?.join("Contents/Helpers/TraverseSettings.app/Contents/MacOS/TraverseSettings");
    std::process::Command::new(bin).arg("--camera").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).spawn().ok()
}

/// Fenêtre d'aperçu de l'écran d'un autre ordinateur ; rend la main à sa fermeture.
pub fn show_preview(image: &Path, name: &str) {
    let Some(app) = app_bundle() else { return };
    let helper = app.join("Contents/Helpers/TraverseSettings.app");
    // -W : attend la fermeture de la fenêtre.
    let _ = std::process::Command::new("open").args(["-W", "-n"]).arg(helper).args(["--args", "--viewer"]).arg(image).arg(name).status();
}

/// Applis installées (nom → paquet .app), pour les ouvrir depuis un autre ordinateur.
pub fn app_list() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for dir in ["/Applications", "/Applications/Utilities", "/System/Applications", "/System/Applications/Utilities"]
        .iter()
        .map(PathBuf::from)
        .chain(std::iter::once(config::home().join("Applications")))
    {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "app") {
                let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                if !name.starts_with('.') {
                    out.push((name, p));
                }
            }
        }
    }
    out.sort_by_key(|(n, _)| n.to_lowercase());
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

/// Ouvre une appli de la liste par son nom.
pub fn launch_app(name: &str) -> bool {
    match app_list().into_iter().find(|(n, _)| n == name) {
        Some((_, p)) => std::process::Command::new("open").arg(p).spawn().is_ok(),
        None => false,
    }
}

/// Décalage horaire local (secondes).
pub fn utc_offset_secs() -> i64 {
    let out = std::process::Command::new("date").arg("+%z").output().ok();
    let z = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    parse_offset(&z)
}

fn parse_offset(z: &str) -> i64 {
    let sign = if z.starts_with('-') { -1 } else { 1 };
    let d: String = z.chars().filter(|c| c.is_ascii_digit()).collect();
    if d.len() != 4 {
        return 0;
    }
    sign * (d[..2].parse::<i64>().unwrap_or(0) * 3600 + d[2..].parse::<i64>().unwrap_or(0) * 60)
}

/// Raccourci texte : efface `erase` caractères puis tape `text` (dans l'appli au premier plan).
pub fn type_replace(erase: usize, text: String) {
    std::thread::spawn(move || unsafe {
        std::thread::sleep(std::time::Duration::from_millis(30));
        for _ in 0..erase {
            Mac::post(CGEventCreateKeyboardEvent(null_mut(), 51, true));
            Mac::post(CGEventCreateKeyboardEvent(null_mut(), 51, false));
        }
        for (i, part) in text.split('\n').enumerate() {
            if i > 0 {
                Mac::post(CGEventCreateKeyboardEvent(null_mut(), 36, true));
                Mac::post(CGEventCreateKeyboardEvent(null_mut(), 36, false));
            }
            let u: Vec<u16> = part.encode_utf16().collect();
            for chunk in u.chunks(16) {
                let down = CGEventCreateKeyboardEvent(null_mut(), 0, true);
                CGEventKeyboardSetUnicodeString(down, chunk.len(), chunk.as_ptr());
                Mac::post(down);
                let up = CGEventCreateKeyboardEvent(null_mut(), 0, false);
                CGEventKeyboardSetUnicodeString(up, chunk.len(), chunk.as_ptr());
                Mac::post(up);
            }
        }
    });
}

/// Thème sombre du Mac.
pub fn is_dark() -> Option<bool> {
    let out = std::process::Command::new("defaults").args(["read", "-g", "AppleInterfaceStyle"]).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().eq_ignore_ascii_case("dark"))
}

/// Passe le Mac en apparence claire ou sombre (macOS demande une fois l'autorisation).
pub fn set_dark(dark: bool) {
    std::thread::spawn(move || {
        osa(&format!("tell application \"System Events\" to tell appearance preferences to set dark mode to {dark}"));
    });
}

/// Batterie : (pourcentage, en charge, minutes restantes). None sans batterie.
pub fn battery() -> Option<(u8, bool, Option<u16>)> {
    let out = std::process::Command::new("pmset").args(["-g", "batt"]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let line = text.lines().find(|l| l.contains("InternalBattery"))?;
    let pct: u8 = line.split('%').next()?.rsplit(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
    let charging = line.contains("; charging") || line.contains("; charged") || line.contains("AC attached") || line.contains("finishing charge");
    let mins = line.split(';').nth(2).and_then(|t| {
        let t = t.trim().split(' ').next()?;
        let (h, m) = t.split_once(':')?;
        Some(h.parse::<u16>().ok()? * 60 + m.parse::<u16>().ok()?)
    });
    Some((pct.min(100), charging, mins.filter(|m| *m > 0)))
}

/// Adresse matérielle de l'interface réseau par défaut (en0 en général).
pub fn mac_address() -> Option<[u8; 6]> {
    let route = std::process::Command::new("route").args(["-n", "get", "default"]).output().ok()?;
    let route = String::from_utf8_lossy(&route.stdout).into_owned();
    let iface = route.lines().find_map(|l| l.trim().strip_prefix("interface:")).map(|s| s.trim().to_string())?;
    let cfg = std::process::Command::new("ifconfig").arg(&iface).output().ok()?;
    let cfg = String::from_utf8_lossy(&cfg.stdout).into_owned();
    cfg.lines().find_map(|l| l.trim().strip_prefix("ether ")).and_then(|m| crate::extras::parse_mac(m.trim()))
}

/// Sur Mac, la coupure des autres applis se fait par une capture qui coupe le son (audio.rs).
pub fn silence_others(_on: bool) {}

/// Sur Mac, la coupure se fait à la capture (le son capturé n'est plus joué ici).
pub fn set_output_muted(_mute: bool) -> Option<bool> {
    None
}

const MIC_DRIVER: &str = "/Library/Audio/Plug-Ins/HAL/TraverseMicro.driver";

/// Micro virtuel « Traverse Micro » installé.
pub fn mic_driver_installed() -> bool {
    Path::new(MIC_DRIVER).exists()
}

/// Installe le micro virtuel (mot de passe administrateur demandé par macOS), puis relance
/// le service audio pour qu'il apparaisse tout de suite.
pub fn install_mic_driver() {
    let Some(app) = app_bundle() else { return };
    let src = app.join("Contents/Resources/TraverseMicro.driver");
    if !src.exists() {
        config::log("micro virtuel absent de l'appli");
        return;
    }
    std::thread::spawn(move || {
        let sh = format!(
            "rm -rf '{MIC_DRIVER}' && mkdir -p /Library/Audio/Plug-Ins/HAL && cp -R '{}' '{MIC_DRIVER}' && xattr -dr com.apple.quarantine '{MIC_DRIVER}'; killall coreaudiod; true",
            src.display().to_string().replace('\'', "")
        );
        let script = format!("do shell script \"{}\" with administrator privileges", sh.replace('\\', "\\\\").replace('"', "\\\""));
        let ok = std::process::Command::new("osascript").args(["-e", &script]).status().is_ok_and(|s| s.success());
        config::log(if ok { "micro virtuel installé" } else { "micro virtuel : installation annulée" });
        if ok {
            notify(crate::i18n::tr("\"Traverse Micro\" is installed: pick it as the microphone in your apps."));
        }
    });
}

/// Capture du son de l'ordinateur possible (macOS 14.6 ou plus récent).
pub fn loopback_supported() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| {
        let v = std::process::Command::new("sw_vers").arg("-productVersion").output().ok();
        let v = v.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        let mut it = v.split('.').map(|x| x.parse::<u32>().unwrap_or(0));
        let (a, b) = (it.next().unwrap_or(0), it.next().unwrap_or(0));
        (a, b) >= (14, 6)
    })
}

/// Ouvre un fichier texte dans TextEdit.
pub fn open_text(path: &Path) {
    let _ = std::process::Command::new("open").arg("-e").arg(path).spawn();
}

/// Met un fichier à la corbeille.
pub fn trash(path: &Path) {
    objc2::rc::autoreleasepool(|_| unsafe {
        let fm: *mut AnyObject = msg_send![class!(NSFileManager), defaultManager];
        let url: *mut AnyObject = msg_send![class!(NSURL), fileURLWithPath: nsstring(&path.display().to_string())];
        let ok: bool = msg_send![fm, trashItemAtURL: url, resultingItemURL: null_mut::<*mut AnyObject>(), error: null_mut::<*mut AnyObject>()];
        if !ok {
            let _ = std::fs::remove_file(path);
        }
    });
}

/// Sons du système (le premier sert par défaut).
pub fn sound_list() -> Vec<(String, PathBuf)> {
    let mut v: Vec<(String, PathBuf)> = std::fs::read_dir("/System/Library/Sounds")
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "aiff")).map(|p| (p.file_stem().unwrap_or_default().to_string_lossy().into_owned(), p)).collect())
        .unwrap_or_default();
    v.sort_by_key(|(n, _)| (n != "Glass", n.clone()));
    v
}

pub fn play_sound(path: &Path) {
    let _ = std::process::Command::new("afplay").arg(path).spawn();
}

/// Mac : le temps restant est dans la barre des menus, pas besoin de pastille.
pub fn show_clock() {}

/// Ouvre un fichier avec l'appli par défaut.
/// Dossier où se trouve ce point de l'écran : fenêtre du Finder, ou bureau. None au-dessus
/// d'une autre appli (le fichier reste alors dans le dossier des fichiers reçus).
/// À appeler hors du fil principal (demande au Finder).
pub fn folder_at(at: (i32, i32)) -> Option<PathBuf> {
    let owner = objc2::rc::autoreleasepool(|_| unsafe {
        // Fenêtres visibles de devant vers derrière (1 = à l'écran, 16 = sans le bureau).
        let list = CGWindowListCopyWindowInfo(1 | 16, 0) as *mut AnyObject;
        if list.is_null() {
            return None;
        }
        let num = |d: *mut AnyObject, k: &str| -> f64 {
            let v: *mut AnyObject = msg_send![d, objectForKey: nsstring(k)];
            if v.is_null() { f64::NAN } else { msg_send![v, doubleValue] }
        };
        let count: usize = msg_send![list, count];
        let mut found = Some(String::new());
        for i in 0..count {
            let w: *mut AnyObject = msg_send![list, objectAtIndex: i];
            if num(w, "kCGWindowLayer") != 0.0 {
                continue;
            }
            let b: *mut AnyObject = msg_send![w, objectForKey: nsstring("kCGWindowBounds")];
            if b.is_null() {
                continue;
            }
            let (x, y, wd, ht) = (num(b, "X"), num(b, "Y"), num(b, "Width"), num(b, "Height"));
            let (px, py) = (at.0 as f64, at.1 as f64);
            if px >= x && px < x + wd && py >= y && py < y + ht {
                let o: *mut AnyObject = msg_send![w, objectForKey: nsstring("kCGWindowOwnerName")];
                found = nsstring_to(o);
                break;
            }
        }
        CFRelease(list as CFTypeRef);
        found
    })?;
    let desktop = crate::config::home().join("Desktop");
    match owner.as_str() {
        // Rien sous le point : c'est le bureau.
        "" => Some(desktop),
        "Finder" => {
            let script = format!(
                "tell application \"Finder\"\nrepeat with w in Finder windows\nset b to bounds of w\nif {x} ≥ item 1 of b and {x} ≤ item 3 of b and {y} ≥ item 2 of b and {y} ≤ item 4 of b then return POSIX path of (target of w as alias)\nend repeat\nend tell",
                x = at.0,
                y = at.1
            );
            let p = osa(&script);
            Some(if p.is_empty() { desktop } else { PathBuf::from(p) }).filter(|d| d.is_dir())
        }
        _ => None,
    }
}

/// Imprime sur l'imprimante par défaut (CUPS : PDF, images, texte).
pub fn print_file(path: &Path) {
    let _ = std::process::Command::new("lp").arg(path).spawn();
}

pub fn open_path(path: &Path) {
    let _ = std::process::Command::new("open").arg(path).spawn();
}

/// AppleScript, texte en sortie (vide si erreur).
fn osa(script: &str) -> String {
    std::process::Command::new("osascript")
        .args(["-e", script])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// file:///chemin%20encodé → chemin.
fn file_url_to_path(u: &str) -> Option<PathBuf> {
    let rest = u.trim().strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    Some(PathBuf::from(String::from_utf8(out).ok()?))
}

/// Fenêtre tirée jusqu'au bord : on lit ses onglets (navigateur) ou son document,
/// on la ferme, et `done` reçoit ce qu'il faut rouvrir de l'autre côté.
pub fn handoff_window(w: crate::engine::WindowGrab, done: impl FnOnce(crate::engine::Handoff) + Send + 'static) {
    std::thread::spawn(move || {
        let pid = w.token;
        // Le curseur tenait bien la barre de titre de la fenêtre de devant ?
        let geo = osa(&format!(
            "tell application \"System Events\" to tell (first process whose unix id is {pid}) to get {{position, size}} of front window"
        ));
        let n: Vec<f64> = geo.split(',').filter_map(|s| s.trim().parse().ok()).collect();
        if n.len() != 4 || w.x < n[0] - 4.0 || w.x > n[0] + n[2] + 4.0 || w.y < n[1] - 4.0 || w.y > n[1] + 90.0 {
            config::log("fenêtre : le curseur ne tenait pas sa barre de titre, rien à faire");
            return;
        }
        let mut h = crate::engine::Handoff::default();
        let bid = w.app.as_str();
        let chromium = [
            "com.google.Chrome",
            "com.google.Chrome.beta",
            "com.microsoft.edgemac",
            "com.brave.Browser",
            "company.thebrowser.Browser",
            "com.vivaldi.Vivaldi",
            "com.operasoftware.Opera",
            "org.chromium.Chromium",
        ];
        if chromium.contains(&bid) || bid == "com.apple.Safari" {
            let urls = osa(&format!(
                "tell application id \"{bid}\"\nset AppleScript's text item delimiters to linefeed\nset u to (URL of every tab of front window) as text\nclose front window\nreturn u\nend tell"
            ));
            h.urls = urls.lines().map(|l| l.trim().to_string()).filter(|l| crate::proto::safe_url(l).is_some()).collect();
        } else if bid == "org.mozilla.firefox" {
            // Firefox n'expose pas ses onglets : on copie l'adresse de l'onglet affiché.
            let url = osa(
                "set old to \"\"\ntry\nset old to the clipboard as text\nend try\ntell application id \"org.mozilla.firefox\" to activate\ntell application \"System Events\"\nkeystroke \"l\" using command down\ndelay 0.1\nkeystroke \"c\" using command down\nend tell\ndelay 0.25\nset u to the clipboard as text\nset the clipboard to old\ntell application \"System Events\" to keystroke \"w\" using {command down, shift down}\nreturn u",
            );
            if crate::proto::safe_url(&url).is_some() {
                h.urls.push(url);
            }
        } else {
            // Appli à documents : le fichier de la fenêtre part, et s'ouvre de l'autre côté.
            let doc = osa(&format!(
                "tell application \"System Events\" to tell (first process whose unix id is {pid}) to get value of attribute \"AXDocument\" of front window"
            ));
            if let Some(p) = file_url_to_path(&doc).filter(|p| p.is_file()) {
                h.files.push(p);
                osa(&format!(
                    "tell application \"System Events\" to tell (first process whose unix id is {pid}) to click (first button of front window whose subrole is \"AXCloseButton\")"
                ));
            }
        }
        if h.urls.is_empty() && h.files.is_empty() {
            config::log(&format!("fenêtre de {bid} : rien à transmettre"));
            return;
        }
        done(h);
    });
}

/// QR code à scanner avec le téléphone (fenêtre de l'aide SwiftUI).
/// Fenêtre « Chercher un fichier » sur un autre ordinateur (aide SwiftUI).
pub fn show_search(id: u64, name: &str) {
    let Some(app) = app_bundle() else { return };
    let helper = app.join("Contents/Helpers/TraverseSettings.app");
    let _ = std::process::Command::new("/usr/bin/open").arg("-n").arg(helper).args(["--args", "--search", &id.to_string(), name]).spawn();
}

/// Fichiers de l'utilisateur dont le nom contient `q` (Spotlight), 25 au plus.
pub fn search_files(q: &str) -> Vec<String> {
    let q = q.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let home = crate::config::home();
    let out = std::process::Command::new("mdfind").arg("-onlyin").arg(&home).arg("-name").arg(q).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let lib = home.join("Library").display().to_string();
    text.lines().filter(|l| !l.starts_with(&lib) && !l.contains("/.")).take(25).map(String::from).collect()
}

/// QR code de l'appli du téléphone (adresse permanente, à ajouter à l'écran d'accueil).
/// Étagère au bord de l'écran (aide SwiftUI).
pub fn show_shelf() {
    let Some(app) = app_bundle() else { return };
    let helper = app.join("Contents/Helpers/TraverseSettings.app");
    let _ = std::process::Command::new("/usr/bin/open").arg("-n").arg(helper).args(["--args", "--shelf"]).spawn();
}

pub fn show_qr_app(url: &str) {
    let Some(app) = app_bundle() else { return };
    let helper = app.join("Contents/Helpers/TraverseSettings.app");
    let _ = std::process::Command::new("/usr/bin/open").arg("-n").arg(helper).args(["--args", "--qr", url, "--app"]).spawn();
}

pub fn show_qr(url: &str) {
    let Some(app) = app_bundle() else { return };
    let helper = app.join("Contents/Helpers/TraverseSettings.app");
    let _ = std::process::Command::new("/usr/bin/open").arg("-n").arg(helper).args(["--args", "--qr", url]).spawn();
}

/// Montre un fichier dans le Finder.
/// Ouvre la petite fenêtre de progression des transferts (aide SwiftUI, instance à part).
pub fn show_transfers() {
    let Some(app) = app_bundle() else { return };
    let helper = app.join("Contents/Helpers/TraverseSettings.app");
    let _ = std::process::Command::new("/usr/bin/open").arg("-n").arg(helper).args(["--args", "--transfers"]).spawn();
}

pub fn reveal(path: &Path) {
    let _ = std::process::Command::new("open").arg("-R").arg(path).spawn();
}

pub fn set_clipboard_text(text: &str) {
    objc2::rc::autoreleasepool(|_| unsafe {
        let pb = pasteboard();
        let _: isize = msg_send![pb, clearContents];
        let _: bool = msg_send![pb, setString: nsstring(text), forType: nsstring("public.utf8-plain-text")];
    });
}

impl Mac {
    /// Copie l'écran sous l'overlay (sans l'overlay) dans `cap`. Faux si impossible.
    unsafe fn capture_below(&mut self, x: i32, y: i32, w: i32, h: i32, pw: i32, ph: i32) -> bool {
        static LOGGED: std::sync::Once = std::sync::Once::new();
        if !screen_capture_allowed() {
            LOGGED.call_once(|| config::log("déformation : pas d'autorisation Enregistrement de l'écran → simple lueur"));
            return false;
        }
        let Some(create) = window_capture_fn() else {
            LOGGED.call_once(|| config::log("déformation : CGWindowListCreateImage absent → simple lueur"));
            return false;
        };
        let rect = CGRect { origin: CGPoint { x: x as f64, y: y as f64 }, size: CGSize { width: w as f64, height: h as f64 } };
        let img = if self.visible {
            let wid: isize = msg_send![self.window, windowNumber];
            create(rect, 4, wid as u32, 0) // tout ce qui est sous notre fenêtre
        } else {
            create(rect, 1, 0, 0) // tout l'écran visible
        };
        if img.is_null() {
            LOGGED.call_once(|| config::log("déformation : capture d'écran vide → simple lueur"));
            return false;
        }
        LOGGED.call_once(|| config::log("déformation : capture d'écran OK"));
        let full = CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: pw as f64, height: ph as f64 } };
        CGContextDrawImage(self.cap_ctx, full, img);
        CFRelease(img as CFTypeRef);
        true
    }
}

impl Drop for Mac {
    fn drop(&mut self) {
        self.set_capture(false);
    }
}

impl Backend for Mac {
    fn cursor(&self) -> (i32, i32) {
        let p = self.at();
        (p.x as i32, p.y as i32)
    }

    fn warp(&mut self, p: (i32, i32)) {
        self.placed = None;
        invalidate_displays();
        unsafe {
            CGWarpMouseCursorPosition(CGPoint { x: p.0 as f64, y: p.1 as f64 });
            if !self.capturing {
                CGAssociateMouseAndMouseCursorPosition(1);
            }
        }
    }

    fn screen_at(&self, p: (i32, i32)) -> Rect {
        display_for(p)
    }

    fn desktop(&self) -> Rect {
        displays().into_iter().reduce(|a, b| Rect { l: a.l.min(b.l), t: a.t.min(b.t), r: a.r.max(b.r), b: a.b.max(b.b) }).unwrap_or(
            Rect { l: 0, t: 0, r: 1440, b: 900 },
        )
    }

    fn at_outer_edge(&self, edge: Edge, p: (i32, i32)) -> bool {
        let m = display_for(p);
        let (x, y) = p;
        match edge {
            Edge::Right => x >= m.r - 1 && !on_screen(m.r, y),
            Edge::Left => x <= m.l && !on_screen(m.l - 1, y),
            Edge::Bottom => y >= m.b - 1 && !on_screen(x, m.b),
            Edge::Top => y <= m.t && !on_screen(x, m.t - 1),
        }
    }

    fn input_free(&self) -> bool {
        // CGCursorIsVisible n'est pas fiable pour une appli en arrière-plan : pas de test sur Mac.
        true
    }

    fn foreground_app(&self) -> Vec<String> {
        objc2::rc::autoreleasepool(|_| unsafe {
            let ws: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
            let app: *mut AnyObject = msg_send![ws, frontmostApplication];
            if app.is_null() {
                return Vec::new();
            }
            let name: *mut AnyObject = msg_send![app, localizedName];
            let url: *mut AnyObject = msg_send![app, executableURL];
            let exe: *mut AnyObject = if url.is_null() { null_mut() } else { msg_send![url, lastPathComponent] };
            [name, exe].into_iter().filter_map(|s| nsstring_to(s)).map(|s| s.to_lowercase()).collect()
        })
    }

    fn foreground_fullscreen(&self) -> bool {
        let now = unsafe { CFAbsoluteTimeGetCurrent() };
        let (t, v) = self.fullscreen_cache.get();
        if now - t < 0.5 {
            return v;
        }
        let v = frontmost_fullscreen();
        self.fullscreen_cache.set((now, v));
        v
    }

    fn keep_awake(&mut self, on: bool) {
        unsafe {
            if on && self.awake == 0 {
                let mut id = 0u32;
                // Ordinateur piloté : ni veille, ni écran qui s'éteint.
                if IOPMAssertionCreateWithName(cfstr("PreventUserIdleDisplaySleep"), 255, cfstr("Traverse"), &mut id) == 0 {
                    self.awake = id;
                }
            } else if !on && self.awake != 0 {
                IOPMAssertionRelease(self.awake);
                self.awake = 0;
            }
        }
    }

    fn dragged_files(&mut self) -> Vec<PathBuf> {
        // Bouton gauche enfoncé et un glisser a commencé depuis le clic.
        let left_down = unsafe { CGEventSourceButtonState(0, 0) };
        if !left_down || drag_change_count() == self.drag_mark {
            return Vec::new();
        }
        objc2::rc::autoreleasepool(|_| unsafe {
            let pb = drag_pasteboard();
            let mut files = pasteboard_files(pb);
            if files.is_empty() {
                // Certaines applis ne donnent que l'ancienne liste de chemins.
                let list: *mut AnyObject = msg_send![pb, propertyListForType: nsstring("NSFilenamesPboardType")];
                if !list.is_null() {
                    let is_array: bool = msg_send![list, isKindOfClass: class!(NSArray)];
                    if is_array {
                        let n: usize = msg_send![list, count];
                        for i in 0..n {
                            let s: *mut AnyObject = msg_send![list, objectAtIndex: i];
                            if let Some(p) = nsstring_to(s) {
                                files.push(PathBuf::from(p));
                            }
                        }
                    }
                }
            }
            files.retain(|p| p.exists());
            if files.is_empty() {
                // Pour comprendre un glisser non reconnu : ce que l'appli a mis dedans.
                let types: *mut AnyObject = msg_send![pb, types];
                let mut names = Vec::new();
                if !types.is_null() {
                    let n: usize = msg_send![types, count];
                    for i in 0..n.min(12) {
                        let t: *mut AnyObject = msg_send![types, objectAtIndex: i];
                        names.extend(nsstring_to(t));
                    }
                }
                config::log(&format!("glisser sans fichier reconnu (types : {})", names.join(", ")));
            }
            files
        })
    }

    fn char_of(&self, hid: u16) -> Option<char> {
        keymap::mac_from_hid(hid).and_then(layout_char).filter(|c| c.is_alphanumeric()).or_else(|| keymap::us_char(hid))
    }

    fn hid_for_char(&self, c: char) -> Option<u16> {
        // Toutes les touches à caractère (lettres, chiffres, signes), sans modificateur.
        (0x04..=0x38u16)
            .chain([0x64])
            .find(|h| keymap::mac_from_hid(*h).and_then(layout_char) == Some(c))
            .or_else(|| keymap::us_hid(c))
    }

    fn typed_char(&self, hid: u16, shift: bool, alt: bool) -> Option<char> {
        layout_typed(keymap::mac_from_hid(hid)?, shift, alt)
    }

    fn inject_text(&mut self, text: &str) {
        let u: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            for down in [true, false] {
                let ev = CGEventCreateKeyboardEvent(null_mut(), 0, down);
                CGEventKeyboardSetUnicodeString(ev, u.len(), u.as_ptr());
                CGEventSetFlags(ev, self.generic_flags());
                Self::post(ev);
            }
        }
    }

    fn dragged_url(&mut self) -> Option<String> {
        let left_down = unsafe { CGEventSourceButtonState(0, 0) };
        if !left_down || drag_change_count() == self.drag_mark {
            return None;
        }
        objc2::rc::autoreleasepool(|_| unsafe {
            let pb = drag_pasteboard();
            for ty in ["public.url", "public.utf8-plain-text"] {
                let s: *mut AnyObject = msg_send![pb, stringForType: nsstring(ty)];
                if let Some(u) = nsstring_to(s).filter(|u| crate::proto::safe_url(u).is_some()) {
                    return Some(u.trim().to_string());
                }
            }
            None
        })
    }

    fn window_drag(&mut self) -> Option<crate::engine::WindowGrab> {
        let left_down = unsafe { CGEventSourceButtonState(0, 0) };
        if !left_down || drag_change_count() != self.drag_mark {
            return None;
        }
        let (bid, pid) = objc2::rc::autoreleasepool(|_| unsafe {
            let ws: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
            let app: *mut AnyObject = msg_send![ws, frontmostApplication];
            if app.is_null() {
                return (None, 0);
            }
            let bid: *mut AnyObject = msg_send![app, bundleIdentifier];
            let pid: i32 = msg_send![app, processIdentifier];
            (nsstring_to(bid), pid)
        });
        let bid = bid?;
        // Finder et Traverse : on ne ferme rien.
        if pid <= 0 || bid == "com.apple.finder" || bid.starts_with("app.traverse") {
            return None;
        }
        let (x, y) = self.cursor();
        Some(crate::engine::WindowGrab { token: pid as u64, app: bid, x: x as f64, y: y as f64 })
    }

    fn end_window_drag(&mut self) {
        // Lâche la fenêtre là où elle est (le bouton physique reste enfoncé chez l'autre).
        let (x, y) = self.cursor();
        unsafe {
            let ev = CGEventCreateMouseEvent(null_mut(), 2, CGPoint { x: x as f64, y: y as f64 }, 0);
            Self::post(ev);
        }
    }

    fn cancel_drag(&mut self) {
        // Échap annule le glisser du Finder.
        unsafe {
            Self::post(CGEventCreateKeyboardEvent(null_mut(), 53, true));
            Self::post(CGEventCreateKeyboardEvent(null_mut(), 53, false));
        }
    }

    fn set_capture(&mut self, on: bool) {
        if on == self.capturing {
            return;
        }
        self.capturing = on;
        unsafe {
            if on {
                // Permet de cacher le curseur alors que Traverse n'est pas l'appli active.
                let cid = _CGSDefaultConnection();
                CGSSetConnectionProperty(cid, cid, cfstr("SetsCursorInBackground"), kCFBooleanTrue);
                CGDisplayHideCursor(CGMainDisplayID());
                CGAssociateMouseAndMouseCursorPosition(0); // curseur figé, les deltas arrivent quand même
            } else {
                CGAssociateMouseAndMouseCursorPosition(1);
                CGDisplayShowCursor(CGMainDisplayID());
            }
        }
    }

    fn inject_motion(&mut self, dx: i32, dy: i32) {
        static FIRST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
        if FIRST.swap(false, std::sync::atomic::Ordering::Relaxed) {
            config::log(&format!("premier mouvement injecté (accessibilité : {})", input_allowed()));
        }
        let c = self.at();
        let (mut x, mut y) = (c.x + dx as f64, c.y + dy as f64);
        if !on_screen(x as i32, y as i32) {
            let m = display_for((c.x as i32, c.y as i32));
            x = x.clamp(m.l as f64, (m.r - 1) as f64);
            y = y.clamp(m.t as f64, (m.b - 1) as f64);
        }
        self.placed = Some((CGPoint { x, y }, unsafe { CFAbsoluteTimeGetCurrent() }));
        let (ty, btn) = if self.held[0] {
            (LDRAG, 0)
        } else if self.held[1] {
            (RDRAG, 1)
        } else if self.held[2..].iter().any(|h| *h) {
            (ODRAG, 2)
        } else {
            (MOVED, 0)
        };
        unsafe {
            let ev = CGEventCreateMouseEvent(null_mut(), ty, CGPoint { x, y }, btn);
            CGEventSetIntegerValueField(ev, F_DELTA_X, dx as i64);
            CGEventSetIntegerValueField(ev, F_DELTA_Y, dy as i64);
            CGEventSetFlags(ev, self.generic_flags());
            Self::post(ev);
        }
    }

    fn inject_button(&mut self, button: u8, down: bool) {
        if button as usize >= 5 {
            return;
        }
        self.held[button as usize] = down;
        let ty = match (button, down) {
            (0, true) => LDOWN,
            (0, false) => LUP,
            (1, true) => RDOWN,
            (1, false) => RUP,
            (_, true) => ODOWN,
            (_, false) => OUP,
        };
        let now = unsafe { CFAbsoluteTimeGetCurrent() };
        if down {
            let (b, t, n) = self.last_click;
            let count = if b == button && now - t < 0.4 && n < 3 { n + 1 } else { 1 };
            self.last_click = (button, now, count);
        }
        let c = self.at();
        unsafe {
            let ev = CGEventCreateMouseEvent(null_mut(), ty, c, button.min(2) as u32);
            CGEventSetIntegerValueField(ev, F_CLICK_STATE, self.last_click.2);
            if button >= 2 {
                CGEventSetIntegerValueField(ev, F_BUTTON_NUMBER, button as i64);
            }
            CGEventSetFlags(ev, self.generic_flags());
            Self::post(ev);
        }
    }

    fn inject_wheel(&mut self, dx: i32, dy: i32) {
        // Réseau : 120 = un cran ≈ 40 px. Les restes de la division sont gardés pour la suite
        // (sinon les petits défilements du pavé tactile sont perdus).
        self.wheel.0 += dx;
        self.wheel.1 += dy;
        let (px, py) = (self.wheel.0 / 3, self.wheel.1 / 3);
        self.wheel = (self.wheel.0 % 3, self.wheel.1 % 3);
        if px != 0 || py != 0 {
            unsafe { Self::post(CGEventCreateScrollWheelEvent2(null_mut(), 0, 2, py, px, 0)) };
        }
    }

    fn inject_key(&mut self, hid: u16, down: bool) {
        let Some(vk) = keymap::mac_from_hid(hid) else { return };
        if vk == 0x39 {
            // Verr. Maj : un évènement clavier simulé ne l'active pas ; on bascule le verrou.
            if down {
                toggle_caps_lock();
            }
            return;
        }
        let modifier = modifier_bits(vk);
        if let Some((bit, _)) = modifier {
            if down {
                self.flags |= bit;
            } else {
                self.flags &= !bit;
            }
        }
        unsafe {
            let ev = CGEventCreateKeyboardEvent(null_mut(), vk, down);
            if modifier.is_some() {
                CGEventSetType(ev, FLAGS_CHANGED);
            }
            CGEventSetFlags(ev, self.generic_flags());
            Self::post(ev);
        }
    }

    fn show_fx(&mut self, fx: Option<(Fx, Edge, (i32, i32))>) {
        let Some((fx, edge, at)) = fx else {
            if self.visible {
                unsafe {
                    let _: () = msg_send![self.window, orderOut: null::<AnyObject>()];
                }
                self.visible = false;
            }
            return;
        };
        let (w, h) = overlay::size_for(fx, edge);
        let locate = matches!(fx, Fx::Locate(_));
        // Rendu en pixels réels (×2 sur Retina) pour une image nette.
        let sc: f64 = unsafe {
            let screen: *mut AnyObject = msg_send![class!(NSScreen), mainScreen];
            if screen.is_null() { 1.0 } else { msg_send![screen, backingScaleFactor] }
        };
        let (pw, ph) = ((w as f64 * sc) as i32, (h as f64 * sc) as i32);
        if self.ov != (pw, ph) || self.ctx.is_null() {
            self.buf = vec![0u32; (pw * ph) as usize];
            self.cap = vec![0u32; (pw * ph) as usize];
            unsafe {
                for c in [self.ctx, self.cap_ctx] {
                    if !c.is_null() {
                        CFRelease(c as CFTypeRef);
                    }
                }
                let cs = CGColorSpaceCreateDeviceRGB();
                // BGRA prémultiplié little-endian = notre format 0xAARRGGBB.
                let mk = |p: *mut u32| CGBitmapContextCreate(p as *mut c_void, pw as usize, ph as usize, 8, pw as usize * 4, cs, 0x2002);
                self.ctx = mk(self.buf.as_mut_ptr());
                self.cap_ctx = mk(self.cap.as_mut_ptr());
                CFRelease(cs as CFTypeRef);
            }
            self.ov = (pw, ph);
        }
        let m = display_for(at);
        let (x, y) = match edge {
            _ if locate => (at.0 - w / 2, at.1 - h / 2),
            Edge::Right => (m.r - w, (at.1 - h / 2).clamp(m.t, m.b - h)),
            Edge::Left => (m.l, (at.1 - h / 2).clamp(m.t, m.b - h)),
            Edge::Bottom => ((at.0 - w / 2).clamp(m.l, m.r - w), m.b - h),
            Edge::Top => ((at.0 - w / 2).clamp(m.l, m.r - w), m.t),
        };
        let captured = !locate && unsafe { self.capture_below(x, y, w, h, pw, ph) };
        let t = unsafe { CFAbsoluteTimeGetCurrent() } % 100_000.0;
        let s0 = if edge.is_vertical() { at.1 - (y + h / 2) } else { at.0 - (x + w / 2) };
        overlay::render(
            &mut self.buf,
            &overlay::Frame {
                w: pw,
                h: ph,
                edge,
                fx,
                t: t as f32,
                s0: s0 as f32 * sc as f32,
                scale: sc as f32,
                src: if captured { Some(&self.cap) } else { None },
            },
        );
        unsafe {
            let img = CGBitmapContextCreateImage(self.ctx);
            let _: () = msg_send![self.layer, setContents: img as *mut AnyObject];
            CFRelease(img as CFTypeRef);
            // Cocoa : origine en bas à gauche de l'écran principal.
            let frame = CGRect {
                origin: CGPoint { x: x as f64, y: primary_height() - (y + h) as f64 },
                size: CGSize { width: w as f64, height: h as f64 },
            };
            let _: () = msg_send![self.window, setFrame: frame, display: true];
            if !self.visible {
                let _: () = msg_send![self.window, orderFrontRegardless];
                self.visible = true;
            }
        }
    }

    fn set_switch_hotkey(&mut self, on: bool, mods: u8, hid: u16) {
        self.watch_switch = on.then_some((mods, hid));
    }

    fn set_panic_hotkey(&mut self, on: bool, mods: u8, hid: u16) {
        self.watch_panic = on.then_some((mods, hid));
    }

    fn set_ticking(&mut self, on: bool) {
        unsafe {
            if on && self.timer.is_null() {
                let now = CFAbsoluteTimeGetCurrent();
                self.timer = CFRunLoopTimerCreate(null(), now, 1.0 / 60.0, 0, 0, tick_cb, null_mut());
                CFRunLoopAddTimer(CFRunLoopGetMain(), self.timer, kCFRunLoopCommonModes);
            } else if !on && !self.timer.is_null() {
                CFRunLoopTimerInvalidate(self.timer);
                CFRelease(self.timer as CFTypeRef);
                self.timer = null_mut();
            }
        }
    }
}

extern "C" fn tick_cb(_t: CFRunLoopTimerRef, _ctx: *mut c_void) {
    with_rt(|rt| rt.on_tick());
}

// ---------------------------------------------------------------- capture des évènements

extern "C" fn tap_cb(_proxy: *mut c_void, ty: u32, ev: CGEventRef, _user: *mut c_void) -> CGEventRef {
    if ty == TAP_DISABLED_TIMEOUT || ty == TAP_DISABLED_USER {
        TAP.with(|t| unsafe { CGEventTapEnable(t.get(), true) });
        // Des relâchements ont pu être perdus pendant la coupure : on relâche tout chez l'autre.
        with_rt(|rt| {
            config::log("capture macOS réactivée après une coupure");
            rt.engine.release_remote();
        });
        return ev;
    }
    unsafe {
        if CGEventGetIntegerValueField(ev, F_USER_DATA) == MAGIC {
            return ev;
        }
    }
    let swallow = with_rt(|rt| unsafe { handle_event(rt, ty, ev) }).unwrap_or(false);
    if swallow {
        null_mut()
    } else {
        ev
    }
}

unsafe fn handle_event(rt: &mut Rt, ty: u32, ev: CGEventRef) -> bool {
    let capturing = rt.backend.capturing;
    let field = |f| CGEventGetIntegerValueField(ev, f);
    static FIRST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
    if FIRST.swap(false, std::sync::atomic::Ordering::Relaxed) {
        config::log(&format!("premier évènement capté (type {ty})"));
    }
    let r = match ty {
        MOVED | LDRAG | RDRAG | ODRAG => {
            let (dx, dy) = (field(F_DELTA_X) as i32, field(F_DELTA_Y) as i32);
            if capturing {
                if rt.engine.on_captured_motion(dx, dy) {
                    schedule_motion_flush();
                }
                return true;
            } else {
                rt.on_local_motion(dx, dy);
                false
            }
        }
        KEYDOWN if !capturing => {
            let f = CGEventGetFlags(ev);
            let pressed = (f & M_CTRL != 0) as u8
                | ((f & M_ALT != 0) as u8) << 1
                | ((f & M_SHIFT != 0) as u8) << 2
                | ((f & M_CMD != 0) as u8) << 3;
            let hid = keymap::hid_from_mac(field(F_KEYCODE) as u16);
            if let Some((mods, key)) = rt.backend.watch_panic {
                if hid == Some(key) && pressed == mods {
                    rt.engine.local_panic(&mut rt.backend);
                    return true;
                }
            }
            if let Some((mods, key)) = rt.backend.watch_switch {
                if hid == Some(key) && pressed == mods {
                    rt.engine.hotkey_switch(&mut rt.backend);
                    rt.after();
                    return true;
                }
            }
            // Raccourcis texte : on suit ce qui est tapé (rien n'est gardé au-delà du mot en cours).
            let c = match field(F_KEYCODE) {
                51 => '\u{8}',
                36 | 76 => '\n',
                48 => '\t',
                _ if f & (M_CMD | M_CTRL) != 0 => '\0',
                _ => {
                    let mut buf = [0u16; 4];
                    let mut n = 0usize;
                    CGEventKeyboardGetUnicodeString(ev, 4, &mut n, buf.as_mut_ptr());
                    String::from_utf16_lossy(&buf[..n.min(4)]).chars().next().filter(|c| !c.is_control()).unwrap_or('\0')
                }
            };
            rt.on_typed(c);
            false
        }
        LDOWN if !capturing => {
            rt.backend.drag_mark = drag_change_count();
            rt.on_typed('\0');
            false
        }
        _ if !capturing => false,
        LDOWN | LUP | RDOWN | RUP | ODOWN | OUP => {
            let button = match ty {
                LDOWN | LUP => 0,
                RDOWN | RUP => 1,
                _ => field(F_BUTTON_NUMBER).clamp(2, 4) as u8,
            };
            // Faux = relâchement d'un bouton appuyé avant le passage : il doit arriver ici.
            rt.engine.on_captured_button(button, matches!(ty, LDOWN | RDOWN | ODOWN))
        }
        GESTURE | DOCK => {
            on_gesture(rt, ev);
            true
        }
        SCROLL => {
            let dy = field(F_POINT_DELTA_1) as i32 * 3;
            let dx = field(F_POINT_DELTA_2) as i32 * 3;
            rt.engine.on_captured_wheel(dx, dy);
            true
        }
        KEYDOWN | KEYUP => match keymap::hid_from_mac(field(F_KEYCODE) as u16) {
            // Faux = relâchement d'une touche appuyée avant le passage : elle reste ici.
            Some(hid) => rt.on_captured_key(hid, ty == KEYDOWN),
            None => true,
        },
        FLAGS_CHANGED => {
            let vk = field(F_KEYCODE) as u16;
            if let Some(hid) = keymap::hid_from_mac(vk) {
                if vk == 0x39 {
                    // Verr. Maj : un évènement par bascule → appui + relâchement.
                    rt.on_captured_key(hid, true);
                    rt.on_captured_key(hid, false);
                } else if let Some((bit, _)) = modifier_bits(vk) {
                    let swallow = rt.on_captured_key(hid, CGEventGetFlags(ev) & bit != 0);
                    rt.after();
                    return swallow;
                }
            }
            true
        }
        _ => true,
    };
    rt.after();
    r
}

/// Geste du trackpad pendant le pilotage : rejoué en équivalent chez l'autre (pincement →
/// zoom, glisser de côté → bureau suivant/précédent, vers le haut → toutes les fenêtres).
unsafe fn on_gesture(rt: &mut Rt, ev: CGEventRef) {
    use crate::engine::Gesture;
    static SWIPE: std::sync::Mutex<(i64, f64)> = std::sync::Mutex::new((0, 0.0));
    let kind = CGEventGetIntegerValueField(ev, F_GESTURE_TYPE);
    let phase = CGEventGetIntegerValueField(ev, F_GESTURE_PHASE);
    match kind {
        // Pincement (zoom).
        8 => {
            let z = CGEventGetDoubleValueField(ev, F_GESTURE_ZOOM);
            if z != 0.0 {
                rt.engine.on_captured_gesture(Gesture::Zoom(z));
            }
        }
        // Glisser du Dock (bureaux, Mission Control) : décidé quand les doigts se lèvent.
        23 => {
            let mut s = SWIPE.lock().unwrap();
            let motion = CGEventGetIntegerValueField(ev, F_SWIPE_MOTION);
            let progress = CGEventGetDoubleValueField(ev, F_SWIPE_PROGRESS);
            if motion != 0 {
                *s = (motion, progress);
            }
            if phase == 4 {
                let (motion, progress) = std::mem::take(&mut *s);
                config::log(&format!("geste : sens {motion}, avancement {progress:.2}"));
                let g = match motion {
                    1 if progress.abs() > 0.05 => Some(Gesture::Spaces(progress < 0.0)),
                    2 if progress < -0.05 => Some(Gesture::Overview),
                    _ => None,
                };
                if let Some(g) = g {
                    rt.engine.on_captured_gesture(g);
                }
            }
        }
        _ => {
            static SEEN: std::sync::Mutex<Vec<i64>> = std::sync::Mutex::new(Vec::new());
            let mut seen = SEEN.lock().unwrap();
            if !seen.contains(&kind) {
                seen.push(kind);
                config::log(&format!("geste non traduit (type {kind}, phase {phase})"));
            }
        }
    }
}

fn install_tap() -> bool {
    let mask: u64 = [LDOWN, LUP, RDOWN, RUP, MOVED, LDRAG, RDRAG, KEYDOWN, KEYUP, FLAGS_CHANGED, SCROLL, ODOWN, OUP, ODRAG, GESTURE, DOCK]
        .iter()
        .fold(0, |m, t| m | (1u64 << t));
    unsafe {
        let tap = CGEventTapCreate(SESSION_TAP, 0, 0, mask, tap_cb, null_mut());
        if tap.is_null() {
            return false;
        }
        let src = CFMachPortCreateRunLoopSource(null(), tap, 0);
        CFRunLoopAddSource(CFRunLoopGetMain(), src, kCFRunLoopCommonModes);
        CGEventTapEnable(tap, true);
        TAP.with(|t| t.set(tap));
    }
    true
}

extern "C" fn retry_tap(timer: CFRunLoopTimerRef, _ctx: *mut c_void) {
    if install_tap() {
        config::log("accessibilité accordée");
        unsafe {
            CFRunLoopTimerInvalidate(timer);
        }
        with_rt(|rt| {
            rt.engine.mark_status_dirty();
            rt.after();
        });
    }
}

// ---------------------------------------------------------------- démarrage

unsafe fn make_overlay_window() -> (*mut AnyObject, *mut AnyObject) {
    let frame = CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: 1.0, height: 1.0 } };
    let alloc: Allocated<AnyObject> = msg_send![class!(NSWindow), alloc];
    // styleMask 0 = sans bordure, backing 2 = buffered.
    let w: Retained<AnyObject> = msg_send![alloc, initWithContentRect: frame, styleMask: 0usize, backing: 2usize, defer: false];
    let w = Retained::into_raw(w);
    let clear: *mut AnyObject = msg_send![class!(NSColor), clearColor];
    let _: () = msg_send![w, setOpaque: false];
    let _: () = msg_send![w, setBackgroundColor: clear];
    let _: () = msg_send![w, setHasShadow: false];
    let _: () = msg_send![w, setIgnoresMouseEvents: true];
    let _: () = msg_send![w, setReleasedWhenClosed: false];
    let _: () = msg_send![w, setLevel: 1000isize]; // au-dessus de tout
    // Tous les bureaux + au-dessus des applis plein écran.
    let _: () = msg_send![w, setCollectionBehavior: (1usize << 0) | (1usize << 4) | (1usize << 8)];
    let view: *mut AnyObject = msg_send![w, contentView];
    let _: () = msg_send![view, setWantsLayer: true];
    let layer: *mut AnyObject = msg_send![view, layer];
    (w, layer)
}

/// Une seule instance : verrou sur un fichier, tenu jusqu'à la fin du processus.
/// On attend quelques secondes (après une mise à jour, l'ancienne version se ferme).
fn single_instance() -> bool {
    let _ = std::fs::create_dir_all(config::dir());
    let Ok(f) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(config::dir().join("traverse.lock")) else {
        return true;
    };
    for _ in 0..30 {
        if f.try_lock().is_ok() {
            Box::leak(Box::new(f));
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    false
}

/// Lancé depuis le .dmg ou un dossier temporaire : on se copie dans Applications et on
/// se relance de là (sinon démarrage auto et mises à jour cassent). Vrai si relancé.
fn move_to_applications() -> bool {
    let Some(app) = app_bundle() else { return false };
    let s = app.display().to_string();
    if s.starts_with("/Applications/") || !(s.starts_with("/Volumes/") || s.contains("/AppTranslocation/")) {
        return false;
    }
    let dest = PathBuf::from("/Applications/Traverse.app");
    let _ = std::fs::remove_dir_all(&dest);
    let ok = std::process::Command::new("ditto").arg(&app).arg(&dest).status().is_ok_and(|s| s.success());
    if !ok {
        config::log("copie dans Applications impossible");
        return false;
    }
    let _ = std::process::Command::new("xattr").args(["-dr", "com.apple.quarantine"]).arg(&dest).status();
    let _ = std::process::Command::new("open").arg("-n").arg(&dest).spawn();
    config::log("copié dans Applications, relancé de là");
    true
}

pub fn main() {
    if move_to_applications() {
        return;
    }
    let first_run = !config::dir().join("config.txt").exists();
    if !single_instance() {
        // Déjà lancé : au démarrage on ne fait rien, sinon on montre les réglages.
        if !std::env::args().any(|a| a == "--autostart") {
            crate::ctl::request("open-settings");
        }
        return;
    }
    // Une fenêtre de réglages d'une version précédente (mise à jour) : on la ferme.
    let _ = std::process::Command::new("pkill").args(["-x", "TraverseSettings"]).status();
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: bool = msg_send![app, setActivationPolicy: 1isize]; // pas d'icône dans le Dock

        let cfg = Config::load();
        crate::i18n::set_lang(&cfg.lang);
        config::log(&format!("démarrage v{} ({})", env!("CARGO_PKG_VERSION"), cfg.name));
        if first_run || autostart_enabled() {
            // (Re)écrit le lanceur : bon chemin, option --autostart.
            set_autostart(true);
        }

        let tray = match Tray::new() {
            Ok(t) => Some(t),
            Err(e) => {
                config::log(&format!("icône impossible : {e}"));
                None
            }
        };
        let mut engine = Engine::new(cfg);
        match Net::start(&engine.cfg, crate::app::enqueue_net) {
            Ok(n) => {
                crate::audio::restore_mute();
                crate::audio::start(n.sender());
                crate::extras::init();
                crate::shared::init();
                engine.net = Some(n)
            }
            Err(e) => {
                config::log(&format!("réseau impossible : {e}"));
                notify(&crate::i18n::trf("Network unavailable (port {} in use?): {}", &[&crate::proto::PORT.to_string(), &e.to_string()]));
            }
        }

        let (window, layer) = make_overlay_window();
        let backend = Mac {
            placed: None,
            window,
            layer,
            visible: false,
            ctx: null_mut(),
            buf: Vec::new(),
            ov: (0, 0),
            timer: null_mut(),
            capturing: false,
            held: [false; 5],
            flags: 0,
            last_click: (0, 0.0, 0),
            cap: Vec::new(),
            cap_ctx: null_mut(),
            watch_panic: None,
            watch_switch: None,
            drag_mark: 0,
            fullscreen_cache: Cell::new((0.0, false)),
            awake: 0,
            wheel: (0, 0),
        };
        RT.with(|r| *r.borrow_mut() = Some(Runtime { engine, backend, tray }));
        with_rt(|rt| rt.after());

        tray_icon::menu::MenuEvent::set_event_handler(Some(std::sync::Arc::new(|e: tray_icon::menu::MenuEvent| {
            run_on_main(move || {
                with_rt(|rt| rt.on_menu(e.id));
            });
        })));

        // Permission Accessibilité : la boîte de dialogue système s'ouvre si besoin.
        let keys = [kAXTrustedCheckOptionPrompt as CFTypeRef];
        let vals = [kCFBooleanTrue];
        let opts = CFDictionaryCreate(
            null(),
            keys.as_ptr(),
            vals.as_ptr(),
            1,
            &kCFTypeDictionaryKeyCallBacks as *const c_void,
            &kCFTypeDictionaryValueCallBacks as *const c_void,
        );
        AXIsProcessTrustedWithOptions(opts);
        config::log(&format!("accessibilité accordée : {}", AXIsProcessTrusted()));
        CFRelease(opts);
        // Enregistrement de l'écran : nécessaire pour l'effet de déformation (sinon simple lueur).
        // La demande ajoute Traverse à la liste des Réglages et ouvre la boîte système la 1re fois.
        let screen = screen_capture_allowed();
        config::log(&format!("enregistrement de l'écran accordé : {screen}"));
        if !screen {
            request_screen_capture();
        }
        watch_sleep();
        if !install_tap() {
            config::log("en attente de la permission Accessibilité");
            if let Some(Some(t)) = with_rt(|rt| rt.tray.as_mut().map(|t| t as *mut Tray)) {
                (*t).set_status(crate::i18n::tr("Allow Traverse: Settings › Privacy › Accessibility"), crate::ui::Light::Off);
            }
            let timer = CFRunLoopTimerCreate(null(), CFAbsoluteTimeGetCurrent() + 2.0, 2.0, 0, 0, retry_tap, null_mut());
            CFRunLoopAddTimer(CFRunLoopGetMain(), timer, kCFRunLoopCommonModes);
        }

        crate::app::start_control();
        update::spawn_auto();
        if first_run {
            open_settings();
        }
        let _: () = msg_send![app, run];
    }
}

#[cfg(test)]
mod tests {
    use core::ptr::null_mut;
    use crate::bulk::Clip;

    /// Touche au vrai presse-papier : `cargo test -- --ignored presse_papier`.
    /// Déplace vraiment le curseur, puis le remet en place : à lancer à la main.
    #[test]
    #[ignore]
    fn mouvements_groupes_tous_comptes() {
        use crate::engine::Backend;
        let mut m = super::Mac {
            window: null_mut(), layer: null_mut(), visible: false, ctx: null_mut(), buf: Vec::new(), ov: (0, 0), timer: null_mut(),
            capturing: false, held: [false; 5], flags: 0, last_click: (0, 0.0, 0), cap: Vec::new(), cap_ctx: null_mut(), watch_panic: None,
            watch_switch: None, drag_mark: 0, fullscreen_cache: std::cell::Cell::new((0.0, false)), awake: 0, wheel: (0, 0), placed: None,
        };
        let home = m.cursor();
        m.warp((600, 400));
        std::thread::sleep(std::time::Duration::from_millis(150));
        for _ in 0..60 {
            m.inject_motion(2, 0);
        }
        assert_eq!(m.cursor().0, 720);
        std::thread::sleep(std::time::Duration::from_millis(200));
        let real = super::cursor_f().x;
        m.warp(home);
        assert!((real - 720.0).abs() < 6.0, "curseur réel : {real}");
    }

    #[test]
    #[ignore]
    fn presse_papier_mac() {
        let saved = super::clipboard_read();
        let t = Clip::Text("Traverse ✓ test".into());
        super::clipboard_write(&t);
        assert_eq!(super::clipboard_read(), Some(t));

        let png = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/logo-color.png")).unwrap();
        super::clipboard_write(&Clip::Image(png));
        assert!(matches!(super::clipboard_read(), Some(Clip::Image(b)) if b.starts_with(b"\x89PNG")));

        let files = vec![
            std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md")),
            std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/assets")),
        ];
        let before = super::clipboard_change_count();
        super::clipboard_write(&Clip::Files(files.clone()));
        assert_ne!(before, super::clipboard_change_count());
        assert_eq!(super::clipboard_read(), Some(Clip::Files(files)));

        if let Some(c) = saved {
            super::clipboard_write(&c);
        }
    }

    #[test]
    #[ignore]
    fn verr_maj_bascule_et_revient() {
        // Deux bascules : on revient à l'état de départ.
        super::toggle_caps_lock();
        std::thread::sleep(std::time::Duration::from_millis(300));
        super::toggle_caps_lock();
    }

    #[test]
    #[ignore]
    fn etat_session_mac() {
        let idle = super::idle_secs();
        let locked = super::screen_locked();
        println!("inactif {idle:.1} s, verrouillé {locked:?}, plein écran {}", super::frontmost_fullscreen());
        let q = crate::keymap::mac_from_hid(0x14).and_then(super::layout_char);
        let a = crate::keymap::mac_from_hid(0x04).and_then(super::layout_char);
        println!("touche US Q → {q:?}, touche US A → {a:?}");
        assert!(idle >= 0.0 && locked.is_some());
    }
}
