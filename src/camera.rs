//! Caméra du Mac utilisée sur le PC. Le Mac la filme (assistant Swift `--camera`) et envoie des
//! images JPEG ; le PC les donne à la caméra virtuelle d'OBS (« OBS Virtual Camera »), que Discord
//! et les autres applis voient comme une vraie caméra. OBS doit être installé, pas ouvert.

#[cfg(any(windows, test))]
mod queue {
    //! Mémoire partagée lue par la caméra d'OBS (shared-memory-queue.c) : un en-tête puis trois
    //! images NV12 utilisées à tour de rôle, chacune précédée de 32 octets (son heure).
    use std::sync::atomic::{AtomicU32, Ordering};

    const HEADER: usize = 80;
    const FRAME_HEADER: usize = 32;
    const STARTING: u32 = 1;
    const READY: u32 = 2;
    const STOPPING: u32 = 3;

    /// (places des trois images, taille totale).
    pub fn layout(w: usize, h: usize) -> ([usize; 3], usize) {
        let align = |n: usize| (n + 31) & !31;
        let mut at = align(HEADER);
        let mut off = [0; 3];
        for o in &mut off {
            *o = at;
            at = align(at + w * h * 3 / 2 + FRAME_HEADER);
        }
        (off, at)
    }

    /// Écrit dans la mémoire `base` (au moins `layout(w, h).1` octets, alignée sur 8).
    pub struct Writer {
        base: *mut u8,
        off: [usize; 3],
        pub size: (usize, usize),
        n: u32,
    }
    unsafe impl Send for Writer {}

    impl Writer {
        pub unsafe fn new(base: *mut u8, w: usize, h: usize, fps: u64) -> Writer {
            let (off, _) = layout(w, h);
            let word = base as *mut u32;
            let head = [0, 0, STARTING, off[0] as u32, off[1] as u32, off[2] as u32, 0, w as u32, h as u32];
            for (i, v) in head.into_iter().enumerate() {
                word.add(i).write_volatile(v);
            }
            (base.add(40) as *mut u64).write_volatile(10_000_000 / fps);
            Writer { base, off, size: (w, h), n: 0 }
        }

        fn word(&self, i: usize) -> &AtomicU32 {
            unsafe { &*(self.base as *const AtomicU32).add(i) }
        }

        pub fn write(&mut self, nv12: &[u8], ns: u64) {
            if nv12.len() != self.size.0 * self.size.1 * 3 / 2 {
                return;
            }
            self.n = self.n.wrapping_add(1);
            self.word(0).store(self.n, Ordering::Release);
            unsafe {
                let at = self.base.add(self.off[self.n as usize % 3]);
                (at as *mut u64).write_volatile(ns);
                std::ptr::copy_nonoverlapping(nv12.as_ptr(), at.add(FRAME_HEADER), nv12.len());
            }
            self.word(1).store(self.n, Ordering::Release);
            self.word(2).store(READY, Ordering::Release);
        }

        pub fn stop(&mut self) {
            self.word(2).store(STOPPING, Ordering::Release);
        }
    }

