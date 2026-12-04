//! Envoyer au téléphone : un petit serveur web sur le réseau local, le temps de scanner un
//! QR code. Le téléphone n'a rien à installer : il ouvre la page et télécharge (ou copie le
//! texte). Adresse secrète (jeton aléatoire), fermée au bout de 10 minutes.

use crate::config::{self, Config};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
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
    // L'appli du téléphone (si elle est ouverte) les propose aussi.
    *RECENT.lock().unwrap() = files.clone();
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

// ---------------------------------------------------------------- appli du téléphone

/// Port fixe de l'appli du téléphone (page ajoutée à l'écran d'accueil).
pub const APP_PORT: u16 = 24850;
static APP_ON: AtomicBool = AtomicBool::new(false);
static APP_STARTED: AtomicBool = AtomicBool::new(false);
/// Derniers fichiers envoyés au téléphone (proposés dans l'appli).
static RECENT: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
/// Taille maximale d'un texte envoyé par le téléphone.
const MAX_TEXT: usize = 1 << 20;

/// Jeton secret de l'adresse (gardé : la page reste valable sur l'écran d'accueil).
fn app_token() -> String {
    let f = config::dir().join("phone-app.txt");
    let t = std::fs::read_to_string(&f).unwrap_or_default().trim().to_string();
    if t.len() >= 24 && t.chars().all(|c| c.is_ascii_hexdigit()) {
        return t;
    }
    let raw: [u8; 12] = config::random_bytes();
    let t: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    let _ = std::fs::create_dir_all(config::dir());
    let _ = std::fs::write(&f, &t);
    t
}

/// Adresse de l'appli pour ce téléphone (à scanner une fois).
pub fn app_url() -> Option<String> {
    Some(format!("http://{}:{APP_PORT}/{}/", crate::net::local_ip()?, app_token()))
}

/// Ouvre ou ferme l'appli du téléphone (le serveur ne démarre qu'une fois).
pub fn set_app(on: bool) {
    APP_ON.store(on, Ordering::Relaxed);
    if !on || APP_STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let listener = match TcpListener::bind((Ipv4Addr::UNSPECIFIED, APP_PORT)) {
        Ok(l) => l,
        Err(e) => {
            config::log(&format!("appli du téléphone : port {APP_PORT} indisponible ({e})"));
            APP_STARTED.store(false, Ordering::Relaxed);
            return;
        }
    };
    config::log(&format!("appli du téléphone ouverte (port {APP_PORT})"));
    let token = app_token();
    let _ = std::thread::Builder::new().name("phone-app".into()).spawn(move || {
        for s in listener.incoming().flatten() {
            if !APP_ON.load(Ordering::Relaxed) {
                continue;
            }
            let token = token.clone();
            std::thread::spawn(move || {
                let _ = s.set_read_timeout(Some(Duration::from_secs(30)));
                app_request(s, &token);
            });
        }
    });
}

fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 3;
                        continue;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn respond(s: &mut TcpStream, status: &str, kind: &str, body: &[u8]) {
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body);
}

fn tell(msg: String) {
    crate::platform::run_on_main(move || crate::platform::notify(&msg));
}

