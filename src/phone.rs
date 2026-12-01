//! Envoyer au téléphone : un petit serveur web sur le réseau local, le temps de scanner un
//! QR code. Le téléphone n'a rien à installer : il ouvre la page et télécharge (ou copie le
//! texte). Adresse secrète (jeton aléatoire), fermée au bout de 10 minutes.

use crate::config;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const OPEN_FOR: Duration = Duration::from_secs(600);

/// Met à disposition ces fichiers et ce texte ; renvoie l'adresse à scanner.
pub fn share(files: Vec<PathBuf>, text: Option<String>) -> Option<String> {
    let files: Vec<PathBuf> = files.into_iter().filter(|p| p.is_file()).collect();
    if files.is_empty() && text.as_deref().is_none_or(|t| t.trim().is_empty()) {
        return None;
    }
    let ip = crate::net::local_ip()?;
    let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    let port = listener.local_addr().ok()?.port();
    let mut raw = [0u8; 12];
    getrandom::fill(&mut raw).ok()?;
    let token: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    let url = format!("http://{ip}:{port}/{token}");
    config::log(&format!("envoi au téléphone : {} fichier(s), port {port}", files.len()));
    let _ = listener.set_nonblocking(true);
    std::thread::Builder::new()
        .name("phone".into())
        .spawn(move || {
            let until = Instant::now() + OPEN_FOR;
            while Instant::now() < until {
                match listener.accept() {
                    Ok((s, _)) => {
                        let (files, text, token) = (files.clone(), text.clone(), token.clone());
                        std::thread::spawn(move || {
                            let _ = s.set_nonblocking(false);
                            let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
                            serve(s, &token, &files, text.as_deref());
                        });
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(150)),
                }
            }
            config::log("envoi au téléphone : terminé");
        })
        .ok()?;
    Some(url)
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn human(b: u64) -> String {
    match b {
        b if b >= 1 << 30 => format!("{:.1} Go", b as f64 / (1u64 << 30) as f64),
        b if b >= 1 << 20 => format!("{:.1} Mo", b as f64 / (1u64 << 20) as f64),
        b => format!("{} Ko", (b >> 10).max(1)),
    }
}

fn serve(mut s: TcpStream, token: &str, files: &[PathBuf], text: Option<&str>) {
    let mut line = String::new();
    {
        let mut r = BufReader::new(&mut s);
        if r.read_line(&mut line).is_err() {
            return;
        }
        // On lit (et ignore) les en-têtes jusqu'à la ligne vide.
        let mut h = String::new();
        while r.read_line(&mut h).is_ok_and(|n| n > 2) {
            h.clear();
        }
    }
    let path = line.split_whitespace().nth(1).unwrap_or("");
    let base = format!("/{token}");
    if path == base || path == format!("{base}/") {
        let mut body = String::new();
        if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
            body.push_str(&format!(
                "<div class=card><pre id=t>{}</pre><button onclick=\"navigator.clipboard.writeText(document.getElementById('t').innerText).then(()=>this.textContent='{}')\">{}</button></div>",
                html_escape(t),
                html_escape(crate::i18n::tr("Copié")),
                html_escape(crate::i18n::tr("Copier le texte"))
            ));
        }
        for (i, f) in files.iter().enumerate() {
            let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let size = std::fs::metadata(f).map(|m| m.len()).unwrap_or(0);
            body.push_str(&format!(
                "<a class=file href=\"{base}/f/{i}\" download><span>{}</span><small>{}</small></a>",
                html_escape(&name),
                human(size)
            ));
        }
        let page = format!(
            "<!doctype html><html><head><meta charset=utf-8><meta name=viewport content=\"width=device-width,initial-scale=1\"><title>Traverse</title>\
             <style>body{{margin:0;font:16px -apple-system,system-ui,sans-serif;background:#f2f2f7;color:#1d1d1f;padding:28px 18px}}\
             h1{{font-size:26px;margin:0 0 4px}}p{{color:#6e6e73;margin:0 0 22px}}.card,.file{{display:block;background:#fff;border-radius:18px;padding:16px 18px;margin-bottom:12px;box-shadow:0 1px 3px rgba(0,0,0,.06);text-decoration:none;color:inherit}}\
             .file span{{display:block;font-weight:600;word-break:break-all}}.file small{{color:#6e6e73}}.file{{position:relative;padding-right:60px}}.file:after{{content:'↓';position:absolute;right:20px;top:50%;transform:translateY(-50%);font-size:22px;color:#0a6cff}}\
             pre{{white-space:pre-wrap;word-break:break-word;font:15px ui-monospace,monospace;margin:0 0 12px}}button{{background:#0a6cff;color:#fff;border:0;border-radius:99px;padding:10px 18px;font:600 15px system-ui}}\
             @media(prefers-color-scheme:dark){{body{{background:#000;color:#f5f5f7}}.card,.file{{background:#1c1c1e}}}}</style></head>\
             <body><h1>Traverse</h1><p>{}</p>{body}</body></html>",
            html_escape(crate::i18n::tr("Envoyé depuis ton ordinateur."))
        );
        let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
        return;
    }
    let file = path.strip_prefix(&format!("{base}/f/")).and_then(|i| i.parse::<usize>().ok()).and_then(|i| files.get(i));
    let Some(f) = file else {
        let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    };
    let Ok(mut src) = std::fs::File::open(f) else { return };
    let size = src.metadata().map(|m| m.len()).unwrap_or(0);
    let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "fichier".into());
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {size}\r\nContent-Disposition: attachment; filename*=UTF-8''{}\r\nConnection: close\r\n\r\n",
        url_encode(&name)
    );
    if s.write_all(head.as_bytes()).is_err() {
        return;
    }
    let mut buf = vec![0u8; 64 * 1024];
    while let Ok(n) = src.read(&mut buf) {
        if n == 0 || s.write_all(&buf[..n]).is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_page_and_file() {
        let dir = std::env::temp_dir().join(format!("traverse-phone-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("photo vacances.txt");
        std::fs::write(&f, b"bonjour").unwrap();
        let url = share(vec![f], Some("salut <b>".into())).expect("adresse");
        let rest = url.strip_prefix("http://").unwrap();
        let (host, path) = rest.split_once('/').unwrap();
        let get = |p: &str| {
            let mut c = TcpStream::connect(host).unwrap();
            write!(c, "GET {p} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let mut out = String::new();
            c.read_to_string(&mut out).unwrap();
            out
        };
        let page = get(&format!("/{path}"));
        assert!(page.contains("200 OK") && page.contains("salut &lt;b&gt;") && page.contains("photo vacances.txt"));
        let file = get(&format!("/{path}/f/0"));
        assert!(file.ends_with("bonjour") && file.contains("photo%20vacances.txt"));
        assert!(get("/mauvais-jeton").contains("404"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
