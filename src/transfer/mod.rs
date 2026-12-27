//! Phone transfer over the local network: a tiny HTTP/1.1 server on plain
//! std::net threads, a private link with a random key, and a shelf of files
//! and notes that both sides can add to.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

pub const MAX_UPLOAD: u64 = 4 * 1024 * 1024 * 1024;
const MAX_NOTE: usize = 64 * 1024;
const MAX_CONNECTIONS: usize = 12;
static PAGE: &str = include_str!("page.html");

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub size: u64,
    /// Where the bytes live on this PC (absent for notes).
    pub path: Option<PathBuf>,
    pub note: Option<String>,
    pub from_phone: bool,
    pub at: u64,
}

#[derive(Debug, Clone)]
pub enum Event {
    PhoneSeen,
    #[allow(dead_code)]
    Received { name: String, size: u64, path: PathBuf },
    Note { text: String },
    Changed,
}

pub fn random_key(bytes: usize) -> String {
    let mut out = String::new();
    while out.len() < bytes * 2 {
        let mut h = RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        h.write_usize(out.len());
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out.truncate(bytes * 2);
    out
}

pub fn qr_matrix(text: &str) -> Vec<Vec<bool>> {
    use qrcodegen::{QrCode, QrCodeEcc};
    match QrCode::encode_text(text, QrCodeEcc::Medium) {
        Ok(q) => {
            let n = q.size();
            (0..n).map(|y| (0..n).map(|x| q.get_module(x, y)).collect()).collect()
        }
        Err(_) => Vec::new(),
    }
}

pub fn qr_svg(text: &str) -> String {
    let m = qr_matrix(text);
    let n = m.len() + 4;
    let mut path = String::new();
    for (y, row) in m.iter().enumerate() {
        for (x, on) in row.iter().enumerate() {
            if *on {
                path.push_str(&format!("M{} {}h1v1h-1z", x + 2, y + 2));
            }
        }
    }
    format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {n} {n}" shape-rendering="crispEdges"><rect width="{n}" height="{n}" fill="#fff"/><path d="{path}" fill="#0c0e10"/></svg>"##)
}

/// The LAN address phones should use. Opening a UDP socket toward a public
/// address picks the right interface without sending anything.
pub fn lan_ip() -> Ipv4Addr {
    let probe = || -> Option<Ipv4Addr> {
        let s = UdpSocket::bind("0.0.0.0:0").ok()?;
        s.connect("192.0.2.1:9").ok()?;
        match s.local_addr().ok()? {
            SocketAddr::V4(a) if !a.ip().is_loopback() && !a.ip().is_unspecified() => Some(*a.ip()),
            _ => None,
        }
    };
    probe().unwrap_or(Ipv4Addr::LOCALHOST)
}

pub struct Shelf {
    dir: PathBuf,
    pub items: Vec<Item>,
}

impl Shelf {
    pub fn load(data: &Path) -> Self {
        let dir = data.join("transfer");
        let items = std::fs::read(dir.join("shelf.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<Item>>(&b).ok())
            .unwrap_or_default()
            .into_iter()
            .filter(|i| i.note.is_some() || i.path.as_ref().is_some_and(|p| p.is_file()))
            .collect();
        Self { dir, items }
    }

    fn save(&self) {
        if let Ok(b) = serde_json::to_vec(&self.items) {
            let _ = crate::config::write_atomic(&self.dir.join("shelf.json"), &b);
        }
    }

    pub fn add_file(&mut self, path: &Path, from_phone: bool) -> Option<Item> {
        let meta = std::fs::metadata(path).ok()?;
        if !meta.is_file() {
            return None;
        }
        let item = Item {
            id: random_key(8),
            name: path.file_name()?.to_string_lossy().into_owned(),
            size: meta.len(),
            path: Some(path.to_path_buf()),
            note: None,
            from_phone,
            at: crate::pulse::now(),
        };
        self.items.insert(0, item.clone());
        self.items.truncate(200);
        self.save();
        Some(item)
    }

    pub fn add_note(&mut self, text: &str, from_phone: bool) -> Item {
        let first = text.lines().next().unwrap_or("").chars().take(60).collect::<String>();
        let item = Item {
            id: random_key(8),
            name: if first.is_empty() { "Note".into() } else { first },
            size: text.len() as u64,
            path: None,
            note: Some(text.chars().take(MAX_NOTE).collect()),
            from_phone,
            at: crate::pulse::now(),
        };
        self.items.insert(0, item.clone());
        self.save();
        item
    }

    /// Removes an entry. Files received from the phone go to the
    /// Recycle Bin too; files shared from the PC are only unlisted.
    pub fn remove(&mut self, id: &str) -> bool {
        let Some(pos) = self.items.iter().position(|i| i.id == id) else { return false };
        let it = self.items.remove(pos);
        if it.from_phone {
            if let Some(p) = &it.path {
                if p.starts_with(self.dir.join("received")) {
                    #[cfg(windows)]
                    crate::platform::util::recycle(p);
                }
            }
        }
        self.save();
        true
    }

    pub fn received_dir(&self) -> PathBuf {
        self.dir.join("received")
    }
}

/// Makes a phone-supplied name safe to use as a file name.
pub fn safe_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    let base = if trimmed.is_empty() { "file".to_string() } else { trimmed.chars().take(120).collect() };
    let upper = base.to_ascii_uppercase();
    let stem = upper.split('.').next().unwrap_or("");
    if matches!(stem, "CON" | "PRN" | "AUX" | "NUL" | "COM1" | "COM2" | "COM3" | "LPT1" | "LPT2") {
        format!("_{base}")
    } else {
        base
    }
}

fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    for n in 2..1000 {
        let c = dir.join(format!("{stem} ({n}){ext}"));
        if !c.exists() {
            return c;
        }
    }
    dir.join(format!("{stem}-{}{ext}", random_key(4)))
}

pub struct Server {
    pub port: u16,
    pub key: String,
    pub ip: Ipv4Addr,
    stop: Arc<AtomicBool>,
}

impl Server {
    pub fn url(&self) -> String {
        format!("http://{}:{}/p/{}/", self.ip, self.port, self.key)
    }

    pub fn start(shelf: Arc<Mutex<Shelf>>, on_event: Arc<dyn Fn(Event) + Send + Sync>) -> std::io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        let port = listener.local_addr()?.port();
        let key = random_key(12);
        let stop = Arc::new(AtomicBool::new(false));
        let active = Arc::new(AtomicUsize::new(0));
        let (k, st) = (key.clone(), stop.clone());
        std::thread::Builder::new().name("wisp-transfer".into()).spawn(move || {
            for conn in listener.incoming() {
                if st.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(stream) = conn else { continue };
                if active.load(Ordering::Relaxed) >= MAX_CONNECTIONS {
                    let _ = respond(&stream, 503, "text/plain", b"Busy");
                    continue;
                }
                active.fetch_add(1, Ordering::Relaxed);
                let (k, sh, ev, act, st2) = (k.clone(), shelf.clone(), on_event.clone(), active.clone(), st.clone());
                let _ = std::thread::Builder::new().stack_size(128 * 1024).spawn(move || {
                    if !st2.load(Ordering::Relaxed) {
                        let _ = handle(stream, &k, &sh, &*ev);
                    }
                    act.fetch_sub(1, Ordering::Relaxed);
                });
            }
        })?;
        Ok(Self { port, key, ip: lan_ip(), stop })
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wake the accept loop so it sees the flag.
        let _ = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, self.port)), Duration::from_millis(200));
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Request {
    method: String,
    path: String,
    query: String,
    headers: Vec<(String, String)>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
    fn param(&self, name: &str) -> Option<String> {
        self.query.split('&').find_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            (k == name).then(|| percent_decode(v))
        })
    }
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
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

