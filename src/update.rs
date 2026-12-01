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

/// Tous les `"tag_name": "…"` d'une réponse de l'API GitHub.
fn tags(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(i) = rest.find("\"tag_name\"") {
        rest = &rest[i + 10..];
        let Some(a) = rest.find('"') else { break };
        let Some(b) = rest[a + 1..].find('"') else { break };
        out.push(rest[a + 1..a + 1 + b].to_string());
        rest = &rest[a + 1 + b..];
    }
    out
}

/// Dernière version publiée : la stable, ou la plus récente tout court en canal expérimental.
fn latest_tag() -> Result<String, String> {
    // Réglage « beta » relu à chaque fois : il peut changer depuis les réglages.
    let url = if config::Config::load().beta {
        format!("https://api.github.com/repos/{REPO}/releases?per_page=15")
    } else {
        format!("https://api.github.com/repos/{REPO}/releases/latest")
    };
    let body = curl(&[&url])?;
    tags(&String::from_utf8_lossy(&body))
        .into_iter()
        .filter(|t| parse_version(t).is_some())
        .max_by_key(|t| parse_version(t))
        .ok_or_else(|| "réponse GitHub inattendue".into())
}

fn sha256_file(p: &Path) -> Result<String, String> {
    let data = std::fs::read(p).map_err(|e| e.to_string())?;
    Ok(Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect())
}

/// Une version plus récente existe-t-elle ? Renvoie son tag.
pub fn check() -> Result<Option<String>, String> {
    let current = env!("CARGO_PKG_VERSION");
    let tag = latest_tag()?;
    let (Some(new), Some(cur)) = (parse_version(&tag), parse_version(current)) else {
        return Err(format!("version illisible « {tag} »"));
    };
    Ok((new > cur).then_some(tag))
}

/// Télécharge, vérifie et installe `tag`, puis relance Traverse.
pub fn install(tag: &str) -> Result<(), String> {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Err("installation déjà en cours".into());
    }
    let r = download_and_install(tag);
    RUNNING.store(false, Ordering::SeqCst);
    r
}

fn download_and_install(tag: &str) -> Result<(), String> {
    config::log(&format!("mise à jour {} → {tag}", env!("CARGO_PKG_VERSION")));
    let dir = config::dir().join("update");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file: PathBuf = dir.join(asset_name());
    let base = format!("https://github.com/{REPO}/releases/download/{tag}/{}", asset_name());
    if let Err(e) = curl(&["-o", file.to_str().ok_or("chemin invalide")?, &base]) {
        // Version publiée d'abord pour l'autre système (la nôtre arrive quelques minutes après).
        if e.starts_with("aucune version") {
            return Err("cette version n'est pas encore prête pour ce système, réessaie dans quelques minutes.".into());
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
    platform::install_update(&file)
}

/// Vérification en arrière-plan : 20 s après le démarrage puis toutes les heures.
/// Une version trouvée est proposée (une fois par version), jamais installée sans accord.
pub fn spawn_auto() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(20));
        loop {
            crate::app::check_update(true);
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
        let body = r#"[{"tag_name": "v0.6.8", "x": 1}, {"tag_name":"v0.6.10"}, {"tag_name": "v0.6.9"}]"#;
        assert_eq!(super::tags(body), ["v0.6.8", "v0.6.10", "v0.6.9"]);
    }
}
