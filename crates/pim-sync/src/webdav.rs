//! A folder on WebDAV storage (Nextcloud, ownCloud, a NAS, many storage
//! providers) as sync target. Same layout as [`crate::FolderTarget`], so
//! another device can use the same place as a folder.
//!
//! WebDAV has no way to note that an attachment is still in use, so that is
//! a small file `used/<name>`, whose date counts.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use base64::Engine;
use ureq::http::{Request, Response};
use ureq::{Agent, Body};
use uuid::Uuid;

use crate::http::check_address;
use crate::net::net;
use crate::{Error, Result, Seen, Target};

/// Everything goes into this folder at the address given.
const FOLDER: &str = "Tenebrary";
const MAX_DOWNLOAD: u64 = 80 << 20;
const MAX_LISTING: u64 = 64 << 20;
/// Records fetched at the same time.
const AT_ONCE: usize = 6;
/// Tries when the storage says it's busy.
const TRIES: u32 = 5;

/// What works with this storage, found out by [`WebDavTarget::find`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ways {
    /// A new name is given as a path. (Storage behind a proxy may not know
    /// its own full address.)
    pub to_path: bool,
    /// "Only if it isn't there" works for an upload. If not, a file is put
    /// aside and then renamed, which never replaces one.
    pub put_new: bool,
}

pub struct WebDavTarget {
    /// The address of [`FOLDER`], with a `/` at the end.
    base: String,
    user: String,
    auth: String,
    ways: Ways,
    agent: Agent,
    epoch: AtomicU32,
    /// Folders known to be there.
    known: Mutex<HashSet<String>>,
}

type Slot = Mutex<Option<Result<Option<Vec<u8>>>>>;

/// A file or folder in a listing.
struct Entry {
    name: String,
    modified: Option<SystemTime>,
}

/// An address as typed: a `/` at the end, and what has to be is encoded.
fn clean(url: &str) -> Result<String> {
    let url = url.trim().trim_end_matches('/');
    let at = url.find("://").map_or(0, |i| i + 3);
    let path = url[at..].find('/').map_or(url.len(), |i| at + i);
    // The host is checked like a server's. A path may hold "@" and "%".
    check_address(&url[..path])?;
    let mut out = url[..path].to_string();
    for b in url[path..].bytes() {
        match b {
            b'\\' | b'?' | b'#' | 0..=31 | 127 => return Err(Error::Target("that isn't a WebDAV address (like https://cloud.example.com/dav)".into())),
            b' ' | 128.. => out.push_str(&format!("%{b:02X}")),
            _ => out.push(b as char),
        }
    }
    Ok(out + "/")
}

fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~@".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn date(s: &str) -> Option<SystemTime> {
    httpdate::parse_http_date(s.trim()).ok()
}

fn name_ok(name: &str) -> Result<()> {
    if name.len() < 3 || !name.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(Error::Target(format!("bad blob name {name:?}")));
    }
    Ok(())
}

fn listing(xml: &str) -> Result<Vec<Entry>> {
    let bad = |e: &dyn std::fmt::Display| Error::Target(format!("the storage sent a list that can't be read: {e}"));
    let doc = roxmltree::Document::parse(xml).map_err(|e| bad(&e))?;
    let mut out = Vec::new();
    for r in doc.descendants().filter(|n| n.has_tag_name(("DAV:", "response"))) {
        let text = |tag: &str| r.descendants().find(|n| n.has_tag_name(("DAV:", tag))).and_then(|n| n.text());
        let href = text("href").ok_or_else(|| bad(&"a name is missing"))?;
        let name = href.trim().trim_end_matches('/').rsplit('/').next().unwrap_or("");
        out.push(Entry { name: decode(name), modified: text("getlastmodified").and_then(date) });
    }
    Ok(out)
}