fn read_request(r: &mut BufReader<&TcpStream>) -> Option<Request> {
    let mut line = String::new();
    r.by_ref().take(8192).read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let mut headers = Vec::new();
    let mut total = 0;
    loop {
        let mut h = String::new();
        let n = r.by_ref().take(8192).read_line(&mut h).ok()?;
        total += n;
        if n == 0 || total > 32 * 1024 || headers.len() > 64 {
            return None;
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target, String::new()),
    };
    Some(Request { method, path, query, headers })
}

fn respond(mut s: &TcpStream, code: u16, ctype: &str, body: &[u8]) -> std::io::Result<()> {
    let reason = match code {
        200 => "OK",
        201 => "Created",
        206 => "Partial Content",
        400 => "Bad Request",
        404 => "Not Found",
        413 => "Payload Too Large",
        416 => "Range Not Satisfiable",
        503 => "Service Unavailable",
        _ => "Error",
    };
    write!(
        s,
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    s.write_all(body)
}

fn json_resp(s: &TcpStream, code: u16, v: serde_json::Value) -> std::io::Result<()> {
    respond(s, code, "application/json", v.to_string().as_bytes())
}

fn items_json(shelf: &Shelf) -> serde_json::Value {
    json!({ "items": shelf.items.iter().map(|i| json!({
        "id": i.id, "name": i.name, "size": i.size, "note": i.note, "fromPhone": i.from_phone, "at": i.at
    })).collect::<Vec<_>>() })
}

fn handle(stream: TcpStream, key: &str, shelf: &Mutex<Shelf>, ev: &(dyn Fn(Event) + Send + Sync)) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    stream.set_write_timeout(Some(Duration::from_secs(60)))?;
    let mut reader = BufReader::with_capacity(64 * 1024, &stream);
    let Some(req) = read_request(&mut reader) else { return respond(&stream, 400, "text/plain", b"Bad request") };
    let prefix = format!("/p/{key}/");
    let Some(route) = req.path.strip_prefix(&prefix) else {
        // Unknown or old links get nothing that hints at the right one.
        return respond(&stream, 404, "text/plain", b"This link is no longer active.");
    };
    match (req.method.as_str(), route) {
        ("GET", "") => {
            ev(Event::PhoneSeen);
            respond(&stream, 200, "text/html; charset=utf-8", PAGE.as_bytes())
        }
        ("GET", "api/items") => {
            let v = items_json(&shelf.lock().unwrap_or_else(|e| e.into_inner()));
            json_resp(&stream, 200, v)
        }
        ("POST", "api/note") => {
            let len: usize = req.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
            if len == 0 || len > MAX_NOTE {
                return json_resp(&stream, 413, json!({"error": "Note is empty or too long"}));
            }
            let mut body = vec![0u8; len];
            reader.read_exact(&mut body)?;
            let text = String::from_utf8_lossy(&body).trim().to_string();
            if text.is_empty() {
                return json_resp(&stream, 400, json!({"error": "Empty note"}));
            }
            shelf.lock().unwrap_or_else(|e| e.into_inner()).add_note(&text, true);
            ev(Event::Note { text });
            json_resp(&stream, 201, json!({"ok": true}))
        }
        ("POST", "api/upload") => {
            let name = safe_name(&req.param("name").unwrap_or_default());
            let len: u64 = req.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
            if len > MAX_UPLOAD {
                return json_resp(&stream, 413, json!({"error": "Files up to 4 GB"}));
            }
            let dir = shelf.lock().unwrap_or_else(|e| e.into_inner()).received_dir();
            std::fs::create_dir_all(&dir)?;
            let target = unique_path(&dir, &name);
            let part = target.with_extension("wisp-part");
            let result = (|| -> std::io::Result<u64> {
                let mut f = std::io::BufWriter::with_capacity(256 * 1024, std::fs::File::create(&part)?);
                let n = std::io::copy(&mut reader.by_ref().take(len), &mut f)?;
                f.flush()?;
                Ok(n)
            })();
            match result {
                Ok(n) if n == len => {
                    std::fs::rename(&part, &target)?;
                    shelf.lock().unwrap_or_else(|e| e.into_inner()).add_file(&target, true);
                    ev(Event::Received { name: name.clone(), size: n, path: target });
                    json_resp(&stream, 201, json!({"ok": true, "name": name}))
                }
                _ => {
                    let _ = std::fs::remove_file(&part);
                    json_resp(&stream, 400, json!({"error": "Upload interrupted"}))
                }
            }
        }
        ("DELETE", r) if r.starts_with("api/item/") => {
            let ok = shelf.lock().unwrap_or_else(|e| e.into_inner()).remove(&r[9..]);
            ev(Event::Changed);
            json_resp(&stream, if ok { 200 } else { 404 }, json!({"ok": ok}))
        }
        ("GET", "qr.svg") => respond(&stream, 200, "image/svg+xml", qr_svg(&format!("http://{}{}", req.header("Host").unwrap_or(""), prefix)).as_bytes()),
        ("GET", r) if r.starts_with("api/file/") => {
            let id = &r[9..];
            let item = shelf.lock().unwrap_or_else(|e| e.into_inner()).items.iter().find(|i| i.id == id).cloned();
            let Some(item) = item else { return respond(&stream, 404, "text/plain", b"Gone") };
            if let Some(note) = item.note {
                return respond(&stream, 200, "text/plain; charset=utf-8", note.as_bytes());
            }
            let Some(path) = item.path else { return respond(&stream, 404, "text/plain", b"Gone") };
            serve_file(&stream, &path, &item.name, req.header("Range"))
        }
        _ => respond(&stream, 404, "text/plain", b"Not found"),
    }
}

