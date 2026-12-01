//! Dossier partagé : « Traverse partagé » (dans le dossier personnel) est gardé identique sur
//! tous les ordinateurs connectés. Ajouts et modifications partent tout de suite, les
//! suppressions aussi ; à la connexion, chacun récupère ce qui lui manque (le plus récent gagne).

use crate::config;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Chemin relatif (séparateur /) → (taille, date de modification en secondes).
pub type Listing = Vec<(String, u64, u64)>;

struct State {
    root: Option<PathBuf>,
    known: HashMap<String, (u64, u64)>,
}

static S: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State { root: None, known: HashMap::new() }));

/// Dossier partagé (créé au premier usage, nom dans la langue de l'utilisateur).
pub fn root() -> PathBuf {
    if let Some(r) = S.lock().unwrap().root.clone() {
        return r;
    }
    let home = config::home();
    // Un dossier déjà créé (dans une autre langue) est repris tel quel.
    let existing = ["Traverse partagé", "Traverse Shared", "Traverse compartido", "Traverse geteilt", "Traverse compartilhado", "Traverse condiviso"]
        .iter()
        .map(|n| home.join(n))
        .find(|p| p.is_dir());
    let r = existing.unwrap_or_else(|| home.join(crate::i18n::tr("Traverse partagé")));
    let _ = std::fs::create_dir_all(&r);
    S.lock().unwrap().root = Some(r.clone());
    r
}

fn secs(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn ignored(name: &str) -> bool {
    let l = name.to_lowercase();
    name.starts_with('.') || name.starts_with("~$") || l == "desktop.ini" || l == "thumbs.db" || l.ends_with(".tmp") || l.ends_with(".part") || l.ends_with(".crdownload")
}

/// Contenu actuel du dossier.
fn scan() -> HashMap<String, (u64, u64)> {
    fn walk(dir: &Path, rel: &str, depth: u8, out: &mut HashMap<String, (u64, u64)>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if ignored(&name) {
                continue;
            }
            let r = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            let Ok(md) = e.metadata() else { continue };
            if md.is_dir() && depth < 16 {
                walk(&e.path(), &r, depth + 1, out);
            } else if md.is_file() {
                out.insert(r, (md.len(), md.modified().map(secs).unwrap_or(0)));
            }
        }
    }
    let mut out = HashMap::new();
    walk(&root(), "", 0, &mut out);
    out
}

/// Au démarrage : on part de ce qui est sur le disque, sans rien envoyer.
pub fn init() {
    let now = scan();
    S.lock().unwrap().known = now;
}

pub fn listing() -> Listing {
    S.lock().unwrap().known.iter().map(|(k, (s, m))| (k.clone(), *s, *m)).collect()
}

/// Changements faits ici depuis la dernière fois : (fichiers à envoyer, chemins supprimés).
/// Un fichier en cours d'écriture (modifié il y a moins de 2 s) attend le passage suivant.
pub fn poll() -> (Vec<(String, PathBuf, u64)>, Vec<String>) {
    let now = scan();
    let fresh = secs(SystemTime::now()).saturating_sub(2);
    let mut s = S.lock().unwrap();
    let mut changed = Vec::new();
    for (rel, (size, mtime)) in &now {
        if s.known.get(rel) != Some(&(*size, *mtime)) && *mtime <= fresh {
            changed.push((rel.clone(), root_join(rel), *mtime));
            s.known.insert(rel.clone(), (*size, *mtime));
        }
    }
    let deleted: Vec<String> = s.known.keys().filter(|k| !now.contains_key(*k)).cloned().collect();
    for d in &deleted {
        s.known.remove(d);
    }
    (changed, deleted)
}

fn root_join(rel: &str) -> PathBuf {
    rel.split('/').fold(root(), |p, c| p.join(c))
}

/// Chemin relatif sans « .. » ni racine.
fn safe(rel: &str) -> bool {
    !rel.is_empty() && rel.split('/').all(|c| !c.is_empty() && c != "." && c != ".." && !c.contains(['\\', ':']))
}

/// Ce que l'autre a et qu'il nous faut (absent ici, ou plus récent chez lui).
pub fn wanted(remote: &Listing) -> Vec<String> {
    let s = S.lock().unwrap();
    remote
        .iter()
        .filter(|(rel, _, m)| safe(rel) && s.known.get(rel).is_none_or(|(_, lm)| *m > lm + 2))
        .map(|(rel, _, _)| rel.clone())
        .collect()
}

/// Fichier à envoyer pour ce chemin (s'il existe), avec sa date.
pub fn file_for(rel: &str) -> Option<(PathBuf, u64)> {
    if !safe(rel) {
        return None;
    }
    let p = root_join(rel);
    let m = std::fs::metadata(&p).ok().filter(|m| m.is_file())?;
    Some((p, m.modified().map(secs).unwrap_or(0)))
}

/// Dossier de destination (sous-dossier relatif) d'un fichier reçu.
pub fn dest_dir(sub: &str) -> Option<PathBuf> {
    (sub.is_empty() || safe(sub)).then(|| if sub.is_empty() { root() } else { root_join(sub) })
}

/// Fichier reçu d'un autre ordinateur : on lui remet sa date d'origine et on le note comme
/// connu (sinon on le renverrait).
pub fn received(path: &Path, mtime: u64) {
    if mtime > 0 {
        if let Ok(f) = std::fs::File::options().write(true).open(path) {
            let _ = f.set_modified(UNIX_EPOCH + Duration::from_secs(mtime));
        }
    }
    let Ok(rel) = path.strip_prefix(root()) else { return };
    let rel = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
    if let Ok(m) = std::fs::metadata(path) {
        S.lock().unwrap().known.insert(rel, (m.len(), m.modified().map(secs).unwrap_or(mtime)));
    }
}

/// Supprimé sur un autre ordinateur : supprimé ici (vers la corbeille si possible).
pub fn delete(rel: &str) {
    if !safe(rel) {
        return;
    }
    let p = root_join(rel);
    S.lock().unwrap().known.remove(rel);
    if p.is_file() {
        crate::platform::trash(&p);
        config::log(&format!("dossier partagé : {rel} supprimé"));
    }
}

/// Découpe une liste en morceaux qui tiennent dans un paquet réseau.
pub fn chunks<T: Clone>(items: &[T], size_of: impl Fn(&T) -> usize) -> Vec<Vec<T>> {
    let mut out = vec![Vec::new()];
    let mut used = 0;
    for it in items {
        let n = size_of(it) + 24;
        if used + n > 6_000 && !out.last().unwrap().is_empty() {
            out.push(Vec::new());
            used = 0;
        }
        out.last_mut().unwrap().push(it.clone());
        used += n;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_checked() {
        assert!(safe("a/b.txt"));
        assert!(!safe("../x"));
        assert!(!safe("a//b"));
        assert!(!safe("C:/x"));
        assert!(ignored(".DS_Store") && ignored("~$doc.docx") && !ignored("photo.jpg"));
        let c = chunks(&(0..1000).map(|i| format!("dossier/fichier-{i}.txt")).collect::<Vec<_>>(), |s| s.len());
        assert!(c.len() > 1 && c.iter().map(|v| v.len()).sum::<usize>() == 1000);
    }
}
