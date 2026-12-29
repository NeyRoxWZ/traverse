//! Canal TCP chiffré pour les gros transferts : presse-papier (texte, image, fichiers) et
//! fichiers glissés d'un ordinateur à l'autre. Même port que l'UDP (24842), même clé.
//!
//! Connexion = suite de trames [longueur u32][trame chiffrée (proto::encode_bulk)].
//! Contenu d'une trame : numéro u32 (0, 1, 2…) | type u8 | données.
//!   HELLO  : heure u64 (s)               — première trame, refusée si trop ancienne
//!   TEXT   : texte utf8
//!   IMAGE  : PNG
//!   FILES  : but u8 (0 presse-papier, 1 dépôt) | taille totale u64 (facultative) — annonce des fichiers qui suivent
//!   DIR    : chemin relatif ("dossier/sous-dossier", séparateur /)
//!   FILE   : taille u64 | chemin relatif — suivi de CHUNK jusqu'à la taille
//!   CHUNK  : morceau du fichier en cours
//!   END    : fin

use crate::config;
use crate::proto::{self, Cipher, PORT};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------- progression

/// Un transfert de fichiers en cours (ou fini depuis peu), affiché dans la fenêtre de transfert.
#[derive(Clone, Debug)]
pub struct Xfer {
    pub id: u64,
    pub sending: bool,
    pub name: String,
    pub count: usize,
    pub done: u64,
    pub total: u64,
    /// 0 en cours, 1 terminé, 2 échoué.
    pub state: u8,
    pub path: String,
    started: Instant,
    ended: Option<Instant>,
}

static XFERS: Mutex<Vec<Xfer>> = Mutex::new(Vec::new());
static NEXT_XFER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
/// Combien de temps un transfert fini reste affiché.
const XFER_KEEP: Duration = Duration::from_secs(8);

fn xfer_start(sending: bool, name: String, count: usize, total: u64) -> u64 {
    let id = NEXT_XFER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let first = {
        let mut v = XFERS.lock().unwrap();
        v.retain(|x| x.ended.is_none_or(|t| t.elapsed() < XFER_KEEP));
        let first = v.iter().all(|x| x.state != 0);
        v.push(Xfer { id, sending, name, count, done: 0, total, state: 0, path: String::new(), started: Instant::now(), ended: None });
        first
    };
    if first {
        crate::platform::show_transfers();
    }
    id
}

fn xfer_update(id: u64, f: impl FnOnce(&mut Xfer)) {
    if let Some(x) = XFERS.lock().unwrap().iter_mut().find(|x| x.id == id) {
        f(x);
    }
}

fn xfer_end(id: u64, ok: bool, path: Option<&Path>) {
    xfer_update(id, |x| {
        x.state = if ok { 1 } else { 2 };
        x.ended = Some(Instant::now());
        if ok {
            x.done = x.total.max(x.done);
        }
        if let Some(p) = path {
            x.path = p.display().to_string();
        }
    });
}

/// Transferts à afficher (une ligne `xfer=` chacun dans l'état).
pub fn transfers() -> Vec<Xfer> {
    let mut v = XFERS.lock().unwrap();
    v.retain(|x| x.ended.is_none_or(|t| t.elapsed() < XFER_KEEP));
    v.clone()
}

impl Xfer {
    /// "id|envoi?|état|fait|total|débit o/s|nombre|chemin|nom"
    pub fn encode(&self) -> String {
        let secs = self.ended.unwrap_or_else(Instant::now).duration_since(self.started).as_secs_f64().max(0.2);
        let rate = (self.done as f64 / secs) as u64;
        format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}",
            self.id,
            self.sending as u8,
            self.state,
            self.done,
            self.total,
            rate,
            self.count,
            self.path.replace(['|', '\n'], " "),
            self.name.replace('\n', " ")
        )
    }
}

/// Ligne `xfer=` décodée (fenêtre de transfert).
#[derive(Clone, Debug, Default)]
#[allow(dead_code)]
pub struct XferView {
    pub id: u64,
    pub sending: bool,
    pub state: u8,
    pub done: u64,
    pub total: u64,
    pub rate: u64,
    pub count: usize,
    pub path: String,
    pub name: String,
}

#[allow(dead_code)]
pub fn decode_xfer(v: &str) -> Option<XferView> {
    let p: Vec<&str> = v.splitn(9, '|').collect();
    let [id, s, st, d, t, r, c, path, name] = p[..] else { return None };
    Some(XferView {
        id: id.parse().ok()?,
        sending: s == "1",
        state: st.parse().ok()?,
        done: d.parse().ok()?,
        total: t.parse().ok()?,
        rate: r.parse().ok()?,
        count: c.parse().ok()?,
        path: path.into(),
        name: name.into(),
    })
}

