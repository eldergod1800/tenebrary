//! pim-server as sync target, over HTTPS (plain HTTP only to this machine).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use base64::Engine;
use pim_core::crypto::{server_auth_key, KdfParams};
use serde_json::json;
use ureq::Agent;
use uuid::Uuid;

use crate::{Error, Result, Target};

/// Names the master key this device uses, so the server never mixes them.
const EPOCH: &str = "Vault-Epoch";
const MAX_DOWNLOAD: u64 = 80 << 20;

pub struct HttpTarget {
    base: String,
    account: String,
    token: Mutex<Option<String>>,
    agent: Agent,
    epoch: AtomicU32,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// https:// to anywhere, http:// only to this machine. Nothing that makes
/// an address look like another one: `http://localhost:80@example.com` goes
/// to example.com.
pub(crate) fn check_address(base: &str) -> Result<()> {
    let odd = || Error::Target("that isn't a server address (like https://sync.example.com)".into());
    let https = || Error::Target("the server address must start with https://".into());
    if base.contains(|c: char| c.is_whitespace() || c.is_control() || "@\\?#%".contains(c)) {
        return Err(odd());
    }
    let (scheme, rest) = base.split_once("://").ok_or_else(https)?;
    let authority = rest.split('/').next().unwrap_or("");
    // An IPv6 address has colons of its own, inside [ ].
    let (host, port) = match authority.rfind(':').filter(|i| !authority[*i..].contains(']')) {
        Some(i) => (&authority[..i], Some(&authority[i + 1..])),
        None => (authority, None),
    };
    if host.is_empty() || port.is_some_and(|p| p.parse::<u16>().is_err()) {
        return Err(odd());
    }
    match scheme.to_ascii_lowercase().as_str() {
        "https" => Ok(()),
        "http" if ["localhost", "127.0.0.1", "[::1]"].contains(&host) => Ok(()),
        _ => Err(https()),
    }
}

impl HttpTarget {
    /// `base` like `https://pim.example.ts.net`. Plain `http://` is refused
    /// except for localhost.
    pub fn new(base: &str, account: &str) -> Result<HttpTarget> {
        let base = base.trim().trim_end_matches('/').to_string();
        check_address(&base)?;
        let account = account.trim().to_string();
        if account.is_empty() {
            return Err(Error::Target("enter an account name".into()));
        }
        let config = Agent::config_builder()
            .http_status_as_error(false)
            // A redirect could lead off to plain http.
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(120)))
            .timeout_connect(Some(Duration::from_secs(15)))
            .build();
        Ok(HttpTarget { base, account, token: Mutex::new(None), agent: config.into(), epoch: AtomicU32::new(0) })
    }

    pub fn with_token(base: &str, account: &str, token: &str) -> Result<HttpTarget> {
        let t = Self::new(base, account)?;
        *t.token.lock().unwrap() = Some(token.to_string());
        Ok(t)
    }

    /// The session token (keep it encrypted; it's a password-equivalent for
    /// the server, not for your data).
    pub fn token(&self) -> Option<String> {
        self.token.lock().unwrap().clone()
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    fn epoch(&self) -> String {
        self.epoch.load(Ordering::Relaxed).to_string()
    }

    fn bearer(&self) -> Result<String> {
        self.token().map(|t| format!("Bearer {t}")).ok_or(Error::Unauthorized)
    }

    /// First device: creates the server account with an invite code, using
    /// the vault password (only a derived key is sent).
    pub fn register(&self, invite: &str, password: &str) -> Result<()> {
        let kdf = KdfParams::new_random();
        let key = server_auth_key(password, &kdf)?;
        let body = json!({ "account": self.account, "invite": invite.trim(), "kdf": kdf, "auth_key": hex(&key) });
        let mut res = self.agent.post(&self.url("/v1/register")).send_json(&body).map_err(net)?;
        match res.status().as_u16() {
            200 => self.take_token(&mut res),
            403 => Err(Error::Target("that invite code isn't valid for this account (or was already used)".into())),
            _ => Err(status_error(&mut res)),
        }
    }

    /// Other devices: sign in with the vault password.
    pub fn sign_in(&self, password: &str) -> Result<()> {
        let mut res = self.agent.get(&self.url("/v1/kdf")).query("account", &self.account).call().map_err(net)?;
        if res.status() != 200 {
            return Err(status_error(&mut res));
        }
        let kdf: KdfParams = res.body_mut().read_json().map_err(net)?;
        kdf.check_strong()?;
        let key = server_auth_key(password, &kdf)?;
        let body = json!({ "account": self.account, "auth_key": hex(&key) });
        let mut res = self.agent.post(&self.url("/v1/login")).send_json(&body).map_err(net)?;
        match res.status().as_u16() {
            200 => self.take_token(&mut res),
            401 => Err(Error::Unauthorized),
            _ => Err(status_error(&mut res)),
        }
    }

    /// After changing the vault password: the server account follows.
    pub fn change_password(&self, new_password: &str) -> Result<()> {
        let (kdf, key) = Self::new_auth(new_password)?;
        self.set_auth(&kdf, &key)
    }

    /// New sign-in settings for a password, computed now (while the password
    /// is at hand) so they can be sent later if the server is unreachable.
    pub fn new_auth(password: &str) -> Result<(KdfParams, [u8; 32])> {
        let kdf = KdfParams::new_random();
        let key = server_auth_key(password, &kdf)?;
        Ok((kdf, key))
    }

    pub fn set_auth(&self, kdf: &KdfParams, key: &[u8; 32]) -> Result<()> {
        let body = json!({ "kdf": kdf, "auth_key": hex(key) });
        let mut res = self.agent.post(&self.url("/v1/auth")).header("Authorization", &self.bearer()?).header(EPOCH, &self.epoch()).send_json(&body).map_err(net)?;
        self.expect_ok(&mut res)
    }

    pub fn sign_out(&self) -> Result<()> {
        if let Ok(b) = self.bearer() {
            let _ = self.agent.post(&self.url("/v1/logout")).header("Authorization", &b).send_empty();
        }
        *self.token.lock().unwrap() = None;
        Ok(())
    }

    /// A token that can fetch the reminder plan and nothing else, for a
    /// phone to use while its vault is locked. `None`: older server.
    pub fn new_plan_token(&self) -> Result<Option<String>> {
        let mut res = self.agent.post(&self.url("/v1/reminders/token")).header("Authorization", &self.bearer()?).send_empty().map_err(net)?;
        if matches!(res.status().as_u16(), 404 | 405) {
            return Ok(None);
        }
        self.expect_ok(&mut res)?;
        let v: serde_json::Value = res.body_mut().read_json().map_err(net)?;
        v["token"].as_str().map(|t| Some(t.to_string())).ok_or_else(|| Error::Target("server sent no token".into()))
    }

    /// The sealed reminder plan (this target signed in with a plan token).
    pub fn get_plan(&self) -> Result<Option<Vec<u8>>> {
        self.get_bytes("/v1/reminders")
    }

    /// Ends the plan token this target is signed in with.
    pub fn drop_plan_token(&self) -> Result<()> {
        let mut res = self.agent.delete(&self.url("/v1/reminders/token")).header("Authorization", &self.bearer()?).call().map_err(net)?;
        self.expect_ok(&mut res)
    }

    fn take_token(&self, res: &mut ureq::http::Response<ureq::Body>) -> Result<()> {
        let v: serde_json::Value = res.body_mut().read_json().map_err(net)?;
        let t = v["token"].as_str().ok_or_else(|| Error::Target("server sent no token".into()))?;
        *self.token.lock().unwrap() = Some(t.to_string());
        Ok(())
    }

    fn expect_ok(&self, res: &mut ureq::http::Response<ureq::Body>) -> Result<()> {
        match res.status().as_u16() {
            200..=299 => Ok(()),
            401 => Err(Error::Unauthorized),
            _ => Err(status_error(res)),
        }
    }

    fn get_bytes(&self, path: &str) -> Result<Option<Vec<u8>>> {
        let mut res = self.agent.get(&self.url(path)).header("Authorization", &self.bearer()?).header(EPOCH, &self.epoch()).call().map_err(net)?;
        match res.status().as_u16() {
            200 => Ok(Some(res.body_mut().with_config().limit(MAX_DOWNLOAD).read_to_vec().map_err(net)?)),
            404 => Ok(None),
            401 => Err(Error::Unauthorized),
            _ => Err(status_error(&mut res)),
        }
    }

    fn put_bytes(&self, path: &str, bytes: &[u8]) -> Result<u16> {
        let mut res = self
            .agent
            .put(&self.url(path))
            .header("Authorization", &self.bearer()?)
            .header(EPOCH, &self.epoch())
            .header("Content-Type", "application/octet-stream")
            .send(bytes)
            .map_err(net)?;
        match res.status().as_u16() {
            s @ (200..=299 | 409) => Ok(s),
            401 => Err(Error::Unauthorized),
            _ => Err(status_error(&mut res)),
        }
    }
}