fn app_request(mut s: TcpStream, token: &str) {
    let Ok(clone) = s.try_clone() else { return };
    let mut r = BufReader::new(clone);
    let mut line = String::new();
    if r.read_line(&mut line).is_err() {
        return;
    }
    let mut len = 0usize;
    let mut h = String::new();
    while r.read_line(&mut h).is_ok_and(|n| n > 2) {
        if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
            len = v.trim().parse().unwrap_or(0);
        }
        h.clear();
    }
    let mut parts = line.split_whitespace();
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let Some(rest) = target.strip_prefix(&format!("/{token}")) else {
        respond(&mut s, "404 Not Found", "text/plain", b"");
        return;
    };
    let (route, query) = rest.split_once('?').unwrap_or((rest, ""));
    match (method, route) {
        ("GET", "" | "/") => {
            let page = app_page(token);
            respond(&mut s, "200 OK", "text/html; charset=utf-8", page.as_bytes());
        }
        ("GET", "/manifest.json") => {
            let name = Config::load().name;
            let m = format!(
                "{{\"name\":\"Traverse · {n}\",\"short_name\":\"{n}\",\"start_url\":\"/{token}/\",\"display\":\"standalone\",\"background_color\":\"#f2f2f7\",\"theme_color\":\"#0a6cff\",\"icons\":[{{\"src\":\"icon.png\",\"sizes\":\"1024x1024\",\"type\":\"image/png\"}}]}}",
                n = json_escape(&name)
            );
            respond(&mut s, "200 OK", "application/manifest+json", m.as_bytes());
        }
        ("GET", "/icon.png") => respond(&mut s, "200 OK", "image/png", ICON),
        ("GET", "/clip") => {
            let text = match crate::platform::clipboard_read() {
                Some(crate::bulk::Clip::Text(t)) => t,
                _ => String::new(),
            };
            respond(&mut s, "200 OK", "text/plain; charset=utf-8", text.as_bytes());
        }
        ("GET", "/files") => {
            let list: Vec<String> = RECENT
                .lock()
                .unwrap()
                .iter()
                .map(|p| format!("\"{}\"", json_escape(&p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())))
                .collect();
            respond(&mut s, "200 OK", "application/json", format!("[{}]", list.join(",")).as_bytes());
        }
        ("GET", f) if f.starts_with("/f/") => {
            let file = f[3..].parse::<usize>().ok().and_then(|i| RECENT.lock().unwrap().get(i).cloned());
            match file {
                Some(p) => send_file(&mut s, &p),
                None => respond(&mut s, "404 Not Found", "text/plain", b""),
            }
        }
        ("POST", "/text") if len <= MAX_TEXT => {
            let mut body = vec![0u8; len];
            if r.read_exact(&mut body).is_err() {
                return;
            }
            let text = String::from_utf8_lossy(&body).into_owned();
            respond(&mut s, "200 OK", "text/plain", b"ok");
            if !text.trim().is_empty() {
                crate::platform::clipboard_write(&crate::bulk::Clip::Text(text));
                tell(crate::i18n::tr("Texte reçu du téléphone : il est dans le presse-papier.").to_string());
            }
        }
        ("POST", "/up") => {
            let raw = query.split('&').find_map(|kv| kv.strip_prefix("n=")).map(url_decode).unwrap_or_default();
            let name: String = std::path::Path::new(&raw.replace('\\', "/")).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let name = if name.is_empty() || name.starts_with('.') { "fichier".to_string() } else { name };
            let tmp = std::env::temp_dir().join(format!("traverse-phone-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&tmp);
            let part = tmp.join(&name);
            let ok = (|| -> std::io::Result<()> {
                let mut out = std::fs::File::create(&part)?;
                std::io::copy(&mut (&mut r).take(len as u64), &mut out)?;
                Ok(())
            })()
            .is_ok()
                && std::fs::metadata(&part).map(|m| m.len() as usize == len).unwrap_or(false);
            if !ok {
                let _ = std::fs::remove_file(&part);
                respond(&mut s, "500 Internal Server Error", "text/plain", b"");
                return;
            }
            let dest = crate::extras::move_into(&[part], &crate::bulk::downloads_dir());
            respond(&mut s, "200 OK", "text/plain", b"ok");
            config::log(&format!("reçu du téléphone : {name}"));
            crate::extras::stat("files", 1);
            tell(crate::i18n::trf("Reçu du téléphone : {}", &[&name]));
            let _ = dest;
        }
        _ => respond(&mut s, "404 Not Found", "text/plain", b""),
    }
}

const ICON: &[u8] = include_bytes!("../assets/app-mac-1024.png");

fn json_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"").replace(['\n', '\r'], " ")
}

fn send_file(s: &mut TcpStream, f: &std::path::Path) {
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
    let _ = std::io::copy(&mut src, s);
}