impl WebDavTarget {
    /// A place [`WebDavTarget::find`] has found: its [`WebDavTarget::address`].
    pub fn new(address: &str, user: &str, password: &str, ways: Ways) -> Result<WebDavTarget> {
        let user = user.trim().to_string();
        if user.contains(':') || user.contains(char::is_control) {
            return Err(Error::Target("that user name can't be used".into()));
        }
        let config = Agent::config_builder()
            .http_status_as_error(false)
            .allow_non_standard_methods(true)
            // A redirect could lead off to plain http, with the password.
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(120)))
            // A big attachment on a slow line.
            .timeout_send_body(Some(Duration::from_secs(1800)))
            .timeout_recv_body(Some(Duration::from_secs(1800)))
            .build();
        let auth = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}")));
        Ok(WebDavTarget { base: clean(address)?, user, auth, ways, agent: config.into(), epoch: AtomicU32::new(0), known: Mutex::default() })
    }

    /// Looks for WebDAV storage at an address as typed, also where Nextcloud
    /// and ownCloud have it, makes the folder, and finds out what works
    /// there. An error if two devices could overwrite each other's changes.
    pub fn find(url: &str, user: &str, password: &str) -> Result<WebDavTarget> {
        let typed = clean(url)?;
        let mut places = vec![typed.clone()];
        if !typed.contains("remote.php") {
            places.push(format!("{typed}remote.php/dav/files/{}/", encode(user.trim())));
        }
        let ways = Ways { to_path: false, put_new: false };
        let mut refused = false;
        for place in places {
            let mut t = Self::new(&place, user, password, ways)?;
            match t.list("")? {
                Ok(_) => {
                    // Someone may type the folder itself.
                    if !place.ends_with(&format!("/{FOLDER}/")) {
                        t.base = format!("{place}{FOLDER}/");
                    }
                    t.make_dir("")?;
                    t.ways = t.try_out()?;
                    return Ok(t);
                }
                Err(401) => refused = true,
                Err(_) => {}
            }
        }
        Err(if refused { Error::Unauthorized } else { Error::Target("no WebDAV storage found at that address. Look for the WebDAV address in your storage's settings or help".into()) })
    }

    pub fn address(&self) -> &str {
        &self.base
    }

    pub fn ways(&self) -> Ways {
        self.ways
    }

    /// Tries with files of its own whether renaming and uploading leave
    /// alone what is there.
    fn try_out(&self) -> Result<Ways> {
        let (a, b) = (format!("tmp/{}", Uuid::now_v7()), format!("tmp/{}", Uuid::now_v7()));
        self.make_dir("tmp")?;
        let run = || -> Result<Ways> {
            let mut found = None;
            for to_path in [false, true] {
                self.put(&a, b"one")?;
                self.put(&b, b"two")?;
                let r = self.request("MOVE", &a, &[("Destination", self.dest(&b, to_path)), ("Overwrite", "F".into())], None)?;
                // It must refuse, leave both alone, and do it to a free name.
                if r.status() != 412 || self.get(&b)?.as_deref() != Some(b"two") || self.get(&a)?.as_deref() != Some(b"one") {
                    continue;
                }
                self.delete(&b)?;
                let r = self.request("MOVE", &a, &[("Destination", self.dest(&b, to_path)), ("Overwrite", "F".into())], None)?;
                if r.status().is_success() && self.get(&b)?.as_deref() == Some(b"one") && self.get(&a)?.is_none() {
                    found = Some(to_path);
                    break;
                }
            }
            let Some(to_path) = found else {
                return Err(Error::Target("this storage can't keep two devices from overwriting each other's changes, so it isn't safe to sync with".into()));
            };
            let r = self.request("PUT", &b, &[("If-None-Match", "*".into())], Some(b"three"))?;
            let kept = r.status() == 412 && self.get(&b)?.as_deref() == Some(b"one");
            self.delete(&b)?;
            let put_new = kept && self.request("PUT", &b, &[("If-None-Match", "*".into())], Some(b"four"))?.status().is_success() && self.get(&b)?.as_deref() == Some(b"four");
            Ok(Ways { to_path, put_new })
        };
        let ways = run();
        let _ = self.delete(&a);
        let _ = self.delete(&b);
        ways
    }

    // ── requests ──

    fn dest(&self, rel: &str, to_path: bool) -> String {
        let url = format!("{}{rel}", self.base);
        if !to_path {
            return url;
        }
        let host = url.find("://").map_or(0, |i| i + 3);
        url[host..].find('/').map(|i| url[host + i..].to_string()).unwrap_or(url)
    }

    /// Waits and asks again while the storage says it's busy or the file is
    /// locked (Nextcloud does that for a moment after a write).
    fn request(&self, method: &str, rel: &str, headers: &[(&str, String)], body: Option<&[u8]>) -> Result<Response<Body>> {
        let mut wait = 1;
        for n in 1.. {
            let mut b = Request::builder().method(method).uri(format!("{}{rel}", self.base)).header("Authorization", &self.auth);
            for (k, v) in headers {
                b = b.header(*k, v);
            }
            let odd = |e: ureq::http::Error| Error::Target(format!("bad request: {e}"));
            let res = match body {
                Some(bytes) => self.agent.run(b.body(bytes).map_err(odd)?),
                None => self.agent.run(b.body(()).map_err(odd)?),
            }
            .map_err(net)?;
            if !matches!(res.status().as_u16(), 423 | 429 | 502..=504) || n >= TRIES {
                return Ok(res);
            }
            let asked = res.headers().get("retry-after").and_then(|v| v.to_str().ok()?.trim().parse::<u64>().ok());
            std::thread::sleep(Duration::from_secs(asked.unwrap_or(wait).min(30)));
            wait *= 2;
        }
        unreachable!()
    }

    fn error(res: &Response<Body>) -> Error {
        let status = res.status();
        match status.as_u16() {
            401 => Error::Unauthorized,
            413 => Error::TooBig,
            507 => Error::Full,
            423 | 429 | 502..=504 => Error::Unreachable(format!("the storage is busy ({})", status.as_u16())),
            s => Error::Target(format!("the storage answered: {} ({s})", status.canonical_reason().unwrap_or("error"))),
        }
    }

    fn expect_ok(res: &Response<Body>) -> Result<()> {
        // 207: some of a folder couldn't be moved or deleted.
        if res.status().is_success() && res.status() != 207 { Ok(()) } else { Err(Self::error(res)) }
    }

    fn get(&self, rel: &str) -> Result<Option<Vec<u8>>> {
        let mut res = self.request("GET", rel, &[], None)?;
        match res.status().as_u16() {
            200 => Ok(Some(res.body_mut().with_config().limit(MAX_DOWNLOAD).read_to_vec().map_err(net)?)),
            // 409: a folder above it is missing.
            404 | 409 | 410 => Ok(None),
            _ => Err(Self::error(&res)),
        }
    }

    fn put(&self, rel: &str, bytes: &[u8]) -> Result<()> {
        Self::expect_ok(&self.request("PUT", rel, &[("Content-Type", "application/octet-stream".into())], Some(bytes))?)
    }

    /// Fine if it's gone already. Folders end with `/`.
    fn delete(&self, rel: &str) -> Result<()> {
        let res = self.request("DELETE", rel, &[], None)?;
        if matches!(res.status().as_u16(), 404 | 409 | 410) { Ok(()) } else { Self::expect_ok(&res) }
    }

    /// `false`: there is something by the new name (only if not `replace`).
    fn rename(&self, from: &str, to: &str, replace: bool) -> Result<bool> {
        let over = if replace { "T" } else { "F" };
        let res = self.request("MOVE", from, &[("Destination", self.dest(to, self.ways.to_path)), ("Overwrite", over.into())], None)?;
        if res.status() == 412 && !replace {
            return Ok(false);
        }
        Self::expect_ok(&res).map(|()| true)
    }

    fn propfind(&self, rel: &str, depth: &str) -> Result<Response<Body>> {
        const ASK: &[u8] = br#"<?xml version="1.0" encoding="utf-8"?><propfind xmlns="DAV:"><prop><getlastmodified/></prop></propfind>"#;
        self.request("PROPFIND", rel, &[("Depth", depth.into()), ("Content-Type", "application/xml; charset=utf-8".into())], Some(ASK))
    }

    /// A folder (`rel` ends with `/`) and what is in it, or the answer's
    /// status if it can't be listed.
    fn list(&self, rel: &str) -> Result<std::result::Result<Vec<Entry>, u16>> {
        let mut res = self.propfind(rel, "1")?;
        if res.status() != 207 {
            return Ok(Err(res.status().as_u16()));
        }
        let xml = res.body_mut().with_config().limit(MAX_LISTING).read_to_string().map_err(net)?;
        listing(&xml).map(Ok)
    }

    /// Like `list`; nothing if there is no such folder.
    fn names(&self, rel: &str) -> Result<Vec<Entry>> {
        match self.list(rel)? {
            Ok(l) => Ok(l),
            Err(404 | 409 | 410) => Ok(Vec::new()),
            Err(401) => Err(Error::Unauthorized),
            Err(s) => Err(Error::Target(format!("the storage can't list a folder ({s})"))),
        }
    }

    /// How long ago a file was written, by the storage's own clock.
    /// `None`: there is none. Zero if it can't be told.
    fn age(&self, rel: &str) -> Result<Option<Duration>> {
        let mut res = self.propfind(rel, "0")?;
        match res.status().as_u16() {
            207 => {}
            404 | 409 | 410 => return Ok(None),
            _ => return Err(Self::error(&res)),
        }
        let now = res.headers().get("date").and_then(|d| date(d.to_str().ok()?));
        let xml = res.body_mut().with_config().limit(MAX_LISTING).read_to_string().map_err(net)?;
        let written = listing(&xml)?.first().and_then(|e| e.modified);
        Ok(Some(now.zip(written).and_then(|(n, w)| n.duration_since(w).ok()).unwrap_or_default()))
    }

    /// Makes a folder and those above it. `rel` without a `/` at the end.
    pub(crate) fn make_dir(&self, rel: &str) -> Result<()> {
        if self.known.lock().unwrap().contains(rel) {
            return Ok(());
        }
        if !rel.is_empty() {
            self.make_dir(rel.rsplit_once('/').map_or("", |(up, _)| up))?;
        }
        let dir = if rel.is_empty() { String::new() } else { format!("{rel}/") };
        let res = self.request("MKCOL", &dir, &[], None)?;
        // 405: it's there. Some say something else, so look.
        if !res.status().is_success() && res.status() != 405 && self.propfind(&dir, "0")?.status() != 207 {
            return Err(Self::error(&res));
        }
        self.known.lock().unwrap().insert(rel.to_string());
        Ok(())
    }

    /// Once more if a folder known to be there has been deleted.
    fn with_dirs<T>(&self, write: impl Fn() -> Result<T>) -> Result<T> {
        match write() {
            Err(Error::Target(_)) => {
                self.known.lock().unwrap().clear();
                write()
            }
            r => r,
        }
    }

    /// Uploads aside, then renames: nobody ever sees half a file. `false`:
    /// there is one already, and it stays (only if not `replace`).
    fn put_whole(&self, rel: &str, bytes: &[u8], replace: bool) -> Result<bool> {
        self.with_dirs(|| self.put_whole_once(rel, bytes, replace))
    }

    fn put_whole_once(&self, rel: &str, bytes: &[u8], replace: bool) -> Result<bool> {
        self.make_dir("tmp")?;
        if let Some((dir, _)) = rel.rsplit_once('/') {
            self.make_dir(dir)?;
        }
        let tmp = format!("tmp/{}", Uuid::now_v7());
        let done = self.put(&tmp, bytes).and_then(|()| self.rename(&tmp, rel, replace));
        if !matches!(done, Ok(true)) {
            let _ = self.delete(&tmp);
        }
        done
    }

    /// Never replaces a record.
    fn put_record(&self, rel: &str, bytes: &[u8]) -> Result<()> {
        let done = if self.ways.put_new {
            self.with_dirs(|| {
                self.make_dir(rel.rsplit_once('/').map_or("", |(d, _)| d))?;
                let res = self.request("PUT", rel, &[("If-None-Match", "*".into()), ("Content-Type", "application/octet-stream".into())], Some(bytes))?;
                if res.status() == 412 { Ok(false) } else { Self::expect_ok(&res).map(|()| true) }
            })
        } else {
            self.put_whole(rel, bytes, false)
        };
        match done {
            Ok(true) => Ok(()),
            // The very same: an answer got lost, and it was asked again.
            Ok(false) if self.get(rel)?.as_deref() == Some(bytes) => Ok(()),
            Ok(false) => Err(Error::Exists),
            Err(e) => Err(e),
        }
    }

    // ── layout ──

    fn dir_of(epoch: u32) -> String {
        if epoch == 0 { String::new() } else { format!("key-{epoch}/") }
    }

    fn here(&self) -> String {
        Self::dir_of(self.epoch.load(Ordering::Relaxed))
    }

    fn blob_in(dir: &str, name: &str) -> Result<String> {
        name_ok(name)?;
        Ok(format!("{dir}blobs/{}/{name}", &name[..2]))
    }

    fn removed(&self, log: &str) -> Result<Vec<(u64, u64)>> {
        let text = self.get(&format!("{log}removed"))?.unwrap_or_default();
        Ok(String::from_utf8_lossy(&text).lines().filter_map(|l| l.split_once('-')).filter_map(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).collect())
    }

    fn seqs(&self, log: &str) -> Result<Vec<u64>> {
        let mut out: Vec<u64> = self.names(log)?.iter().filter(|e| e.name.len() == 20).filter_map(|e| e.name.parse().ok()).collect();
        out.sort_unstable();
        Ok(out)
    }

    fn heads(&self) -> Result<Seen> {
        self.devices()?.into_iter().map(|d| Ok((d, self.seqs(&format!("{}log/{d}/", self.here()))?.last().copied().unwrap_or(0)))).collect()
    }

    /// Several files at the same time, in order.
    fn get_all(&self, files: &[String]) -> Result<Vec<Option<Vec<u8>>>> {
        let next = AtomicUsize::new(0);
        let slots: Vec<Slot> = files.iter().map(|_| Mutex::new(None)).collect();
        std::thread::scope(|s| {
            for _ in 0..AT_ONCE.min(files.len()) {
                s.spawn(|| loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(f) = files.get(i) else { break };
                    let got = self.get(f);
                    if got.is_err() {
                        // No point in asking for the rest.
                        next.store(files.len(), Ordering::Relaxed);
                    }
                    *slots[i].lock().unwrap() = Some(got);
                });
            }
        });
        let got: Vec<_> = slots.into_iter().map(|m| m.into_inner().unwrap()).collect();
        if got.iter().any(|g| !matches!(g, Some(Ok(_)))) {
            return Err(got.into_iter().flatten().find_map(|g| g.err()).unwrap_or_else(|| Error::Target("a download stopped".into())));
        }
        got.into_iter().flatten().collect()
    }
}

