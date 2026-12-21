//! Sync for the desktop app: settings, background rounds, joining from a server.
//!
//! The UI thread keeps its own vault handle; each round runs on a thread
//! with a second handle (`Vault::reopen`) so typing never waits for the
//! network. Settings live in the vault's encrypted state, never in a file.

use std::path::{Path, PathBuf};
use std::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::QString;
use pim_core::crypto::KdfParams;
use pim_core::Vault;
use pim_sync::{FolderTarget, HttpTarget, Report, Target};
use serde_json::{json, Value};
use zeroize::Zeroizing;

use crate::bridge::{json_q, q, qobject};

const CONFIG: &str = "desktop/config";
const STATUS: &str = "desktop/status";
const PENDING_AUTH: &str = "desktop/pending-auth";

#[derive(Clone)]
enum Config {
    Server { url: String, account: String, token: String },
    Folder { path: PathBuf },
}

impl Config {
    fn to_json(&self) -> Value {
        match self {
            Config::Server { url, account, token } => json!({ "kind": "server", "url": url, "account": account, "token": token }),
            Config::Folder { path } => json!({ "kind": "folder", "path": path }),
        }
    }

    fn from_json(v: &Value) -> Option<Config> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        match s("kind")?.as_str() {
            "server" => Some(Config::Server { url: s("url")?, account: s("account")?, token: s("token").unwrap_or_default() }),
            "folder" => Some(Config::Folder { path: PathBuf::from(s("path")?) }),
            _ => None,
        }
    }

    fn target(&self) -> pim_sync::Result<Box<dyn Target + Send>> {
        Ok(match self {
            Config::Server { url, account, token } => Box::new(HttpTarget::with_token(url, account, token)?),
            Config::Folder { path } => Box::new(FolderTarget::new(path)?),
        })
    }
}

fn load(v: &Vault) -> Option<Config> {
    v.sync_state(CONFIG).ok().flatten().and_then(|j| serde_json::from_str(&j).ok()).and_then(|j| Config::from_json(&j))
}

fn save(v: &Vault, c: &Config) -> pim_core::Result<()> {
    v.set_sync_state(CONFIG, &c.to_json().to_string())
}

fn status(v: &Vault) -> Value {
    v.sync_state(STATUS).ok().flatten().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_else(|| json!({}))
}

fn set_status(v: &Vault, patch: Value) {
    let mut s = status(v);
    if let (Some(o), Value::Object(p)) = (s.as_object_mut(), patch) {
        o.extend(p);
    }
    let _ = v.set_sync_state(STATUS, &s.to_string());
}

/// A folder path typed by the user: absolute, or starting with `~/`.
fn folder_path(text: &str) -> Option<PathBuf> {
    let t = text.trim();
    if let Some(rest) = t.strip_prefix("~/") {
        return Some(PathBuf::from(std::env::var_os("HOME")?).join(rest));
    }
    t.starts_with('/').then(|| PathBuf::from(t))
}

fn friendly(e: &pim_sync::Error) -> String {
    match e {
        pim_sync::Error::Unauthorized => "Wrong account or password.".into(),
        pim_sync::Error::WrongVault => {
            "This sync account holds a different vault. On a device with its own vault you can only sync to an empty account; to use the account's vault here, start pim without a vault and sign in from the first screen.".into()
        }
        pim_sync::Error::NoVault => "There is no vault on this sync account yet. Set up sync from a device that has your vault first.".into(),
        pim_sync::Error::Core(pim_core::Error::Decrypt) => "Wrong password for this vault.".into(),
        other => other.to_string(),
    }
}