fn app_page(token: &str) -> String {
    let name = html_escape(&Config::load().name);
    let t = |k: &'static str| html_escape(crate::i18n::tr(k)).replace('\'', "&#39;");
    format!(
        r##"<!doctype html><html><head><meta charset=utf-8>
<meta name=viewport content="width=device-width,initial-scale=1,viewport-fit=cover">
<meta name=apple-mobile-web-app-capable content=yes><meta name=mobile-web-app-capable content=yes>
<meta name=apple-mobile-web-app-title content="{name}"><meta name=theme-color content="#0a6cff">
<link rel=manifest href="/{token}/manifest.json"><link rel=apple-touch-icon href="/{token}/icon.png">
<title>{name}</title>
<style>
body{{margin:0;font:16px -apple-system,system-ui,sans-serif;background:#f2f2f7;color:#1d1d1f;padding:calc(env(safe-area-inset-top) + 22px) 16px 30px}}
h1{{font-size:28px;margin:0}}p.sub{{color:#6e6e73;margin:2px 0 20px}}
.card{{background:#fff;border-radius:18px;padding:16px;margin-bottom:14px;box-shadow:0 1px 3px rgba(0,0,0,.06)}}
.card b{{display:block;margin-bottom:10px}}
button{{width:100%;background:#0a6cff;color:#fff;border:0;border-radius:14px;padding:14px;font:600 16px system-ui}}
button.alt{{background:#e5e5ea;color:#1d1d1f;margin-top:8px}}
textarea{{width:100%;box-sizing:border-box;min-height:90px;border:1px solid #d1d1d6;border-radius:12px;padding:10px;font:15px system-ui;margin-bottom:8px;background:transparent;color:inherit}}
.row{{font-size:14px;padding:8px 0;border-top:1px solid #e5e5ea;word-break:break-all}}
pre{{white-space:pre-wrap;word-break:break-word;font:14px ui-monospace,monospace;margin:10px 0 0;-webkit-user-select:text;user-select:text}}
a.file{{display:block;padding:12px 0;border-top:1px solid #e5e5ea;color:#0a6cff;text-decoration:none;word-break:break-all}}
#toast{{position:fixed;left:50%;bottom:30px;transform:translateX(-50%);background:#1d1d1f;color:#fff;padding:10px 18px;border-radius:99px;opacity:0;transition:.3s}}
@media(prefers-color-scheme:dark){{body{{background:#000;color:#f5f5f7}}.card{{background:#1c1c1e}}button.alt{{background:#2c2c2e;color:#f5f5f7}}.row,a.file{{border-color:#2c2c2e}}textarea{{border-color:#3a3a3c}}}}
</style></head><body>
<h1>{name}</h1><p class=sub>Traverse</p>
<div class=card><b>{send}</b><input type=file id=f multiple hidden><button onclick="f.click()">{pick}</button><div id=prog></div></div>
<div class=card><b>{text}</b><textarea id=t placeholder="{typehere}"></textarea><button onclick="sendText()">{sendtext}</button></div>
<div class=card><b>{from}</b><button class=alt onclick="getClip()">{clip}</button><pre id=clip></pre><div id=files></div></div>
<div id=toast></div>
<script>
const B=location.pathname.replace(/\/?$/,'/');
function toast(m){{toast_.textContent=m;toast_.style.opacity=1;setTimeout(()=>toast_.style.opacity=0,1600)}}
const toast_=document.getElementById('toast');
f.onchange=async()=>{{for(const x of f.files){{await up(x)}};f.value=''}};
function up(x){{return new Promise(ok=>{{const r=new XMLHttpRequest();r.open('POST',B+'up?n='+encodeURIComponent(x.name));
const row=document.createElement('div');row.className='row';row.textContent=x.name;prog.prepend(row);
r.upload.onprogress=e=>{{if(e.total)row.textContent=x.name+' — '+Math.round(e.loaded*100/e.total)+' %'}};
r.onload=()=>{{row.textContent=x.name+(r.status==200?' ✓':' ✗');ok()}};r.onerror=()=>{{row.textContent=x.name+' ✗';ok()}};r.send(x)}})}}
async function sendText(){{if(!t.value.trim())return;const r=await fetch(B+'text',{{method:'POST',body:t.value}});if(r.ok){{t.value='';toast('{sent}')}}}}
async function getClip(){{const x=await (await fetch(B+'clip')).text();clip.textContent=x||'—';try{{await navigator.clipboard.writeText(x);toast('{copied}')}}catch(e){{toast('{hold}')}}}}
async function list(){{try{{const l=await (await fetch(B+'files')).json();files.innerHTML=l.map((n,i)=>'<a class=file download href="'+B+'f/'+i+'">↓ '+n.replace(/[<&]/g,'')+'</a>').join('')}}catch(e){{}}}}
list();setInterval(list,4000);
</script></body></html>"##,
        send = t("Envoyer à l'ordinateur"),
        pick = t("Choisir des photos ou des fichiers"),
        text = t("Texte"),
        typehere = t("Écris ou colle ici…"),
        sendtext = t("Envoyer le texte"),
        from = t("Depuis l'ordinateur"),
        clip = t("Copier son presse-papier"),
        sent = t("Envoyé"),
        copied = t("Copié"),
        hold = t("Appuie longuement sur le texte pour le copier"),
    )
}

#[cfg(test)]
mod app_tests {
    fn get(path: &str) -> String {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            super::app_request(s, "abc123");
        });
        let mut c = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(c, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut out = String::new();
        let _ = c.read_to_string(&mut out);
        h.join().unwrap();
        out
    }

    #[test]
    fn app_pages() {
        assert!(get("/abc123/").contains("200 OK") && get("/abc123/").contains("manifest.json"));
        assert!(get("/abc123/manifest.json").contains("\"display\":\"standalone\""));
        assert!(get("/autre/").starts_with("HTTP/1.1 404"), "mauvais jeton refusé");
        assert!(get("/abc123/files").contains("[]") || get("/abc123/files").contains("["));
    }

    #[test]
    fn decodes_names() {
        assert_eq!(super::url_decode("Photo%20d%27%C3%A9t%C3%A9.jpg"), "Photo d'été.jpg");
        assert_eq!(super::url_decode("a%2"), "a%2");
    }
}