impl Target for WebDavTarget {
    fn id(&self) -> String {
        format!("webdav:{}{}", self.base, self.user)
    }

    fn get_header(&self) -> Result<Option<Vec<u8>>> {
        self.get("header")
    }

    fn put_header(&self, bytes: &[u8]) -> Result<()> {
        self.put_whole("header", bytes, true).map(|_| ())
    }

    fn devices(&self) -> Result<Vec<Uuid>> {
        let mut out: Vec<Uuid> = self.names(&format!("{}log/", self.here()))?.iter().filter_map(|e| Uuid::parse_str(&e.name).ok()).collect();
        out.sort();
        out.dedup();
        Ok(out)
    }

    fn read_log(&self, device: Uuid, after: u64, limit: usize) -> Result<Vec<(u64, Vec<u8>)>> {
        let log = format!("{}log/{device}/", self.here());
        let mut removed: Option<Vec<(u64, u64)>> = None;
        let mut take = Vec::new();
        let mut expect = after + 1;
        for s in self.seqs(&log)?.into_iter().filter(|s| *s > after) {
            if take.len() >= limit {
                break;
            }
            if expect < s {
                // Looked up after listing: a removal is noted before it happens.
                if removed.is_none() {
                    removed = Some(self.removed(&log)?);
                }
                while let Some((_, last)) = removed.iter().flatten().find(|(a, b)| expect < s && (*a..=*b).contains(&expect)) {
                    expect = last + 1;
                }
                // Any other gap: a record still on its way. Next round.
                if expect < s {
                    break;
                }
            }
            take.push(s);
            expect = expect.max(s + 1);
        }
        let files: Vec<String> = take.iter().map(|s| format!("{log}{s:020}")).collect();
        let got = self.get_all(&files)?;
        if got.iter().any(Option::is_none) {
            // Removed since the listing.
            removed = Some(self.removed(&log)?);
        }
        let mut out = Vec::new();
        for (s, bytes) in take.into_iter().zip(got) {
            match bytes {
                Some(b) => out.push((s, b)),
                None if removed.iter().flatten().any(|(a, b)| (*a..=*b).contains(&s)) => {}
                None => break,
            }
        }
        Ok(out)
    }