pub(crate) fn net(e: ureq::Error) -> Error {
    Error::Unreachable(e.to_string())
}

fn status_error(res: &mut ureq::http::Response<ureq::Body>) -> Error {
    let status = res.status();
    let msg = res
        .body_mut()
        .read_json::<serde_json::Value>()
        .ok()
        .and_then(|v| v["error"].as_str().map(str::to_string))
        .unwrap_or_else(|| status.canonical_reason().unwrap_or("error").to_string());
    Error::Target(format!("server: {msg} ({})", status.as_u16()))
}

impl Target for HttpTarget {
    fn id(&self) -> String {
        format!("server:{}/{}", self.base, self.account)
    }

    fn set_epoch(&self, epoch: u32) {
        self.epoch.store(epoch, Ordering::Relaxed);
    }

    fn start_rekey(&self) -> Result<()> {
        let mut res = self.agent.post(&self.url("/v1/rekey/start")).header("Authorization", &self.bearer()?).header(EPOCH, &self.epoch()).send_empty().map_err(net)?;
        if matches!(res.status().as_u16(), 404 | 405) {
            return Err(Error::CantRekey);
        }
        self.expect_ok(&mut res)
    }

    fn stage(&self, device: Uuid, seq: u64, bytes: &[u8]) -> Result<()> {
        match self.put_bytes(&format!("/v1/rekey/log/{device}/{seq}"), bytes)? {
            409 => Err(Error::Exists),
            _ => Ok(()),
        }
    }

