//! Mise à jour automatique depuis les releases GitHub publiques.
//! Téléchargement via `curl` (présent sur Windows 10+ et macOS) : pas de pile TLS embarquée.

use crate::app::BUSY;
use crate::config;
use crate::platform;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const REPO: &str = "NeyRoxWZ/traverse";
const CHECK_EVERY: Duration = Duration::from_secs(3600);
static RUNNING: AtomicBool = AtomicBool::new(false);

pub fn asset_name() -> &'static str {
    if cfg!(windows) {
        "Traverse-windows-x64.exe"
    } else {
        "Traverse-macos-arm64.zip"
    }
}

fn curl(args: &[&str]) -> Result<Vec<u8>, String> {
    let exe = if cfg!(windows) { "curl.exe" } else { "/usr/bin/curl" };
    let mut cmd = Command::new(exe);
    cmd.args(["-fsSL", "--max-time", "300", "-A", "traverse-updater"]).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().map_err(|e| format!("curl : {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        if err.contains("404") {
            return Err("aucune version publiée pour l'instant.".into());
        }
        if err.contains("resolve host") || err.contains("connect") {
            return Err("pas de connexion Internet.".into());
        }
        return Err("le serveur de mise à jour ne répond pas.".into());
    }
    Ok(out.stdout)
}

fn parse_version(v: &str) -> Option<(u32, u32, u32)> {
    let mut it = v.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u32>().ok());
    Some((it.next()??, it.next()??, it.next().flatten().unwrap_or(0)))
}

fn latest_tag() -> Result<String, String> {
    let body = curl(&[&format!("https://api.github.com/repos/{REPO}/releases/latest")])?;
    let s = String::from_utf8_lossy(&body);
    let i = s.find("\"tag_name\"").ok_or("réponse GitHub inattendue")?;
    let rest = &s[i + 10..];
    let start = rest.find('"').ok_or("tag illisible")? + 1;
    let end = rest[start..].find('"').ok_or("tag illisible")? + start;
    Ok(rest[start..end].to_string())
}

fn sha256_file(p: &Path) -> Result<String, String> {
    let data = std::fs::read(p).map_err(|e| e.to_string())?;
    Ok(Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect())
}

/// Vérifie et installe si une version plus récente existe. Renvoie un texte pour le menu.
pub fn check_and_install() -> Result<String, String> {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Ok("Recherche déjà en cours…".into());
    }
    let r = run();
    RUNNING.store(false, Ordering::SeqCst);
    r
}

fn run() -> Result<String, String> {
    let current = env!("CARGO_PKG_VERSION");
    let tag = latest_tag()?;
    let (Some(new), Some(cur)) = (parse_version(&tag), parse_version(current)) else {
        return Err(format!("version illisible « {tag} »"));
    };
    if new <= cur {
        return Ok(format!("À jour (v{current})"));
    }
    config::log(&format!("mise à jour {current} → {tag}"));

    let dir = config::dir().join("update");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file: PathBuf = dir.join(asset_name());
    let base = format!("https://github.com/{REPO}/releases/download/{tag}/{}", asset_name());
    if let Err(e) = curl(&["-o", file.to_str().ok_or("chemin invalide")?, &base]) {
        // Version publiée d'abord pour l'autre système (la nôtre arrive quelques minutes après).
        if e.starts_with("aucune version") {
            return Ok(format!("À jour (v{current})"));
        }
        return Err(e);
    }
    let expected = String::from_utf8_lossy(&curl(&[&format!("{base}.sha256")])?)
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if expected.len() != 64 || sha256_file(&file)? != expected {
        return Err("fichier téléchargé corrompu".into());
    }

    // On n'interrompt pas un pilotage en cours.
    while BUSY.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_secs(2));
    }
    platform::install_update(&file)?;
    Ok(format!("Installation de {tag}…"))
}

/// Vérification en arrière-plan : 20 s après le démarrage puis toutes les heures.
pub fn spawn_auto() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(20));
        loop {
            let text = match check_and_install() {
                Ok(t) => t,
                Err(e) => format!("Impossible : {e}"),
            };
            config::log(&format!("mise à jour : {text}"));
            crate::ctl::STATUS.lock().unwrap().update = text;
            std::thread::sleep(CHECK_EVERY);
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn versions() {
        assert!(super::parse_version("v0.3.0") > super::parse_version("0.2.9"));
        assert_eq!(super::parse_version("v1.2"), Some((1, 2, 0)));
    }
}