    fn remove_records(&self, device: Uuid, seqs: &[u64]) -> Result<bool> {
        let log = format!("{}log/{device}/", self.here());
        let Some(top) = seqs.iter().max() else { return Ok(true) };
        if self.seqs(&log)?.last().is_none_or(|last| top >= last) {
            return Err(Error::Target("the last record can't be removed".into()));
        }
        let text = crate::folder::ranges(self.removed(&log)?, seqs);
        self.put_whole(&format!("{log}removed"), text.as_bytes(), true)?;
        for s in seqs {
            self.delete(&format!("{log}{s:020}"))?;
        }
        Ok(true)
    }

    fn append(&self, device: Uuid, seq: u64, bytes: &[u8]) -> Result<()> {
        self.put_record(&format!("{}log/{device}/{seq:020}", self.here()), bytes)
    }

    fn has_blob(&self, name: &str) -> Result<bool> {
        let dir = self.here();
        let Some(age) = self.age(&Self::blob_in(&dir, name)?)? else { return Ok(false) };
        if age > Duration::from_secs(600) {
            self.with_dirs(|| {
                self.make_dir(&format!("{dir}used"))?;
                self.put(&format!("{dir}used/{name}"), b"1")
            })?;
        }
        Ok(true)
    }

    fn put_blob(&self, name: &str, bytes: &[u8]) -> Result<()> {
        if !self.put_whole(&Self::blob_in(&self.here(), name)?, bytes, false)? {
            self.has_blob(name)?;
        }
        Ok(())
    }