/// What a round did, in a few words.
fn describe(r: &Report) -> String {
    let mut parts = Vec::new();
    if r.sent > 0 {
        parts.push(format!("sent {}", plural(r.sent, "change", "changes")));
    }
    if r.changed > 0 {
        parts.push(format!("received {}", plural(r.changed, "change", "changes")));
    }
    if r.conflicts > 0 {
        parts.push(format!("{} kept", plural(r.conflicts, "conflict copy", "conflict copies")));
    }
    if r.header_updated {
        parts.push("password updated from another device".into());
    }
    if r.blobs_missing > 0 {
        parts.push(format!("{} not on the server yet", plural(r.blobs_missing, "attachment", "attachments")));
    }
    if parts.is_empty() {
        "Up to date".into()
    } else {
        let s = parts.join(", ");
        let mut c = s.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or(s)
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn now_ms() -> u64 {
    pim_core::Hlc::now_millis()
}

/// Called right after the vault password changed: works out the server
/// account's new sign-in now (the password is only in memory here) and
/// queues it for the next round, so it also works if the server is offline.
pub fn password_changed(v: &Vault, new_password: &str) -> pim_core::Result<()> {
    if !matches!(load(v), Some(Config::Server { .. })) {
        return Ok(());
    }
    let (kdf, key) = HttpTarget::new_auth(new_password).map_err(|e| pim_core::Error::BadFile(e.to_string()))?;
    let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
    v.set_sync_state(PENDING_AUTH, &json!({ "kdf": kdf, "key": hex }).to_string())
}

/// One round on a background handle: pending sign-in change first, then sync.
fn round(v: &mut Vault, cfg: &Config) -> Result<Report, pim_sync::Error> {
    let target = cfg.target()?;
    let pending = v.sync_state(PENDING_AUTH)?.filter(|p| !p.is_empty());
    if let (Config::Server { url, account, token }, Some(p)) = (cfg, pending) {
        let p: Value = serde_json::from_str(&p).unwrap_or_default();
        let kdf: Option<KdfParams> = serde_json::from_value(p["kdf"].clone()).ok();
        let key: Option<[u8; 32]> = pim_core::hex::decode(p["key"].as_str().unwrap_or("")).and_then(|b| b.try_into().ok());
        if let (Some(kdf), Some(key)) = (kdf, key) {
            HttpTarget::with_token(url, account, token)?.set_auth(&kdf, &key)?;
        }
        v.set_sync_state(PENDING_AUTH, "")?;
    }
    pim_sync::sync(v, target.as_ref())
}

type Outcome = Result<(Report, String), String>;

fn record(v: &Vault, res: &Result<Report, pim_sync::Error>) -> Outcome {
    match res {
        Ok(r) => {
            let msg = describe(r);
            set_status(v, json!({ "lastOk": now_ms(), "lastMessage": msg, "lastError": "", "needsSignIn": false }));
            Ok((r.clone(), msg))
        }
        Err(e) => {
            let msg = friendly(e);
            let signed_out = matches!(e, pim_sync::Error::Unauthorized);
            set_status(v, json!({ "lastError": msg, "lastErrorAt": now_ms(), "needsSignIn": signed_out }));
            Err(msg)
        }
    }
}

impl qobject::Backend {
    fn sync_done(mut self: Pin<&mut Self>, out: Outcome) {
        self.as_mut().set_sync_busy(false);
        match out {
            Ok((r, msg)) => {
                if r.changed > 0 || r.conflicts > 0 || r.header_updated {
                    self.as_mut().bump();
                }
                self.sync_finished(true, q(&msg), r.conflicts as i32);
            }
            Err(msg) => self.sync_finished(false, q(&msg), 0),
        }
    }

    /// Runs `job` on a thread with a second handle on the open vault.
    fn spawn_with_handle(mut self: Pin<&mut Self>, job: impl FnOnce(&mut Vault) -> Outcome + Send + 'static) {
        if *self.sync_busy() {
            return;
        }
        let handle = match self.vault.as_ref().map(Vault::reopen) {
            Some(Ok(h)) => h,
            Some(Err(e)) => return self.sync_finished(false, q(&e.to_string()), 0),
            None => return,
        };
        self.as_mut().set_sync_busy(true);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let mut h = handle;
            let out = job(&mut h);
            drop(h);
            let _ = thread.queue(move |this: Pin<&mut qobject::Backend>| this.sync_done(out));
        });
    }

    pub fn sync_info(&self) -> QString {
        let Some(v) = &self.vault else { return q("{}") };
        let st = status(v);
        let pending = v.sync_pending().map(|p| p.len()).unwrap_or(0);
        let mut out = match load(v) {
            Some(Config::Server { url, account, .. }) => json!({ "configured": true, "kind": "server", "url": url, "account": account }),
            Some(Config::Folder { path }) => json!({ "configured": true, "kind": "folder", "url": path.display().to_string(), "account": "" }),
            None => json!({ "configured": false }),
        };
        let o = out.as_object_mut().expect("object");
        for k in ["lastOk", "lastMessage", "lastError", "needsSignIn"] {
            o.insert(k.into(), st.get(k).cloned().unwrap_or(Value::Null));
        }
        o.insert("pending".into(), json!(pending));
        json_q(&out)
    }

    pub fn sync_has_pending(&self) -> bool {
        self.vault.as_ref().is_some_and(|v| v.sync_pending().map(|p| !p.is_empty()).unwrap_or(false))
    }

    pub fn sync_now(self: Pin<&mut Self>) {
        let Some(cfg) = self.vault.as_ref().and_then(load) else { return };
        self.spawn_with_handle(move |v| {
            let res = round(v, &cfg);
            record(v, &res)
        });
    }

    pub fn sync_setup(self: Pin<&mut Self>, url: &QString, account: &QString, password: &QString, invite: &QString) {
        let (url, account, invite) = (url.to_string(), account.to_string(), invite.to_string());
        let pw = Zeroizing::new(password.to_string());
        let dir = self.dir.clone();
        self.spawn_with_handle(move |v| {
            let mut setup = || -> Result<Config, pim_sync::Error> {
                let cfg = match folder_path(&url) {
                    Some(path) => Config::Folder { path },
                    None => {
                        // The server sign-in comes from the vault password, so check it is that.
                        Vault::open(&dir, &pw).map_err(|_| pim_sync::Error::Core(pim_core::Error::Decrypt))?;
                        let t = HttpTarget::new(&url, &account)?;
                        if invite.trim().is_empty() {
                            t.sign_in(&pw)?;
                        } else {
                            t.register(&invite, &pw)?;
                        }
                        Config::Server { url: url.trim().trim_end_matches('/').into(), account: account.trim().into(), token: t.token().unwrap_or_default() }
                    }
                };
                pim_sync::connect(v, cfg.target()?.as_ref())?;
                save(v, &cfg)?;
                Ok(cfg)
            };
            match setup() {
                Ok(cfg) => {
                    let res = round(v, &cfg);
                    record(v, &res)
                }
                Err(e) => Err(friendly(&e)),
            }
        });
    }

    pub fn sync_sign_in(self: Pin<&mut Self>, password: &QString) {
        let Some(Config::Server { url, account, .. }) = self.vault.as_ref().and_then(load) else { return };
        let pw = Zeroizing::new(password.to_string());
        self.spawn_with_handle(move |v| {
            let t = match HttpTarget::new(&url, &account).and_then(|t| t.sign_in(&pw).map(|()| t)) {
                Ok(t) => t,
                Err(e) => return Err(friendly(&e)),
            };
            let cfg = Config::Server { url, account, token: t.token().unwrap_or_default() };
            if let Err(e) = save(v, &cfg) {
                return Err(e.to_string());
            }
            let res = round(v, &cfg);
            record(v, &res)
        });
    }

    pub fn sync_disable(mut self: Pin<&mut Self>) {
        let Some(v) = self.vault.as_ref() else { return };
        if let Some(Config::Server { url, account, token }) = load(v) {
            // Best effort, off the UI thread: end the session on the server.
            std::thread::spawn(move || {
                if let Ok(t) = HttpTarget::with_token(&url, &account, &token) {
                    let _ = t.sign_out();
                }
            });
        }
        let _ = v.set_sync_state(CONFIG, "");
        let _ = v.set_sync_state(STATUS, "{}");
        let _ = v.set_sync_state(PENDING_AUTH, "");
        self.as_mut().bump();
    }

    pub fn join_from_server(mut self: Pin<&mut Self>, url: &QString, account: &QString, password: &QString) {
        if *self.sync_busy() || self.vault.is_some() {
            return;
        }
        let (url, account) = (url.to_string(), account.to_string());
        let pw = Zeroizing::new(password.to_string());
        let dir = self.dir.clone();
        self.as_mut().set_sync_busy(true);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let res = join(&dir, &url, &account, &pw);
            let _ = thread.queue(move |mut this: Pin<&mut qobject::Backend>| {
                this.as_mut().set_sync_busy(false);
                match res {
                    Ok((vault, msg)) => {
                        this.as_mut().opened(vault);
                        this.sync_finished(true, q(&msg), 0);
                    }
                    Err(msg) => this.sync_finished(false, q(&msg), 0),
                }
            });
        });
    }
}

