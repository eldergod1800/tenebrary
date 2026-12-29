//! Receives web clips from the browser extension (`apps/clipper`).
//!
//! A small HTTP listener on 127.0.0.1, off until the user turns it on. HTTP,
//! because a sandboxed (Flatpak) browser can't start a native helper. What it
//! allows is deliberately little: a clip can be *added*; nothing in the vault
//! can be read, listed or changed through it.
//!
//! * Every request needs the pairing code (160 random bits). Only its hash
//!   is kept here.
//! * Websites can't use it: requests with a web page's `Origin`, or a `Host`
//!   other than this address (DNS rebinding), are refused, and no CORS
//!   header is ever sent, so a browser won't even send them the real request.
//! * The code is checked before the body is read; sizes, times and the number
//!   of connections are limited. The clip itself is checked by
//!   [`pim_core::clip`].

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use pim_core::clip::{self, Clip, Ready};
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const PORT: u16 = 47831;
const MAX_HEAD: usize = 16 * 1024;
const MAX_BODY: usize = 48 * 1024 * 1024;
const MAX_CONNECTIONS: usize = 4;

/// What happened to a clip.
pub enum Outcome {
    Saved,
    /// Sent twice; the first one was saved.
    Already,
    /// The vault is locked: kept in memory and saved after unlocking.
    Waiting,
    Failed(String),
}

/// The app's side: called on a connection's thread.
pub trait Receiver: Send + Sync + 'static {
    fn locked(&self) -> bool;
    fn receive(&self, clip: Ready) -> Outcome;
}

// ───────────────────────── settings ─────────────────────────

/// Kept outside the vault, because a clip may arrive while it's locked.
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Settings {
    pub enabled: bool,
    /// BLAKE3 of the pairing code, hex.
    pub code_hash: String,
}

impl Settings {
    /// None without a home folder: a shared one like /tmp could hold
    /// settings somebody else put there.
    pub fn file() -> Option<PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .filter(|p| p.is_absolute())?;
        Some(base.join("tenebrary").join("clipper.json"))
    }

    pub fn load(file: &Path) -> Settings {
        std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        pim_core::store::write_private(file, &serde_json::to_vec(self)?).map_err(std::io::Error::other)
    }

    /// A new pairing code ("XXXXX-…", 8 groups); the old one stops working.
    pub fn new_code(&mut self) -> String {
        const LETTERS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
        let random = pim_core::crypto::Key::random();
        let chars: Vec<u8> = random.as_bytes().iter().map(|b| LETTERS[(b % 32) as usize]).collect();
        let code = chars.chunks(4).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("-");
        self.code_hash = hash(&code).to_hex().to_string();
        code
    }
}

/// Forgiving about case, spaces and dashes.
fn hash(code: &str) -> blake3::Hash {
    let c: String = code.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect();
    blake3::hash(c.as_bytes())
}

// ───────────────────────── listener ─────────────────────────

/// Listens until dropped.
pub struct Listener {
    port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    #[cfg(test)]
    shared: Arc<Shared>,
}

struct Shared {
    port: u16,
    code: blake3::Hash,
    app: Arc<dyn Receiver>,
    open: AtomicUsize,
}

impl Listener {
    /// `port` 0 picks a free one (tests).
    pub fn start(port: u16, code_hash: &str, app: Arc<dyn Receiver>) -> std::io::Result<Listener> {
        let code = blake3::Hash::from_hex(code_hash).map_err(|_| std::io::Error::other("no pairing code yet"))?;
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        let port = socket.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Shared { port, code, app, open: AtomicUsize::new(0) });
        let stopped = stop.clone();
        #[cfg(test)]
        let seen = shared.clone();
        let thread = std::thread::Builder::new().name("clipper".into()).spawn(move || {
            for conn in socket.incoming() {
                if stopped.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(conn) = conn else {
                    std::thread::sleep(Duration::from_millis(200));
                    continue;
                };
                if shared.open.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                    shared.open.fetch_sub(1, Ordering::SeqCst);
                    continue; // closes it
                }
                let s = shared.clone();
                let started = std::thread::Builder::new().name("clip".into()).stack_size(16 * 1024 * 1024).spawn(move || {
                    let _open = Open(&s);
                    serve(&s, conn);
                });
                if started.is_err() {
                    shared.open.fetch_sub(1, Ordering::SeqCst);
                }
            }
        })?;
        Ok(Listener {
            port,
            stop,
            thread: Some(thread),
            #[cfg(test)]
            shared: seen,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // wake it up; if that fails it stops at the next connection
        if TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, self.port).into(), Duration::from_secs(1)).is_ok() {
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }
}