    fn get_blob(&self, name: &str) -> Result<Option<Vec<u8>>> {
        self.get(&Self::blob_in(&self.here(), name)?)
    }

    fn blobs(&self) -> Result<Option<Vec<String>>> {
        let dir = format!("{}blobs/", self.here());
        let mut out = Vec::new();
        for d in self.names(&dir)?.iter().filter(|e| e.name.len() == 2) {
            out.extend(self.names(&format!("{dir}{}/", encode(&d.name)))?.into_iter().map(|e| e.name).filter(|n| name_ok(n).is_ok() && n.starts_with(&d.name)));
        }
        // Once a day is often enough for uploads that were cut off, too.
        for t in self.names("tmp/")?.iter().filter(|e| Uuid::parse_str(&e.name).is_ok()) {
            let rel = format!("tmp/{}", t.name);
            if self.age(&rel)?.is_some_and(|a| a.as_millis() as u64 >= crate::FRESH) {
                self.delete(&rel)?;
            }
        }
        Ok(Some(out))
    }

    fn remove_blobs(&self, names: &[String]) -> Result<usize> {
        let dir = self.here();
        let fresh = |age: Option<Duration>| age.is_some_and(|a| (a.as_millis() as u64) < crate::FRESH);
        let mut n = 0;
        for name in names {
            let (file, used) = (Self::blob_in(&dir, name)?, format!("{dir}used/{name}"));
            let age = self.age(&file)?;
            if age.is_none() || fresh(age) || fresh(self.age(&used)?) {
                continue;
            }
            self.delete(&file)?;
            self.delete(&used)?;
            n += 1;
        }
        Ok(n)
    }