    /// RVB → NV12 (BT.601, plage vidéo), le format attendu. Largeur et hauteur paires.
    pub fn nv12(rgb: &[u8], w: usize, h: usize) -> Vec<u8> {
        let mut out = vec![0u8; w * h * 3 / 2];
        let (luma, chroma) = out.split_at_mut(w * h);
        for (y, p) in luma.iter_mut().zip(rgb.chunks_exact(3)) {
            *y = ((66 * p[0] as i32 + 129 * p[1] as i32 + 25 * p[2] as i32 + 128) / 256 + 16) as u8;
        }
        for (cy, line) in chroma.chunks_exact_mut(w).enumerate() {
            for (cx, uv) in line.chunks_exact_mut(2).enumerate() {
                let i = (cy * 2 * w + cx * 2) * 3;
                let sum = |c: usize| (rgb[i + c] as i32 + rgb[i + 3 + c] as i32 + rgb[i + w * 3 + c] as i32 + rgb[i + w * 3 + 3 + c] as i32) / 4;
                let (r, g, b) = (sum(0), sum(1), sum(2));
                uv[0] = (((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128) as u8;
                uv[1] = (((112 * r - 94 * g - 18 * b + 128) >> 8) + 128) as u8;
            }
        }
        out
    }
}

// ---------------------------------------------------------------- PC : caméra virtuelle

#[cfg(windows)]
pub use pc::{driver_installed, feed, start, stop};

#[cfg(windows)]
mod pc {
    use super::queue::{layout, nv12, Writer};
    use crate::config;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Memory::*;
    use windows_sys::Win32::System::Registry::*;

    const FPS: u64 = 30;
    /// Dernière image reçue (NV12, largeur, hauteur), pas encore montrée.
    static NEXT: Mutex<Option<(Vec<u8>, usize, usize)>> = Mutex::new(None);
    /// Numéro du démarrage en cours (0 = arrêtée) : un ancien fil s'arrête tout seul.
    static RUN: AtomicU32 = AtomicU32::new(0);
    static LAST_RUN: AtomicU32 = AtomicU32::new(0);

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    /// La caméra virtuelle d'OBS est-elle installée ?
    pub fn driver_installed() -> bool {
        let key = wide("CLSID\\{A3FCE0F5-3493-419F-958A-ABA1250EC20B}\\InprocServer32");
        unsafe {
            let mut h: HKEY = null_mut();
            let ok = RegOpenKeyExW(HKEY_CLASSES_ROOT, key.as_ptr(), 0, KEY_READ, &mut h) == 0;
            if ok {
                RegCloseKey(h);
            }
            ok
        }
    }

    struct Shared {
        map: HANDLE,
        view: MEMORY_MAPPED_VIEW_ADDRESS,
        out: Writer,
    }

    impl Shared {
        /// None si OBS se sert déjà de sa caméra.
        fn open(w: usize, h: usize) -> Option<Shared> {
            let name = wide("OBSVirtualCamVideo");
            unsafe {
                let used = OpenFileMappingW(FILE_MAP_READ, 0, name.as_ptr());
                if !used.is_null() {
                    CloseHandle(used);
                    return None;
                }
                let map = CreateFileMappingW(INVALID_HANDLE_VALUE, null(), PAGE_READWRITE, 0, layout(w, h).1 as u32, name.as_ptr());
                if map.is_null() {
                    return None;
                }
                let view = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, 0);
                if view.Value.is_null() {
                    CloseHandle(map);
                    return None;
                }
                Some(Shared { map, view, out: Writer::new(view.Value as *mut u8, w, h, FPS) })
            }
        }
    }

    impl Drop for Shared {
        fn drop(&mut self) {
            self.out.stop();
            unsafe {
                UnmapViewOfFile(self.view);
                CloseHandle(self.map);
            }
        }
    }

    /// Commence à alimenter la caméra. `busy` est appelé si OBS l'utilise déjà.
    pub fn start(busy: impl Fn() + Send + 'static) {
        let run = LAST_RUN.fetch_add(1, Ordering::SeqCst) + 1;
        RUN.store(run, Ordering::SeqCst);
        *NEXT.lock().unwrap() = None;
        std::thread::spawn(move || {
            let mut cam: Option<Shared> = None;
            let mut frame = Vec::new();
            let t0 = Instant::now();
            let mut refused: Option<Instant> = None;
            while RUN.load(Ordering::SeqCst) == run {
                if let Some((f, w, h)) = NEXT.lock().unwrap().take() {
                    if cam.as_ref().is_none_or(|c| c.out.size != (w, h)) {
                        drop(cam.take());
                        cam = Shared::open(w, h);
                    }
                    if cam.is_some() {
                        refused = None;
                    } else if refused.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(3) {
                        config::log("caméra : OBS utilise déjà sa caméra virtuelle");
                        busy();
                        return;
                    }
                    frame = f;
                }
                // Répétée même sans nouveauté : sinon la caméra affiche le logo d'OBS au moindre à-coup.
                if let Some(c) = cam.as_mut() {
                    c.out.write(&frame, t0.elapsed().as_nanos() as u64);
                }
                std::thread::sleep(Duration::from_millis(1000 / FPS));
            }
        });
    }

    pub fn stop() {
        RUN.store(0, Ordering::SeqCst);
    }

    /// Image JPEG reçue du Mac (ignorée si la caméra n'a pas été demandée ici).
    pub fn feed(jpeg: &[u8]) {
        if RUN.load(Ordering::SeqCst) == 0 {
            return;
        }
        use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
        let mut dec = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(jpeg), DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB));
        let (Ok(rgb), Some((w, h))) = (dec.decode(), dec.dimensions()) else { return };
        if w % 2 == 0 && h % 2 == 0 && w > 0 && h > 0 && rgb.len() == w * h * 3 {
            *NEXT.lock().unwrap() = Some((nv12(&rgb, w, h), w, h));
        }
    }
}