/// Counts the connection out, also when its thread panics.
struct Open<'a>(&'a Shared);
impl Drop for Open<'_> {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::SeqCst);
    }
}

fn answer(conn: &mut TcpStream, status: u16, body: serde_json::Value) {
    let body = body.to_string();
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Content Too Large",
        422 => "Unprocessable Content",
        _ => "Bad Request",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = conn.write_all(head.as_bytes()).and_then(|()| conn.write_all(body.as_bytes()));
}

/// Fills `buf` further; false at the end, on an error or when time is up.
fn more(conn: &mut TcpStream, buf: &mut Vec<u8>, until: Instant) -> bool {
    let Some(left) = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else { return false };
    let mut chunk = [0u8; 64 * 1024];
    if conn.set_read_timeout(Some(left)).is_err() {
        return false;
    }
    match conn.read(&mut chunk) {
        Ok(n) if n > 0 => {
            buf.extend_from_slice(&chunk[..n]);
            true
        }
        _ => false,
    }
}

struct Head {
    get: bool,
    path: String,
    host: String,
    origin: Option<String>,
    code: String,
    length: usize,
    odd: bool,
    end: usize,
}

fn read_head(conn: &mut TcpStream, buf: &mut Vec<u8>) -> Option<Head> {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let mut headers = [httparse::EMPTY_HEADER; 64];
        let mut req = httparse::Request::new(&mut headers);
        match req.parse(buf) {
            Ok(httparse::Status::Complete(end)) => {
                let all = |name: &str| -> Vec<String> {
                    req.headers.iter().filter(|h| h.name.eq_ignore_ascii_case(name)).map(|h| String::from_utf8_lossy(h.value).trim().to_string()).collect()
                };
                let one = |name: &str| all(name).into_iter().next();
                let method = req.method.unwrap_or("");
                let lengths = all("content-length");
                return Some(Head {
                    get: method == "GET",
                    path: req.path.unwrap_or("").to_string(),
                    host: one("host").unwrap_or_default(),
                    origin: one("origin"),
                    code: one("authorization").and_then(|a| a.strip_prefix("Bearer ").map(str::to_string)).unwrap_or_default(),
                    length: lengths.first().and_then(|l| l.parse().ok()).unwrap_or(0),
                    odd: !matches!(method, "GET" | "POST") || lengths.len() > 1 || one("transfer-encoding").is_some() || all("host").len() != 1 || all("origin").len() > 1,
                    end,
                });
            }
            Ok(httparse::Status::Partial) if buf.len() < MAX_HEAD => {
                if !more(conn, buf, until) {
                    return None;
                }
            }
            _ => return None,
        }
    }
}

fn serve(s: &Shared, mut conn: TcpStream) {
    let _ = conn.set_write_timeout(Some(Duration::from_secs(10)));
    let mut buf = Vec::new();
    let Some(head) = read_head(&mut conn, &mut buf) else { return };

    let here = head.host == format!("127.0.0.1:{}", s.port) || head.host == format!("localhost:{}", s.port);
    let from_extension = match head.origin.as_deref() {
        None => true, // not a web page: browsers always name those
        Some(o) => ["chrome-extension://", "moz-extension://"].iter().any(|p| o.starts_with(p)),
    };
    if head.odd || !here || !from_extension {
        return answer(&mut conn, 403, json!({ "error": "forbidden" }));
    }
    // blake3::Hash compares in constant time
    if hash(&head.code) != s.code {
        return answer(&mut conn, 401, json!({ "error": "wrong-code" }));
    }
    match (head.get, head.path.as_str()) {
        (true, "/v1/status") => answer(&mut conn, 200, json!({ "app": "tenebrary", "version": env!("CARGO_PKG_VERSION"), "locked": s.app.locked() })),
        (false, "/v1/clip") => {
            if head.length > MAX_BODY {
                return answer(&mut conn, 413, json!({ "error": "too-big", "message": "This page is too big to clip. Try it without pictures." }));
            }
            let mut body = buf.split_off(head.end);
            let until = Instant::now() + Duration::from_secs(60);
            while body.len() < head.length {
                if !more(&mut conn, &mut body, until) {
                    return;
                }
            }
            body.truncate(head.length);
            let (status, reply) = take(s, &body);
            answer(&mut conn, status, reply)
        }
        _ => answer(&mut conn, 404, json!({ "error": "not-found" })),
    }
}