/// "Photo.png" ou "Photo.png et 3 autres".
fn label_for(paths: &[PathBuf]) -> String {
    let first = paths.first().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if paths.len() > 1 {
        crate::i18n::trf("{} and {} more", &[&first, &(paths.len() - 1).to_string()])
    } else {
        first
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Clip {
    Text(String),
    /// Image au format PNG.
    Image(Vec<u8>),
    Files(Vec<PathBuf>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Purpose {
    Clipboard,
    Drop,
    /// Comme Drop, puis ouvert à l'arrivée (fenêtre de document passée d'un écran à l'autre).
    Open,
    /// Dossier partagé : écrit au même chemin (remplace), avec sa date d'origine.
    Folder,
    /// Image d'aperçu de l'écran de l'autre (remplace la précédente).
    Preview,
    /// À imprimer sur l'imprimante de l'ordinateur qui reçoit.
    Print,
    /// Écran en direct : suite d'images JPEG, chacune remplace la précédente.
    Screen,
    /// Caméra : suite d'images JPEG, gardées en mémoire.
    Camera,
}

/// Ce qui arrive de l'autre appareil.
pub enum Incoming {
    Clip(Clip),
    /// Fichiers glissés depuis l'autre ordinateur, enregistrés dans Téléchargements.
    Dropped(Vec<PathBuf>),
    /// Document dont la fenêtre est passée sur cet écran : à ouvrir.
    Opened(Vec<PathBuf>),
    /// Fichiers à imprimer ici.
    Printed(Vec<PathBuf>),
    /// Image JPEG de la caméra de l'autre.
    #[cfg_attr(not(windows), allow(dead_code))]
    Camera(Vec<u8>),
}

const HELLO: u8 = 1;
const TEXT: u8 = 2;
const IMAGE: u8 = 3;
const FILES: u8 = 4;
const DIR: u8 = 5;
const FILE: u8 = 6;
const CHUNK: u8 = 7;
const END: u8 = 8;

const CHUNK_SIZE: usize = 1 << 20;
const MAX_FRAME: usize = CHUNK_SIZE + 4096;
/// Plus grosse trame acceptée : une image ou un texte du presse-papier part en une seule trame.
const MAX_FRAME_IN: usize = CLIP_IMAGE_MAX + (64 << 10);
/// Copier des fichiers plus gros que ça ne les envoie pas (le glisser-déposer n'a pas de limite).
pub const CLIP_FILES_MAX: u64 = 500 << 20;
/// Images de presse-papier au-delà : ignorées.
pub const CLIP_IMAGE_MAX: usize = 64 << 20;

pub type Target = (SocketAddr, Cipher, u64);

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

// ---------------------------------------------------------------- envoi

struct Writer {
    out: BufWriter<TcpStream>,
    cipher: Cipher,
    id: u64,
    seq: u32,
}

impl Writer {
    fn connect((addr, cipher, id): Target) -> std::io::Result<Writer> {
        let s = TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
        s.set_write_timeout(Some(Duration::from_secs(30)))?;
        let _ = s.set_nodelay(true);
        let mut w = Writer { out: BufWriter::with_capacity(CHUNK_SIZE + 64, s), cipher, id, seq: 0 };
        w.frame(HELLO, &now_secs().to_le_bytes())?;
        Ok(w)
    }

    fn frame(&mut self, kind: u8, data: &[u8]) -> std::io::Result<()> {
        let mut plain = Vec::with_capacity(data.len() + 5);
        plain.extend_from_slice(&self.seq.to_le_bytes());
        plain.push(kind);
        plain.extend_from_slice(data);
        self.seq += 1;
        let f = proto::encode_bulk(&self.cipher, self.id, &plain);
        self.out.write_all(&(f.len() as u32).to_le_bytes())?;
        self.out.write_all(&f)
    }

    fn finish(mut self) -> std::io::Result<()> {
        self.frame(END, &[])?;
        self.out.flush()?;
        // Attendre que l'autre ait tout lu (il ferme la connexion).
        let s = self.out.into_inner().map_err(|e| e.into_error())?;
        let _ = s.shutdown(std::net::Shutdown::Write);
        let _ = s.set_read_timeout(Some(Duration::from_secs(30)));
        let _ = (&s).read(&mut [0u8; 1]);
        Ok(())
    }
}

/// Fichiers à envoyer : (chemin relatif avec "/", chemin local, dossier ?, taille).
fn collect(paths: &[PathBuf]) -> Vec<(String, PathBuf, bool, u64)> {
    fn walk(rel: String, p: &Path, out: &mut Vec<(String, PathBuf, bool, u64)>) {
        let Ok(meta) = std::fs::symlink_metadata(p) else { return };
        if meta.file_type().is_symlink() {
            // Lien : on envoie sa cible (fichier ou dossier), sans suivre les boucles.
            if let Ok(m) = std::fs::metadata(p) {
                if m.is_file() {
                    out.push((rel, p.to_path_buf(), false, m.len()));
                } else if m.is_dir() && rel.matches('/').count() < 32 {
                    if let Ok(target) = std::fs::canonicalize(p) {
                        walk(rel, &target, out);
                    }
                }
            }
        } else if meta.is_dir() {
            out.push((rel.clone(), p.to_path_buf(), true, 0));
            if let Ok(rd) = std::fs::read_dir(p) {
                let mut entries: Vec<_> = rd.flatten().collect();
                entries.sort_by_key(|e| e.file_name());
                for e in entries {
                    let name = e.file_name().to_string_lossy().into_owned();
                    walk(format!("{rel}/{name}"), &e.path(), out);
                }
            }
        } else if meta.is_file() {
            out.push((rel, p.to_path_buf(), false, meta.len()));
        }
    }
    let mut out = Vec::new();
    for p in paths {
        if let Some(name) = p.file_name() {
            walk(name.to_string_lossy().into_owned(), p, &mut out);
        }
    }
    out
}

fn send_files(w: &mut Writer, paths: &[PathBuf], purpose: Purpose, max: Option<u64>, xfer: Option<u64>) -> std::io::Result<bool> {
    let items = collect(paths);
    let total: u64 = items.iter().map(|i| i.3).sum();
    if let Some(max) = max {
        if total > max {
            config::log(&format!("fichiers copiés trop gros pour être partagés ({} Mo)", total >> 20));
            return Ok(false);
        }
    }
    if let Some(id) = xfer {
        xfer_update(id, |x| x.total = total);
    }
    let mut head = vec![match purpose {
        Purpose::Clipboard => 0u8,
        Purpose::Drop => 1,
        Purpose::Open => 2,
        Purpose::Folder => 3,
        Purpose::Preview => 4,
        Purpose::Print => 5,
        Purpose::Screen => 6,
        Purpose::Camera => 7,
    }];
    head.extend_from_slice(&total.to_le_bytes());
    if purpose == Purpose::Folder {
        let (sub, mtime) = FOLDER_HEAD.with(|h| h.borrow().clone());
        head.extend_from_slice(&mtime.to_le_bytes());
        head.extend_from_slice(sub.as_bytes());
    }
    w.frame(FILES, &head)?;
    let mut buf = vec![0u8; CHUNK_SIZE];
    for (rel, path, is_dir, size) in items {
        if is_dir {
            w.frame(DIR, rel.as_bytes())?;
            continue;
        }
        let Ok(mut f) = File::open(&path) else {
            config::log(&format!("fichier illisible : {}", path.display()));
            continue;
        };
        let mut head = size.to_le_bytes().to_vec();
        head.extend_from_slice(rel.as_bytes());
        w.frame(FILE, &head)?;
        let mut left = size;
        while left > 0 {
            let n = f.read(&mut buf[..(left.min(CHUNK_SIZE as u64)) as usize])?;
            if n == 0 {
                // Fichier raccourci pendant l'envoi : on complète avec des zéros.
                let pad = left.min(CHUNK_SIZE as u64) as usize;
                buf[..pad].fill(0);
                w.frame(CHUNK, &buf[..pad])?;
                left -= pad as u64;
                continue;
            }
            w.frame(CHUNK, &buf[..n])?;
            left -= n as u64;
            if let Some(id) = xfer {
                xfer_update(id, |x| x.done += n as u64);
            }
        }
    }
    Ok(true)
}

/// Envoie le presse-papier à l'autre appareil (en arrière-plan).
pub fn send_clip(target: Target, clip: Clip) {
    std::thread::Builder::new()
        .name("bulk-send".into())
        .spawn(move || {
            let what = match &clip {
                Clip::Text(t) => format!("texte, {} caractères", t.chars().count()),
                Clip::Image(png) => format!("image, {} Ko", png.len() >> 10),
                Clip::Files(paths) => format!("{} fichier(s)", paths.len()),
            };
            let r = (|| -> std::io::Result<bool> {
                let mut w = Writer::connect(target)?;
                match &clip {
                    Clip::Text(t) => w.frame(TEXT, t.as_bytes())?,
                    Clip::Image(png) => w.frame(IMAGE, png)?,
                    Clip::Files(paths) => {
                        if !send_files(&mut w, paths, Purpose::Clipboard, Some(CLIP_FILES_MAX), None)? {
                            return Ok(false);
                        }
                    }
                }
                w.finish()?;
                Ok(true)
            })();
            match r {
                Ok(false) => {}
                Ok(true) => config::log(&format!("presse-papier envoyé ({what})")),
                Err(e) => config::log(&format!("presse-papier ({what}) non envoyé : {e}")),
            }
        })
        .ok();
}

thread_local! {
    /// (sous-dossier, date) du fichier de dossier partagé en cours d'envoi.
    static FOLDER_HEAD: std::cell::RefCell<(String, u64)> = const { std::cell::RefCell::new((String::new(), 0)) };
}

/// Dossier partagé : envoie un fichier, rangé dans `sub` chez l'autre, avec sa date.
pub fn send_folder(target: Target, sub: String, path: PathBuf, mtime: u64) {
    std::thread::Builder::new()
        .name("bulk-folder".into())
        .spawn(move || {
            FOLDER_HEAD.with(|h| *h.borrow_mut() = (sub, mtime));
            let r = (|| -> std::io::Result<()> {
                let mut w = Writer::connect(target)?;
                send_files(&mut w, std::slice::from_ref(&path), Purpose::Folder, None, None)?;
                w.finish()
            })();
            if let Err(e) = r {
                config::log(&format!("dossier partagé : envoi de {} échoué ({e})", path.display()));
            }
        })
        .ok();
}

/// Dernière image de l'écran en direct reçue (dans le dossier temporaire).
pub const LIVE_FILE: &str = "traverse-live.jpg";

/// Écran en direct : envoie des images JPEG tant que `next` en fournit (elle règle aussi la cadence).
/// Renvoie quand `next` rend `None` ou que la connexion tombe.
pub fn stream_screen(target: Target, next: impl FnMut() -> Option<Vec<u8>>) {
    stream(target, 6, "écran en direct", next);
}

/// Plus grosse image de caméra acceptée.
pub const CAMERA_MAX: usize = 4 << 20;

/// Caméra : même chose, mais les images restent en mémoire à l'arrivée.
#[cfg(any(target_os = "macos", test))]
pub fn stream_camera(target: Target, next: impl FnMut() -> Option<Vec<u8>>) {
    stream(target, 7, "caméra", next);
}

fn stream(target: Target, purpose: u8, what: &str, mut next: impl FnMut() -> Option<Vec<u8>>) {
    let r = (|| -> std::io::Result<()> {
        let mut w = Writer::connect(target)?;
        let mut head = vec![purpose];
        head.extend_from_slice(&0u64.to_le_bytes());
        w.frame(FILES, &head)?;
        while let Some(jpg) = next() {
            let mut h = (jpg.len() as u64).to_le_bytes().to_vec();
            h.extend_from_slice(b"image.jpg");
            w.frame(FILE, &h)?;
            for c in jpg.chunks(CHUNK_SIZE) {
                w.frame(CHUNK, c)?;
            }
            w.out.flush()?;
        }
        w.finish()
    })();
    if let Err(e) = r {
        config::log(&format!("{what} : envoi interrompu ({e})"));
    }
}

/// Fichier d'aperçu reçu (dans le dossier temporaire).
pub const PREVIEW_FILE: &str = "traverse-preview.png";

/// Aperçu d'écran : envoie l'image (bloque jusqu'à la fin de l'envoi).
pub fn send_preview(target: Target, path: &Path) -> bool {
    (|| -> std::io::Result<()> {
        let mut w = Writer::connect(target)?;
        send_files(&mut w, &[path.to_path_buf()], Purpose::Preview, None, None)?;
        w.finish()
    })()
    .is_ok()
}

/// Envoie des fichiers glissés vers l'autre appareil (en arrière-plan).
pub fn send_drop(target: Target, paths: Vec<PathBuf>, open: bool) {
    send_with(target, paths, if open { Purpose::Open } else { Purpose::Drop });
}

/// Envoie des fichiers à imprimer sur l'imprimante de l'autre ordinateur.
pub fn send_print(target: Target, paths: Vec<PathBuf>) {
    send_with(target, paths, Purpose::Print);
}

fn send_with(target: Target, paths: Vec<PathBuf>, purpose: Purpose) {
    std::thread::Builder::new()
        .name("bulk-drop".into())
        .spawn(move || {
            let id = xfer_start(true, label_for(&paths), paths.len(), 0);
            let r = (|| -> std::io::Result<()> {
                let mut w = Writer::connect(target)?;
                send_files(&mut w, &paths, purpose, None, Some(id))?;
                w.finish()
            })();
            xfer_end(id, r.is_ok(), None);
            match r {
                Ok(()) => {
                    config::log(&format!("{} élément(s) glissé(s) envoyé(s)", paths.len()));
                    crate::extras::stat("files", paths.len() as u64);
                }
                Err(e) => config::log(&format!("glisser-déposer échoué : {e}")),
            }
        })
        .ok();
}

// ---------------------------------------------------------------- réception

static DROP_DIR: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Dossier choisi dans les réglages pour les fichiers glissés (vide = Téléchargements).
pub fn set_drop_dir(dir: &str) {
    *DROP_DIR.lock().unwrap() = dir.trim().to_string();
}

/// Où arrivent les fichiers glissés : le dossier choisi s'il existe, sinon Téléchargements.
pub fn downloads_dir() -> PathBuf {
    let chosen = DROP_DIR.lock().unwrap().clone();
    if !chosen.is_empty() && Path::new(&chosen).is_dir() {
        return PathBuf::from(chosen);
    }
    config::home().join("Downloads")
}

/// Dossier temporaire des fichiers reçus par le presse-papier (on garde les 5 derniers envois).
fn clipboard_dir() -> PathBuf {
    let base = config::dir().join("received");
    if let Ok(rd) = std::fs::read_dir(&base) {
        let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        // Gardés un jour (on peut encore les coller), et au plus 30 envois.
        let n = dirs.len();
        let day = std::time::Duration::from_secs(24 * 3600);
        for (i, d) in dirs.into_iter().enumerate() {
            let old = std::fs::metadata(&d).and_then(|m| m.modified()).map(|t| t.elapsed().unwrap_or_default() > day).unwrap_or(false);
            if old || i + 30 < n {
                let _ = std::fs::remove_dir_all(d);
            }
        }
    }
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    base.join(format!("{ms:015}"))
}

/// Nom de fichier accepté par Windows comme par macOS : les caractères interdits
/// (`< > : " / \ | ? *`, contrôles) deviennent `_`, les noms réservés de Windows (CON, NUL,
/// COM1…) sont préfixés, et les points/espaces finaux retirés. N'importe quel fichier passe.
pub fn portable_name(name: &str) -> String {
    let mut s: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
    while s.ends_with(['.', ' ']) {
        s.pop();
    }
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        s.insert(0, '_');
    }
    if s.is_empty() {
        s = "_".into();
    }
    s
}

/// Chemin relatif reçu → composants sûrs (pas de "..", pas de chemin absolu), noms adaptés au système.
fn safe_parts(rel: &str) -> Option<Vec<String>> {
    let parts: Vec<&str> = rel.split('/').collect();
    if parts.iter().any(|c| c.is_empty() || *c == "." || *c == "..") {
        return None;
    }
    Some(parts.into_iter().map(portable_name).collect())
}

/// "photo.png" → "photo (2).png" tant que le nom est pris.
fn unique(dir: &Path, name: &str) -> String {
    if !dir.join(name).exists() {
        return name.to_string();
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (2..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|c| !dir.join(c).exists())
        .unwrap_or_else(|| name.to_string())
}

struct Receive {
    dest: PathBuf,
    purpose: Purpose,
    /// Éléments de premier niveau créés (nom reçu → nom choisi sur le disque).
    tops: Vec<(String, String)>,
    file: Option<(BufWriter<File>, u64)>,
    /// Suivi affiché (fichiers glissés seulement).
    xfer: Option<u64>,
    /// Dossier partagé : date d'origine du fichier reçu.
    folder_mtime: u64,
    /// Image de caméra en cours (octets, taille annoncée).
    image: (Vec<u8>, usize),
}

impl Receive {
    fn path_for(&mut self, rel: &str) -> Option<PathBuf> {
        let mut parts = safe_parts(rel)?;
        if self.purpose == Purpose::Screen {
            // Écrit à côté puis renomme : la fenêtre ne lit jamais une image à moitié reçue.
            self.tops = vec![(parts[0].clone(), LIVE_FILE.into())];
            return Some(self.dest.join(format!("{LIVE_FILE}.part")));
        }
        if self.purpose == Purpose::Preview {
            // Toujours le même fichier, lu par la fenêtre d'aperçu.
            self.tops = vec![(parts[0].clone(), PREVIEW_FILE.into())];
            return Some(self.dest.join(PREVIEW_FILE));
        }
        if self.purpose == Purpose::Folder {
            // Même chemin que chez l'autre : on remplace la version d'ici.
            let p = parts.iter().fold(self.dest.clone(), |p, c| p.join(c));
            if !self.tops.iter().any(|(a, _)| *a == parts[0]) {
                self.tops.push((parts[0].clone(), parts[0].clone()));
            }
            return Some(p);
        }
        let first = parts[0].clone();
        let local = match self.tops.iter().find(|(a, _)| *a == first) {
            Some((_, b)) => b.clone(),
            None => {
                let b = unique(&self.dest, &first);
                self.tops.push((first, b.clone()));
                if let Some(id) = self.xfer {
                    let (n, name) = (self.tops.len(), self.tops[0].1.clone());
                    xfer_update(id, |x| {
                        x.count = n;
                        x.name = if n > 1 { crate::i18n::trf("{} and {} more", &[&name, &(n - 1).to_string()]) } else { name };
                    });
                }
                b
            }
        };
        parts[0] = local;
        Some(parts.iter().fold(self.dest.clone(), |p, c| p.join(c)))
    }

    fn paths(&self) -> Vec<PathBuf> {
        self.tops.iter().map(|(_, b)| self.dest.join(b)).collect()
    }
}

fn handle(stream: TcpStream, opener: &dyn Fn(&[u8]) -> Option<Vec<u8>>, deliver: &dyn Fn(Incoming)) -> Result<(), String> {
    let mut current: Option<u64> = None;
    let r = handle_inner(stream, opener, deliver, &mut current);
    if let (Err(_), Some(id)) = (&r, current) {
        xfer_end(id, false, None);
    }
    r
}

fn handle_inner(
    stream: TcpStream,
    opener: &dyn Fn(&[u8]) -> Option<Vec<u8>>,
    deliver: &dyn Fn(Incoming),
    current: &mut Option<u64>,
) -> Result<(), String> {
    stream.set_read_timeout(Some(Duration::from_secs(60))).map_err(|e| e.to_string())?;
    let mut input = BufReader::with_capacity(MAX_FRAME, &stream);
    let mut expected: u32 = 0;
    let mut rx: Option<Receive> = None;
    let mut frame = Vec::new();
    loop {
        let mut len = [0u8; 4];
        input.read_exact(&mut len).map_err(|e| format!("connexion coupée : {e}"))?;
        let len = u32::from_le_bytes(len) as usize;
        if len > MAX_FRAME_IN {
            return Err("trame trop grande".into());
        }
        frame.resize(len, 0);
        input.read_exact(&mut frame).map_err(|e| format!("connexion coupée : {e}"))?;
        let plain = opener(&frame).ok_or("trame refusée (code d'appairage différent ?)")?;
        if plain.len() < 5 || u32::from_le_bytes(plain[..4].try_into().unwrap()) != expected {
            return Err("trame hors séquence".into());
        }
        expected += 1;
        let (kind, data) = (plain[4], &plain[5..]);
        if expected == 1 {
            let t = data.get(..8).map(|b| u64::from_le_bytes(b.try_into().unwrap())).ok_or("début invalide")?;
            if kind != HELLO || t.abs_diff(now_secs()) > 600 {
                return Err("début invalide ou horloges trop différentes".into());
            }
            continue;
        }
        match kind {
            TEXT => deliver(Incoming::Clip(Clip::Text(String::from_utf8_lossy(data).into_owned()))),
            IMAGE => deliver(Incoming::Clip(Clip::Image(data.to_vec()))),
            FILES => {
                let purpose = match data.first() {
                    Some(&1) => Purpose::Drop,
                    Some(&2) => Purpose::Open,
                    Some(&3) => Purpose::Folder,
                    Some(&4) => Purpose::Preview,
                    Some(&5) => Purpose::Print,
                    Some(&6) => Purpose::Screen,
                    Some(&7) => Purpose::Camera,
                    _ => Purpose::Clipboard,
                };
                let mut folder_mtime = 0;
                let dest = match purpose {
                    Purpose::Clipboard => clipboard_dir(),
                    Purpose::Folder => {
                        folder_mtime = data.get(9..17).map(|b| u64::from_le_bytes(b.try_into().unwrap())).unwrap_or(0);
                        let sub = String::from_utf8_lossy(data.get(17..).unwrap_or(&[])).into_owned();
                        crate::shared::dest_dir(&sub).ok_or("dossier partagé : chemin refusé")?
                    }
                    Purpose::Preview | Purpose::Screen | Purpose::Camera => std::env::temp_dir(),
                    Purpose::Print => std::env::temp_dir().join("traverse-print"),
                    _ => downloads_dir(),
                };
                std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
                let total = data.get(1..9).map(|b| u64::from_le_bytes(b.try_into().unwrap())).unwrap_or(0);
                let xfer = matches!(purpose, Purpose::Drop | Purpose::Open | Purpose::Print).then(|| xfer_start(false, String::new(), 0, total));
                *current = xfer;
                rx = Some(Receive { dest, purpose, tops: Vec::new(), file: None, xfer, folder_mtime, image: (Vec::new(), 0) });
            }
            DIR => {
                let r = rx.as_mut().ok_or("dossier hors transfert")?;
                let p = r.path_for(&String::from_utf8_lossy(data)).ok_or("chemin refusé")?;
                std::fs::create_dir_all(&p).map_err(|e| e.to_string())?;
            }
            FILE => {
                let r = rx.as_mut().ok_or("fichier hors transfert")?;
                if data.len() < 8 {
                    return Err("fichier invalide".into());
                }
                let size = u64::from_le_bytes(data[..8].try_into().unwrap());
                if r.purpose == Purpose::Camera {
                    if size as usize > CAMERA_MAX {
                        return Err("image de caméra trop grande".into());
                    }
                    r.image = (Vec::with_capacity(size as usize), size as usize);
                    continue;
                }
                let p = r.path_for(&String::from_utf8_lossy(&data[8..])).ok_or("chemin refusé")?;
                if let Some(parent) = p.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                let mut how = std::fs::OpenOptions::new();
                how.write(true).create(true).truncate(true);
                // Image remplacée 30 fois par seconde : Windows la garde en mémoire, sans user le disque.
                #[cfg(windows)]
                if r.purpose == Purpose::Screen {
                    std::os::windows::fs::OpenOptionsExt::attributes(&mut how, 0x100); // FILE_ATTRIBUTE_TEMPORARY
                }
                let f = how.open(&p).map_err(|e| format!("{} : {e}", p.display()))?;
                r.file = Some((BufWriter::with_capacity(CHUNK_SIZE, f), size));
            }
            CHUNK => {
                let r = rx.as_mut().ok_or("morceau hors transfert")?;
                if r.purpose == Purpose::Camera {
                    let (img, size) = &mut r.image;
                    if img.len() + data.len() > *size {
                        return Err("image plus longue qu'annoncé".into());
                    }
                    img.extend_from_slice(data);
                    if img.len() == *size {
                        deliver(Incoming::Camera(std::mem::take(img)));
                    }
                    continue;
                }
                let (f, left) = r.file.as_mut().ok_or("morceau sans fichier")?;
                if data.len() as u64 > *left {
                    return Err("fichier plus long qu'annoncé".into());
                }
                f.write_all(data).map_err(|e| e.to_string())?;
                *left -= data.len() as u64;
                if let Some(id) = r.xfer {
                    xfer_update(id, |x| x.done += data.len() as u64);
                }
                if *left == 0 {
                    let (mut f, _) = r.file.take().unwrap();
                    f.flush().map_err(|e| e.to_string())?;
                    if r.purpose == Purpose::Screen {
                        drop(f);
                        let _ = std::fs::rename(r.dest.join(format!("{LIVE_FILE}.part")), r.dest.join(LIVE_FILE));
                    }
                }
            }
            END => {
                if let Some(mut r) = rx.take() {
                    if let Some((mut f, _)) = r.file.take() {
                        let _ = f.flush();
                    }
                    let paths = r.paths();
                    if let Some(id) = r.xfer {
                        xfer_end(id, true, paths.first().map(|p| p.as_path()));
                    }
                    config::log(&format!("{} élément(s) reçu(s) dans {}", paths.len(), r.dest.display()));
                    if !paths.is_empty() {
                        deliver(match r.purpose {
                            Purpose::Clipboard => Incoming::Clip(Clip::Files(paths)),
                            Purpose::Drop => Incoming::Dropped(paths),
                            Purpose::Open => Incoming::Opened(paths),
                            Purpose::Print => Incoming::Printed(paths),
                            Purpose::Preview | Purpose::Screen | Purpose::Camera => return Ok(()),
                            Purpose::Folder => {
                                for p in &paths {
                                    crate::shared::received(p, r.folder_mtime);
                                }
                                return Ok(());
                            }
                        });
                    }
                }
                return Ok(());
            }
            _ => return Err(format!("type inconnu {kind}")),
        }
    }
}

/// Écoute les transferts de l'autre appareil. `deliver` est appelé depuis un thread réseau.
pub fn serve(
    opener: impl Fn(&[u8]) -> Option<Vec<u8>> + Send + Clone + 'static,
    deliver: impl Fn(Incoming) + Send + Clone + 'static,
) {
    let listener = match TcpListener::bind((Ipv4Addr::UNSPECIFIED, PORT)) {
        Ok(l) => l,
        Err(e) => {
            config::log(&format!("transferts indisponibles (port TCP {PORT}) : {e}"));
            return;
        }
    };
    std::thread::Builder::new()
        .name("bulk".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let (opener, deliver) = (opener.clone(), deliver.clone());
                std::thread::Builder::new()
                    .name("bulk-rx".into())
                    .spawn(move || {
                        let from = stream.peer_addr().map(|a| a.to_string()).unwrap_or_default();
                        if let Err(e) = handle(stream, &opener, &deliver) {
                            config::log(&format!("transfert de {from} interrompu : {e}"));
                        }
                    })
                    .ok();
            }
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_paths() {
        assert!(safe_parts("a/b.txt").is_some());
        assert!(safe_parts("../x").is_none());
        assert!(safe_parts("a//b").is_none());
        assert!(safe_parts("/etc/passwd").is_none());
        assert_eq!(safe_parts("C:/x"), Some(vec!["C_".to_string(), "x".to_string()]));
        assert_eq!(safe_parts("a\\..\\b"), Some(vec!["a_.._b".to_string()]));
        assert_eq!(portable_name("plan?.json"), "plan_.json");
        assert_eq!(portable_name("CON.txt"), "_CON.txt");
        assert_eq!(portable_name("notes. "), "notes");
        assert_eq!(portable_name("été 2026 «ok».mp4"), "été 2026 «ok».mp4");
    }

    #[test]
    fn live_screen_frames_replace_each_other() {
        let cipher = Cipher::new("ABCD-EFGH");
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let c2 = cipher.clone();
        let server = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let opener = move |b: &[u8]| proto::decode_bulk(b, &c2).map(|(_, p)| p);
            handle(s, &opener, &|_| {}).unwrap();
        });
        let mut n = 0u8;
        stream_screen((addr, cipher, 7), || {
            n += 1;
            (n <= 3).then(|| vec![n; 3000])
        });
        server.join().unwrap();
        let got = std::fs::read(std::env::temp_dir().join(LIVE_FILE)).unwrap();
        assert_eq!(got, vec![3u8; 3000]);
    }

    #[test]
    fn camera_images_stay_in_memory() {
        let cipher = Cipher::new("ABCD-EFGH");
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let c2 = cipher.clone();
        let server = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let got = std::sync::Mutex::new(Vec::new());
            let opener = move |b: &[u8]| proto::decode_bulk(b, &c2).map(|(_, p)| p);
            handle(s, &opener, &|i| if let Incoming::Camera(j) = i { got.lock().unwrap().push((j[0], j.len())) }).unwrap();
            got.into_inner().unwrap()
        });
        let mut n = 0u8;
        stream_camera((addr, cipher, 7), || {
            n += 1;
            (n <= 2).then(|| vec![n; CHUNK_SIZE + n as usize])
        });
        assert_eq!(server.join().unwrap(), [(1, CHUNK_SIZE + 1), (2, CHUNK_SIZE + 2)]);
    }

    #[test]
    fn roundtrip_files() {
        let tmp = std::env::temp_dir().join(format!("traverse-test-{}", now_secs()));
        let src = tmp.join("src");
        std::fs::create_dir_all(src.join("dossier/sous")).unwrap();
        std::fs::write(src.join("dossier/a.txt"), b"bonjour").unwrap();
        std::fs::write(src.join("dossier/sous/b.bin"), vec![7u8; 3 * CHUNK_SIZE + 5]).unwrap();
        std::fs::write(src.join("seul.txt"), b"").unwrap();

        let cipher = Cipher::new("ABCD-EFGH");
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let c2 = cipher.clone();
        let dest = tmp.join("dest");
        let d2 = dest.clone();
        let server = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let got = std::sync::Mutex::new(Vec::new());
            // Réception : on redirige vers `dest` en remplaçant le dossier presse-papier.
            let opener = move |b: &[u8]| proto::decode_bulk(b, &c2).map(|(_, p)| p);
            handle(s, &opener, &|i| got.lock().unwrap().push(i)).unwrap();
            let items = got.into_inner().unwrap();
            assert_eq!(items.len(), 1);
            let Incoming::Clip(Clip::Files(paths)) = &items[0] else { panic!() };
            assert_eq!(paths.len(), 2);
            for p in paths {
                let to = d2.join(p.file_name().unwrap());
                std::fs::create_dir_all(&d2).unwrap();
                std::fs::rename(p, to).unwrap();
            }
        });
        let mut w = Writer::connect((addr, cipher, 1)).unwrap();
        assert!(send_files(&mut w, &[src.join("dossier"), src.join("seul.txt")], Purpose::Clipboard, None, None).unwrap());
        w.finish().unwrap();
        server.join().unwrap();
        assert_eq!(std::fs::read(dest.join("dossier/a.txt")).unwrap(), b"bonjour");
        assert_eq!(std::fs::read(dest.join("dossier/sous/b.bin")).unwrap().len(), 3 * CHUNK_SIZE + 5);
        assert_eq!(std::fs::read(dest.join("seul.txt")).unwrap().len(), 0);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn big_image_goes_through() {
        // Une capture plein écran fait souvent plusieurs Mo : elle doit passer en entier.
        let cipher = Cipher::new("ABCD-EFGH");
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let c2 = cipher.clone();
        let server = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let got = std::sync::Mutex::new(Vec::new());
            let opener = move |b: &[u8]| proto::decode_bulk(b, &c2).map(|(_, p)| p);
            handle(s, &opener, &|i| got.lock().unwrap().push(i)).unwrap();
            got.into_inner().unwrap()
        });
        let png: Vec<u8> = (0..5_000_000u32).map(|i| (i % 251) as u8).collect();
        let mut w = Writer::connect((addr, cipher, 1)).unwrap();
        w.frame(IMAGE, &png).unwrap();
        w.finish().unwrap();
        let items = server.join().unwrap();
        assert!(matches!(&items[..], [Incoming::Clip(Clip::Image(b))] if *b == png));
    }
}