/// Parses `bytes=a-b`, `bytes=a-` and `bytes=-n` into an inclusive range.
pub fn parse_range(h: &str, len: u64) -> Option<(u64, u64)> {
    let spec = h.strip_prefix("bytes=")?.split(',').next()?.trim();
    let (a, b) = spec.split_once('-')?;
    let (start, end) = match (a.trim(), b.trim()) {
        ("", n) => {
            let n: u64 = n.parse().ok()?;
            (len.saturating_sub(n), len.checked_sub(1)?)
        }
        (s, "") => (s.parse().ok()?, len.checked_sub(1)?),
        (s, e) => (s.parse().ok()?, e.parse::<u64>().ok()?.min(len.checked_sub(1)?)),
    };
    (start <= end && end < len).then_some((start, end))
}

fn mime(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "pdf" => "application/pdf",
        "txt" => "text/plain; charset=utf-8",
        "apk" => "application/vnd.android.package-archive",
        _ => "application/octet-stream",
    }
}

fn serve_file(mut s: &TcpStream, path: &Path, name: &str, range: Option<&str>) -> std::io::Result<()> {
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let (start, end, code) = match range.map(|r| parse_range(r, len)) {
        Some(Some((a, b))) => (a, b, 206),
        Some(None) => {
            write!(s, "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{len}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
            return Ok(());
        }
        None => (0, len.saturating_sub(1), 200),
    };
    let count = if len == 0 { 0 } else { end - start + 1 };
    let ascii: String = name.chars().map(|c| if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' { c } else { '_' }).collect();
    let utf8 = crate::lyrics::percent_encode(name);
    write!(
        s,
        "HTTP/1.1 {code} {}\r\nContent-Type: {}\r\nContent-Length: {count}\r\nAccept-Ranges: bytes\r\n{}Content-Disposition: attachment; filename=\"{ascii}\"; filename*=UTF-8''{utf8}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        if code == 206 { "Partial Content" } else { "OK" },
        mime(name),
        if code == 206 { format!("Content-Range: bytes {start}-{end}/{len}\r\n") } else { String::new() },
    )?;
    use std::io::Seek;
    f.seek(std::io::SeekFrom::Start(start))?;
    std::io::copy(&mut f.take(count), &mut s)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn http(port: u16, raw: &[u8]) -> (u16, Vec<(String, String)>, Vec<u8>) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(raw).unwrap();
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).unwrap();
        let split = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&buf[..split]).to_string();
        let mut lines = head.lines();
        let code = lines.next().unwrap().split_whitespace().nth(1).unwrap().parse().unwrap();
        let headers = lines.filter_map(|l| l.split_once(':').map(|(a, b)| (a.to_string(), b.trim().to_string()))).collect();
        (code, headers, buf[split + 4..].to_vec())
    }

    #[test]
    fn end_to_end() {
        let d = std::env::temp_dir().join(format!("wisp-tr-{}", random_key(4)));
        std::fs::create_dir_all(&d).unwrap();
        let shelf = Arc::new(Mutex::new(Shelf::load(&d)));
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev2 = events.clone();
        let srv = Server::start(shelf.clone(), Arc::new(move |e| ev2.lock().unwrap().push(format!("{e:?}")))).unwrap();
        let k = srv.key.clone();
        let p = srv.port;
        assert_eq!(http(p, b"GET /p/wrong/ HTTP/1.1\r\n\r\n").0, 404);
        let (code, _, body) = http(p, format!("GET /p/{k}/ HTTP/1.1\r\n\r\n").as_bytes());
        assert_eq!(code, 200);
        assert!(String::from_utf8_lossy(&body).contains("Wisp"));
        let payload = b"hello from the phone";
        let up = format!("POST /p/{k}/api/upload?name=..%2F..%2Fevil%3F.txt HTTP/1.1\r\nContent-Length: {}\r\n\r\n", payload.len());
        let mut raw = up.into_bytes();
        raw.extend_from_slice(payload);
        let (code, _, body) = http(p, &raw);
        assert_eq!(code, 201, "{}", String::from_utf8_lossy(&body));
        let saved = shelf.lock().unwrap().items[0].clone();
        assert!(saved.path.as_ref().unwrap().starts_with(d.join("transfer").join("received")));
        assert!(!saved.name.contains('/') && !saved.name.contains('?'));
        let note = "Guest Wi-Fi: harbor-2026";
        let mut raw = format!("POST /p/{k}/api/note HTTP/1.1\r\nContent-Length: {}\r\n\r\n", note.len()).into_bytes();
        raw.extend_from_slice(note.as_bytes());
        assert_eq!(http(p, &raw).0, 201);
        let (_, _, body) = http(p, format!("GET /p/{k}/api/items HTTP/1.1\r\n\r\n").as_bytes());
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["items"].as_array().unwrap().len(), 2);
        let (code, h, body) = http(p, format!("GET /p/{k}/api/file/{} HTTP/1.1\r\nRange: bytes=6-9\r\n\r\n", saved.id).as_bytes());
        assert_eq!(code, 206);
        assert_eq!(body, b"from");
        assert!(h.iter().any(|(k, v)| k == "Content-Range" && v == "bytes 6-9/20"));
        assert_eq!(http(p, format!("DELETE /p/{k}/api/item/{} HTTP/1.1\r\n\r\n", saved.id).as_bytes()).0, 200);
        assert!(!saved.path.unwrap().exists(), "phone uploads are deleted with their entry");
        let ev = events.lock().unwrap().clone();
        assert!(ev.iter().any(|e| e.starts_with("Received")) && ev.iter().any(|e| e.starts_with("Note")));
        srv.stop();
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn helpers() {
        assert_eq!(parse_range("bytes=0-0", 10), Some((0, 0)));
        assert_eq!(parse_range("bytes=5-", 10), Some((5, 9)));
        assert_eq!(parse_range("bytes=-3", 10), Some((7, 9)));
        assert_eq!(parse_range("bytes=9-20", 10), Some((9, 9)));
        assert_eq!(parse_range("bytes=11-", 10), None);
        assert_eq!(safe_name("../a/b:c?.txt"), ".._a_b_c_.txt".trim_matches('.'));
        assert_eq!(safe_name("CON.txt"), "_CON.txt");
        assert_eq!(safe_name("  "), "file");
        assert_eq!(percent_decode("a%20b+c%2"), "a b c%2");
        assert!(qr_matrix("http://x/").len() >= 21);
        assert!(qr_svg("hi").starts_with("<svg"));
        assert_eq!(random_key(12).len(), 24);
        assert_ne!(random_key(8), random_key(8));
    }
}