/// Fetches the vault header, opens the vault with the password and pulls
/// everything. On failure nothing is left behind in `dir`.
fn join(dir: &Path, url: &str, account: &str, pw: &str) -> Result<(Vault, String), String> {
    let cfg = match folder_path(url) {
        Some(path) => Config::Folder { path },
        None => {
            let t = HttpTarget::new(url, account).map_err(|e| friendly(&e))?;
            t.sign_in(pw).map_err(|e| friendly(&e))?;
            Config::Server { url: url.trim().trim_end_matches('/').into(), account: account.trim().into(), token: t.token().unwrap_or_default() }
        }
    };
    let target = cfg.target().map_err(|e| friendly(&e))?;
    pim_sync::join(dir, target.as_ref()).map_err(|e| friendly(&e))?;
    let cleanup = || {
        let _ = std::fs::remove_file(dir.join("vault.json"));
        for f in ["pim.db", "pim.db-wal", "pim.db-shm"] {
            let _ = std::fs::remove_file(dir.join(f));
        }
    };
    let mut v = match Vault::open(dir, pw) {
        Ok(v) => v,
        Err(e) => {
            cleanup();
            return Err(match e {
                pim_core::Error::Decrypt => "Signed in, but that password doesn't open the vault on the server. If you changed the password recently, use the newest one.".into(),
                e => e.to_string(),
            });
        }
    };
    if let Err(e) = save(&v, &cfg) {
        drop(v);
        cleanup();
        return Err(e.to_string());
    }
    let res = pim_sync::sync(&mut v, target.as_ref());
    match record(&v, &res) {
        Ok(_) => {
            let n: usize = pim_core::Section::ALL.iter().map(|s| v.list(*s, false).map(|l| l.len()).unwrap_or(0)).sum();
            Ok((v, format!("Your vault is here: {} downloaded.", plural(n, "item", "items"))))
        }
        // The vault opened; a failed first round is retried by the next one.
        Err(msg) => Ok((v, format!("Signed in. The first sync didn't finish ({msg}); it will retry."))),
    }
}
