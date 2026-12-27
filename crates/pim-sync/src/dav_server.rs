//! For tests: a small WebDAV server that can also misbehave. (User "me",
//! password "storage-pw".)
#![allow(dead_code)] // pim-app's tests use only some of it

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;
use std::time::SystemTime;

/// What goes wrong. 0 and `false`: nothing.
#[derive(Default)]
pub struct Faults {
    /// Every n-th request is answered with "busy" (and not done).
    pub busy: AtomicUsize,
    /// One in n writes is done, but the connection drops before the answer.
    pub lose: AtomicUsize,
    /// The biggest file it takes.
    pub max: AtomicUsize,
    pub full: AtomicBool,
    /// Ignores "only if it isn't there" for uploads / for renaming.
    pub no_put_new: bool,
    pub overwrites: bool,
    /// Knows itself only by paths, like behind some proxies.
    pub paths_only: bool,
    /// Like Nextcloud: the site's own address is a web page.
    pub site: bool,
    pub count: AtomicUsize,
}

fn every(n: &AtomicUsize, count: usize) -> bool {
    let n = n.load(Relaxed);
    n > 0 && count % n == n - 1
}

/// One in n, without a pattern a client could get stuck in.
fn unlucky(n: &AtomicUsize, count: usize) -> bool {
    let n = n.load(Relaxed) as u32;
    n > 0 && ((count as u32).wrapping_mul(2_654_435_761) >> 8).is_multiple_of(n)
}

/// Shows `root` at the address it returns.
pub fn serve(root: PathBuf, faults: Arc<Faults>) -> String {
    std::fs::create_dir_all(&root).unwrap();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", l.local_addr().unwrap());
    let url = format!("{host}/dav");
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let (root, faults, host) = (root.clone(), faults.clone(), host.clone());
            std::thread::spawn(move || while answer(&c, &root, &faults, &host).is_some() {});
        }
    });
    url
}

fn answer(c: &TcpStream, root: &Path, f: &Faults, host: &str) -> Option<()> {
    // One reader per request is fine: a client waits for the answer.
    let mut r = BufReader::new(c);
    let mut line = String::new();
    r.read_line(&mut line).ok()?;
    let mut w = line.split_whitespace();
    let (method, path) = (w.next()?.to_string(), w.next()?.to_string());
    let mut head = std::collections::HashMap::new();
    loop {
        let mut l = String::new();
        r.read_line(&mut l).ok()?;
        let Some((k, v)) = l.trim_end().split_once(':') else { break };
        head.insert(k.to_ascii_lowercase(), v.trim().to_string());
    }
    let mut body = vec![0; head.get("content-length").map_or(0, |n| n.parse().unwrap())];
    r.read_exact(&mut body).ok()?;

    let n = f.count.fetch_add(1, Relaxed);
    let file = |p: &str| p.strip_prefix("/dav").map(|p| root.join(p.trim_matches('/')));
    let auth = head.get("authorization").map(String::as_str) == Some("Basic bWU6c3RvcmFnZS1wdw==");
    let (status, out) = match file(&path) {
        _ if !auth => (401, String::new().into_bytes()),
        _ if every(&f.busy, n) => (429, Vec::new()),
        None => (404, Vec::new()),
        _ if f.site && !path.starts_with("/dav/remote.php/dav/files/me/") => (405, Vec::new()),
        Some(p) => act(&method, &p, &path, &head, &body, f, host, &file),
    };
    if !matches!(method.as_str(), "GET" | "PROPFIND") && unlucky(&f.lose, n) {
        let _ = c.shutdown(std::net::Shutdown::Both);
        return None;
    }
    let date = httpdate::fmt_http_date(SystemTime::now());
    let mut w = c;
    w.write_all(format!("HTTP/1.1 {status} X\r\nDate: {date}\r\nRetry-After: 0\r\nContent-Length: {}\r\n\r\n", out.len()).as_bytes()).ok()?;
    w.write_all(&out).ok()
}

#[allow(clippy::too_many_arguments)]
fn act(method: &str, p: &Path, path: &str, head: &std::collections::HashMap<String, String>, body: &[u8], f: &Faults, host: &str, file: &dyn Fn(&str) -> Option<PathBuf>) -> (u16, Vec<u8>) {
    let none = |s: u16| (s, Vec::new());
    let up = p.parent().is_some_and(Path::is_dir);
    match method {
        "GET" => std::fs::read(p).map_or(none(404), |b| (200, b)),
        "PUT" if !up => none(409),
        "PUT" if f.max.load(Relaxed) > 0 && body.len() > f.max.load(Relaxed) => none(413),
        "PUT" if f.full.load(Relaxed) => none(507),
        "PUT" if head.contains_key("if-none-match") && !f.no_put_new => match std::fs::File::create_new(p) {
            Ok(mut n) => {
                n.write_all(body).unwrap();
                none(201)
            }
            Err(_) => none(412),
        },
        "PUT" => std::fs::write(p, body).map_or(none(500), |()| none(201)),
        "MKCOL" if !up => none(409),
        "MKCOL" => std::fs::create_dir(p).map_or(none(405), |()| none(201)),
        "DELETE" if p.is_dir() => std::fs::remove_dir_all(p).map_or(none(500), |()| none(204)),
        "DELETE" => std::fs::remove_file(p).map_or(none(404), |()| none(204)),
        "MOVE" => {
            let to = &head["destination"];
            let to = match to.strip_prefix(host) {
                Some(_) if f.paths_only => return none(502),
                Some(p) => p,
                None => to,
            };
            let Some(to) = file(to) else { return none(502) };
            if !p.exists() {
                return none(404);
            }
            if to.exists() {
                if head["overwrite"] == "F" && !f.overwrites {
                    return none(412);
                }
                if to.is_dir() { std::fs::remove_dir_all(&to).unwrap() }
            }
            std::fs::rename(p, to).map_or(none(409), |()| none(201))
        }
        "PROPFIND" if !p.exists() => none(404),
        "PROPFIND" => {
            let mut x = String::from(r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:">"#);
            let mut add = |href: &str, p: &Path| {
                if let Ok(t) = p.metadata().and_then(|m| m.modified()) {
                    x += &format!("<d:response><d:href>{href}</d:href><d:propstat><d:prop><d:getlastmodified>{}</d:getlastmodified></d:prop></d:propstat></d:response>", httpdate::fmt_http_date(t));
                }
            };
            add(path, p);
            if head["depth"] == "1" && p.is_dir() {
                for e in std::fs::read_dir(p).unwrap().flatten() {
                    add(&format!("{}/{}", path.trim_end_matches('/'), e.file_name().to_str().unwrap()), &e.path());
                }
            }
            (207, (x + "</d:multistatus>").into_bytes())
        }
        _ => none(405),
    }
}