    fn set_epoch(&self, epoch: u32) {
        self.epoch.store(epoch, Ordering::Relaxed);
    }

    fn start_rekey(&self) -> Result<()> {
        self.delete("next/")?;
        self.known.lock().unwrap().retain(|d| !d.starts_with("next"));
        Ok(())
    }

    fn stage(&self, device: Uuid, seq: u64, bytes: &[u8]) -> Result<()> {
        self.put_record(&format!("next/log/{device}/{seq:020}"), bytes)
    }

    fn commit_rekey(&self, r: &crate::Rekey) -> Result<bool> {
        let mut seen = r.seen.clone();
        seen.retain(|_, n| *n > 0);
        let same = || -> Result<bool> {
            let mut heads = self.heads()?;
            heads.retain(|_, n| *n > 0);
            Ok(heads == seen)
        };
        if !same()? {
            return Ok(false);
        }
        // Everything under the new key first; the header makes it count.
        let epoch = self.epoch.load(Ordering::Relaxed);
        let (old, next) = (Self::dir_of(epoch), Self::dir_of(epoch + 1));
        self.delete(&next)?;
        self.known.lock().unwrap().retain(|d| !d.starts_with(next.trim_end_matches('/')));
        self.make_dir(next.trim_end_matches('/'))?;
        for b in &r.blobs {
            let to = Self::blob_in(&next, b)?;
            self.make_dir(to.rsplit_once('/').map_or("", |(d, _)| d))?;
            self.rename(&Self::blob_in(&old, b)?, &to, true)?;
        }
        self.make_dir("next/log")?;
        self.rename("next/log/", &format!("{next}log/"), true)?;
        // That took a while. A record that came in since would be left out.
        if !same()? {
            return Ok(false);
        }
        self.put_header(r.header)?;
        // The old ones. A leftover does no harm: nobody reads it any more.
        for d in ["log/", "blobs/", "used/"] {
            let _ = self.delete(&format!("{old}{d}"));
        }
        let _ = self.delete("next/");
        self.known.lock().unwrap().clear();
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(clean(" https://c.example.com/dav/me@x.org/My Files/ ").unwrap(), "https://c.example.com/dav/me@x.org/My%20Files/");
        assert_eq!(clean("https://c.example.com").unwrap(), "https://c.example.com/");
        assert_eq!(clean("http://localhost:80/dav").unwrap(), "http://localhost:80/dav/");
        for bad in ["http://c.example.com/dav", "http://localhost:80@example.com/", "https://a@b.com/", "c.example.com/dav", "https://c.example.com/a?b", "ftp://x/"] {
            assert!(clean(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn listings_of_different_servers() {
        // Prefixes, full addresses and encoding differ.
        let x = r#"<?xml version="1.0"?><D:multistatus xmlns:D="DAV:" xmlns:x="urn:x">
          <D:response><D:href>/dav/T/log/</D:href><D:propstat><D:prop><D:getlastmodified>Sun, 06 Nov 1994 08:49:37 GMT</D:getlastmodified></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>
          <D:response><D:href>https://h/dav/T/log/a%2Db</D:href><D:propstat><D:prop><D:getlastmodified/></D:prop></D:propstat></D:response></D:multistatus>"#;
        let l = listing(x).unwrap();
        assert_eq!(l.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["log", "a-b"]);
        assert!(l[0].modified.is_some() && l[1].modified.is_none());
        assert!(listing("<html>Sign in").is_err());
        assert!(listing(r#"<!DOCTYPE x [<!ENTITY a "aaaa">]><x>&a;</x>"#).is_err(), "no entities");
    }
}