    fn commit_rekey(&self, r: &crate::Rekey) -> Result<bool> {
        let (kdf, key) = r.auth.as_ref().ok_or_else(|| Error::Target("a server needs the new sign-in, too".into()))?;
        let header = base64::engine::general_purpose::STANDARD.encode(r.header);
        let body = json!({ "header": header, "device": r.device, "records": r.records, "blobs": r.blobs, "seen": r.seen, "kdf": kdf, "auth_key": hex(key) });
        let mut res = self.agent.post(&self.url("/v1/rekey/commit")).header("Authorization", &self.bearer()?).header(EPOCH, &self.epoch()).send_json(&body).map_err(net)?;
        if res.status() == 409 {
            return Ok(false);
        }
        self.expect_ok(&mut res).map(|()| true)
    }

    fn get_header(&self) -> Result<Option<Vec<u8>>> {
        self.get_bytes("/v1/header")
    }

    fn put_header(&self, bytes: &[u8]) -> Result<()> {
        match self.put_bytes("/v1/header", bytes)? {
            409 => Err(Error::WrongVault),
            _ => Ok(()),
        }
    }

    fn devices(&self) -> Result<Vec<Uuid>> {
        let bytes = self.get_bytes("/v1/devices")?.unwrap_or_default();
        serde_json::from_slice(&bytes).map_err(|e| Error::Target(format!("bad device list: {e}")))
    }