// ---------------------------------------------------------------- Mac : la vraie caméra

/// Filme et envoie à `target` tant que `wanted`. Err(raison) : 2 = macOS refuse, 3 = pas de caméra.
#[cfg(target_os = "macos")]
pub fn send(target: crate::bulk::Target, wanted: impl Fn() -> bool + Send + Sync + 'static) -> Result<(), u8> {
    use std::io::Read;
    use std::sync::{Arc, Mutex};
    let mut child = crate::platform::camera_process().ok_or(3u8)?;
    let mut out = child.stdout.take().ok_or(3u8)?;
    let child = Arc::new(Mutex::new(child));
    let wanted = Arc::new(wanted);
    // Surveillé à part : la lecture ci-dessous peut attendre une image qui ne viendra pas.
    let (c2, w2) = (child.clone(), wanted.clone());
    std::thread::spawn(move || {
        while w2() && matches!(c2.lock().unwrap().try_wait(), Ok(None)) {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        let _ = c2.lock().unwrap().kill();
    });
    let mut frames = 0u32;
    crate::bulk::stream_camera(target, || {
        let mut len = [0u8; 4];
        out.read_exact(&mut len).ok()?;
        let mut jpg = vec![0u8; (u32::from_le_bytes(len) as usize).min(crate::bulk::CAMERA_MAX)];
        out.read_exact(&mut jpg).ok()?;
        frames += 1;
        wanted().then_some(jpg)
    });
    let mut child = child.lock().unwrap();
    // Terminé de lui-même sans une image : refus de macOS, pas de caméra, ou plantage.
    std::thread::sleep(std::time::Duration::from_millis(100));
    let ended = child.try_wait().ok().flatten();
    let _ = child.kill();
    let _ = child.wait();
    crate::config::log(&format!("caméra arrêtée ({frames} images{})", ended.map(|s| format!(", {s}")).unwrap_or_default()));
    match ended {
        Some(s) if frames == 0 && wanted() => Err(if s.code() == Some(3) { 3 } else { 2 }),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::queue::*;

    /// Lit comme le fait la caméra d'OBS : en-tête aux mêmes places, dernière image publiée.
    #[test]
    fn obs_reads_what_we_write() {
        let (w, h) = (4, 2);
        let (off, total) = layout(w, h);
        assert_eq!(off, [96, 160, 224]);
        assert_eq!(layout(1280, 720).1, 96 + 3 * (1280 * 720 * 3 / 2 + 32));
        let mut mem = vec![0u64; total / 8];
        let base = mem.as_mut_ptr() as *mut u8;
        let mut out = unsafe { Writer::new(base, w, h, 30) };
        let u32_at = |i: usize| unsafe { (base as *const u32).add(i).read_volatile() };
        assert_eq!((u32_at(2), u32_at(3), u32_at(7), u32_at(8)), (1, 96, 4, 2));
        assert_eq!(unsafe { (base.add(40) as *const u64).read() }, 333_333);
        for k in 1..=4u8 {
            out.write(&[k; 12], k as u64);
        }
        assert_eq!((u32_at(1), u32_at(2)), (4, 2));
        let at = u32_at(3 + u32_at(1) as usize % 3) as usize;
        assert_eq!(unsafe { *base.add(at + 32) }, 4);
        out.write(&[9; 5], 9); // mauvaise taille : ignorée
        assert_eq!(u32_at(1), 4);
        out.stop();
        assert_eq!(u32_at(2), 3);
    }

    #[test]
    fn colors_become_nv12() {
        let px = |c: [u8; 3]| nv12(&c.repeat(4), 2, 2);
        assert_eq!(px([255, 255, 255]), [235, 235, 235, 235, 128, 128]);
        assert_eq!(px([0, 0, 0]), [16, 16, 16, 16, 128, 128]);
        let red = px([255, 0, 0]);
        assert!(red[4] < 100 && red[5] > 230, "rouge : {red:?}");
    }
}