#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase")]
#[derive(Default)]
struct Sent {
    id: String,
    title: String,
    url: String,
    html: String,
    comment: String,
    folder: String,
    tags: Vec<String>,
    images: Vec<SentImage>,
}

#[derive(Deserialize)]
struct SentImage {
    src: String,
    /// base64
    data: String,
}

fn take(s: &Shared, body: &[u8]) -> (u16, serde_json::Value) {
    let failed = |m: String| (422, json!({ "error": "failed", "message": m }));
    let Ok(sent) = serde_json::from_slice::<Sent>(body) else {
        return failed("Tenebrary couldn't read the clip. The extension and the app may need an update.".into());
    };
    let images = sent
        .images
        .into_iter()
        .filter_map(|i| Some((i.src, base64::engine::general_purpose::STANDARD.decode(i.data).ok()?)))
        .collect();
    let ready = clip::prepare(Clip {
        id: sent.id,
        title: sent.title,
        url: sent.url,
        html: sent.html,
        comment: sent.comment,
        folder: sent.folder,
        tags: sent.tags,
        date: jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%b %-d, %Y").to_string(),
        images,
    });
    let ready = match ready {
        Ok(r) => r,
        Err(e) => return failed(crate::err(e)),
    };
    let title = ready.title().to_string();
    match s.app.receive(ready) {
        Outcome::Saved | Outcome::Already => (200, json!({ "saved": true, "title": title })),
        Outcome::Waiting => (202, json!({ "waiting": true, "title": title })),
        Outcome::Failed(m) => failed(m),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Fake {
        got: Mutex<Vec<String>>,
    }
    impl Receiver for Fake {
        fn locked(&self) -> bool {
            false
        }
        fn receive(&self, clip: Ready) -> Outcome {
            self.got.lock().unwrap().push(clip.title().into());
            Outcome::Saved
        }
    }

    fn start() -> (Listener, String, Arc<Fake>) {
        let mut set = Settings::default();
        let code = set.new_code();
        let app = Arc::new(Fake::default());
        (Listener::start(0, &set.code_hash, app.clone()).unwrap(), code, app)
    }

    /// Waits until this many connections are counted. A fixed pause isn't
    /// enough on a busy computer: one is counted out just after it closes.
    fn wait_open(l: &Listener, n: usize) {
        let until = Instant::now() + Duration::from_secs(20);
        while l.shared.open.load(Ordering::SeqCst) != n {
            assert!(Instant::now() < until, "never {n} open connections");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn raw(port: u16, req: &[u8]) -> String {
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let _ = c.write_all(req);
        let mut out = Vec::new();
        let _ = c.read_to_end(&mut out);
        String::from_utf8_lossy(&out).into()
    }

    fn post(port: u16, code: &str, extra: &str, body: &str) -> String {
        raw(port, format!("POST /v1/clip HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {code}\r\n{extra}Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes())
    }

    fn body(title: &str) -> String {
        json!({ "id": uuid::Uuid::now_v7().to_string(), "title": title, "url": "https://example.com/", "html": "<p>x</p>" }).to_string()
    }

    #[test]
    fn takes_clips_from_the_extension_only() {
        let (l, code, app) = start();
        let p = l.port();
        let ok = post(p, &code, "Origin: chrome-extension://abcdef\r\n", &body("one"));
        assert!(ok.starts_with("HTTP/1.1 200") && ok.contains("\"saved\":true"), "{ok}");
        assert!(post(p, &code.to_lowercase().replace('-', " "), "", &body("two")).starts_with("HTTP/1.1 200"));
        assert_eq!(*app.got.lock().unwrap(), ["one", "two"]);

        // websites, also one that found out the code
        for origin in ["https://evil.example", "null", "http://127.0.0.1:8080", "https://chrome-extension.example"] {
            let r = post(p, &code, &format!("Origin: {origin}\r\n"), &body("web"));
            assert!(r.starts_with("HTTP/1.1 403"), "{origin}: {r}");
            assert!(!r.to_lowercase().contains("access-control"), "{r}");
        }
        // a wrong, empty or missing code
        for c in ["", "AAAA", &code[..code.len() - 1]] {
            assert!(post(p, c, "", &body("code")).starts_with("HTTP/1.1 401"));
        }
        // DNS rebinding, preflight, smuggling
        for req in [
            format!("GET /v1/status HTTP/1.1\r\nHost: evil.example:{p}\r\nAuthorization: Bearer {code}\r\n\r\n"),
            format!("GET /v1/status HTTP/1.1\r\nHost: 127.0.0.1:{p}\r\nHost: evil.example\r\nAuthorization: Bearer {code}\r\n\r\n"),
            format!("OPTIONS /v1/clip HTTP/1.1\r\nHost: 127.0.0.1:{p}\r\nOrigin: https://evil.example\r\nAccess-Control-Request-Private-Network: true\r\n\r\n"),
            format!("POST /v1/clip HTTP/1.1\r\nHost: 127.0.0.1:{p}\r\nAuthorization: Bearer {code}\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"),
        ] {
            let r = raw(p, req.as_bytes());
            assert!(r.starts_with("HTTP/1.1 403"), "{req}\n{r}");
        }
        assert_eq!(app.got.lock().unwrap().len(), 2);

        let r = raw(p, format!("GET /v1/status HTTP/1.1\r\nHost: localhost:{p}\r\nAuthorization: Bearer {code}\r\n\r\n").as_bytes());
        assert!(r.contains("\"locked\":false"), "{r}");
        assert!(raw(p, format!("GET /v1/notes HTTP/1.1\r\nHost: localhost:{p}\r\nAuthorization: Bearer {code}\r\n\r\n").as_bytes()).starts_with("HTTP/1.1 404"));
    }

    #[test]
    fn bad_input_and_busy_connections() {
        let (l, code, app) = start();
        let p = l.port();
        assert!(post(p, &code, "", "not json").starts_with("HTTP/1.1 422"));
        assert!(post(p, &code, "", "{}").starts_with("HTTP/1.1 422"));
        let big = format!("POST /v1/clip HTTP/1.1\r\nHost: localhost:{p}\r\nAuthorization: Bearer {code}\r\nContent-Length: 99999999999\r\n\r\n");
        assert!(raw(p, big.as_bytes()).starts_with("HTTP/1.1 413"));
        assert_eq!(raw(p, &vec![b'a'; MAX_HEAD * 2]), "");
        // connections that say nothing: more are turned away, and once
        // they're gone it answers again
        wait_open(&l, 0);
        let idle: Vec<_> = (0..MAX_CONNECTIONS).map(|_| TcpStream::connect(("127.0.0.1", p)).unwrap()).collect();
        wait_open(&l, MAX_CONNECTIONS);
        assert_eq!(post(p, &code, "", &body("busy")), "");
        drop(idle);
        wait_open(&l, 0);
        assert!(post(p, &code, "", &body("after")).starts_with("HTTP/1.1 200"));
        assert_eq!(*app.got.lock().unwrap(), ["after"]);
        drop(l);
        assert!(TcpStream::connect(("127.0.0.1", p)).is_err(), "still listening after it was turned off");
    }

    #[test]
    fn settings_keep_only_a_hash() {
        let file = std::env::temp_dir().join(format!("pim-clipper-{}/clipper.json", uuid::Uuid::now_v7()));
        assert!(!Settings::load(&file).enabled);
        let mut s = Settings { enabled: true, ..Default::default() };
        let code = s.new_code();
        assert_eq!(code.len(), 39);
        assert_ne!(code, Settings::default().new_code());
        s.save(&file).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains(&code) && !text.contains(&code[..9]));
        assert_eq!(Settings::load(&file).code_hash, s.code_hash);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }
}