    fn read_log(&self, device: Uuid, after: u64, limit: usize) -> Result<Vec<(u64, Vec<u8>)>> {
        let b64 = base64::engine::general_purpose::STANDARD;
        let mut out: Vec<(u64, Vec<u8>)> = Vec::new();
        loop {
            // The server cuts an answer short when it gets big, and says so.
            // Callers take fewer than `limit` records as the end of the log.
            let (from, want) = (out.last().map_or(after, |r| r.0), limit - out.len());
            let bytes = self.get_bytes(&format!("/v1/log/{device}?after={from}&limit={want}"))?.unwrap_or_default();
            let v: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| Error::Target(format!("bad log: {e}")))?;
            let mut last = from;
            for r in v["records"].as_array().into_iter().flatten() {
                let seq = r["seq"].as_u64().ok_or_else(|| Error::Target("bad record".into()))?;
                let data = b64.decode(r["data"].as_str().unwrap_or("")).map_err(|_| Error::Target("bad record".into()))?;
                last = seq;
                out.push((seq, data));
            }
            if v["more"] != true || out.len() >= limit {
                return Ok(out);
            }
            if last <= from {
                return Err(Error::Target("it sent records out of order".into()));
            }
        }
    }

    fn append(&self, device: Uuid, seq: u64, bytes: &[u8]) -> Result<()> {
        match self.put_bytes(&format!("/v1/log/{device}/{seq}"), bytes)? {
            409 => Err(Error::Exists),
            _ => Ok(()),
        }
    }

    fn remove_records(&self, device: Uuid, seqs: &[u64]) -> Result<bool> {
        let body = serde_json::json!({ "seqs": seqs }).to_string();
        let mut res = self
            .agent
            .post(&self.url(&format!("/v1/log/{device}/remove")))
            .header("Authorization", &self.bearer()?)
            .header(EPOCH, &self.epoch())
            .header("Content-Type", "application/json")
            .send(body.as_bytes())
            .map_err(net)?;
        // An older server knows no such request.
        if matches!(res.status().as_u16(), 404 | 405) {
            return Ok(false);
        }
        self.expect_ok(&mut res).map(|()| true)
    }

    fn has_blob(&self, name: &str) -> Result<bool> {
        let res = self.agent.head(&self.url(&format!("/v1/blobs/{name}"))).header("Authorization", &self.bearer()?).header(EPOCH, &self.epoch()).call().map_err(net)?;
        match res.status().as_u16() {
            200 => Ok(true),
            404 => Ok(false),
            401 => Err(Error::Unauthorized),
            s => Err(Error::Target(format!("server: {s}"))),
        }
    }

    fn put_blob(&self, name: &str, bytes: &[u8]) -> Result<()> {
        self.put_bytes(&format!("/v1/blobs/{name}"), bytes).map(|_| ())
    }

    fn get_blob(&self, name: &str) -> Result<Option<Vec<u8>>> {
        self.get_bytes(&format!("/v1/blobs/{name}"))
    }

    fn blobs(&self) -> Result<Option<Vec<String>>> {
        // An older server knows no such request.
        let Some(bytes) = self.get_bytes("/v1/blobs")? else { return Ok(None) };
        serde_json::from_slice(&bytes).map(Some).map_err(|e| Error::Target(format!("bad attachment list: {e}")))
    }

    fn remove_blobs(&self, names: &[String]) -> Result<usize> {
        let mut n = 0;
        for part in names.chunks(1000) {
            let mut res = self
                .agent
                .post(&self.url("/v1/blobs/remove"))
                .header("Authorization", &self.bearer()?)
                .header(EPOCH, &self.epoch())
                .send_json(json!({ "names": part }))
                .map_err(net)?;
            self.expect_ok(&mut res)?;
            let v: serde_json::Value = res.body_mut().read_json().map_err(net)?;
            n += v["removed"].as_u64().unwrap_or(0) as usize;
        }
        Ok(n)
    }

    fn put_plan(&self, bytes: &[u8]) -> Result<bool> {
        let mut res = self
            .agent
            .put(&self.url("/v1/reminders"))
            .header("Authorization", &self.bearer()?)
            .header(EPOCH, &self.epoch())
            .header("Content-Type", "application/octet-stream")
            .send(bytes)
            .map_err(net)?;
        if matches!(res.status().as_u16(), 404 | 405) {
            return Ok(false);
        }
        self.expect_ok(&mut res).map(|()| true)
    }
}
