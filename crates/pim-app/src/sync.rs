//! Sync settings and rounds, shared by every front end. A front end runs
//! these on a background thread with its own vault handle (`Vault::reopen`)
//! so the screen never waits for the network. Settings live in the vault's
//! encrypted state, never in a file. (The state keys say "desktop" for
//! historical reasons; every front end uses the same ones.)

use std::path::{Path, PathBuf};

use pim_core::crypto::KdfParams;
use pim_core::Vault;
use pim_core::model::BlobRef;
use pim_sync::{FolderTarget, HttpTarget, Seen, Target, Ways, WebDavTarget};
pub use pim_sync::{Report, Switch};
use serde_json::{json, Value};

use crate::reminders::{self, Access};

const CONFIG: &str = "desktop/config";
const STATUS: &str = "desktop/status";
const PENDING_AUTH: &str = "desktop/pending-auth";
/// How far the last round read each device's log.
const SEEN: &str = "desktop/seen";
/// The reminder plan last left on the target, to leave a new one only when it changed.
const PLAN: &str = "desktop/plan";

#[derive(Clone)]
enum Config {
    Server { url: String, account: String, token: String },
    Folder { path: PathBuf },
    /// `url`: the folder found on the storage.
    WebDav { url: String, user: String, password: String, ways: Ways },
}

impl Config {
    /// Looks for the storage at an address as typed.
    fn storage(url: &str, user: &str, password: &str) -> pim_sync::Result<Config> {
        let t = WebDavTarget::find(url, user, password)?;
        Ok(Config::WebDav { url: t.address().into(), user: user.trim().into(), password: password.into(), ways: t.ways() })
    }

    fn to_json(&self) -> Value {
        match self {
            Config::Server { url, account, token } => json!({ "kind": "server", "url": url, "account": account, "token": token }),
            Config::Folder { path } => json!({ "kind": "folder", "path": path }),
            Config::WebDav { url, user, password, ways } => {
                json!({ "kind": "webdav", "url": url, "user": user, "password": password, "toPath": ways.to_path, "putNew": ways.put_new })
            }
        }
    }

    fn from_json(v: &Value) -> Option<Config> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        match s("kind")?.as_str() {
            "server" => Some(Config::Server { url: s("url")?, account: s("account")?, token: s("token").unwrap_or_default() }),
            "folder" => Some(Config::Folder { path: PathBuf::from(s("path")?) }),
            "webdav" => {
                let on = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
                let ways = Ways { to_path: on("toPath"), put_new: on("putNew") };
                Some(Config::WebDav { url: s("url")?, user: s("user")?, password: s("password")?, ways })
            }
            _ => None,
        }
    }

    fn target(&self) -> pim_sync::Result<Box<dyn Target + Send>> {
        Ok(match self {
            Config::Server { url, account, token } => Box::new(HttpTarget::with_token(url, account, token)?),
            Config::Folder { path } => Box::new(FolderTarget::new(path)?),
            Config::WebDav { url, user, password, ways } => Box::new(WebDavTarget::new(url, user, password, *ways)?),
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
            "This sync account holds a different vault. On a device with its own vault you can only sync to an empty account; to use the account's vault here, start Tenebrary without a vault and sign in from the first screen.".into()
        }
        pim_sync::Error::PasswordChanged => "Your vault password was changed on another device. Sign in with the new one.".into(),
        pim_sync::Error::NoVault => "There is no vault on this sync account yet. Set up sync from a device that has your vault first.".into(),
        pim_sync::Error::Core(pim_core::Error::Decrypt) => "Wrong password for this vault.".into(),
        pim_sync::Error::TooBig => "Your storage doesn't take files as big as one of your changes.".into(),
        pim_sync::Error::Full => "Your storage is full. Make some room there, and syncing goes on by itself.".into(),
        pim_sync::Error::Gone => {
            "The synced copy of your vault is gone. Was its folder deleted or moved, or a drive not connected? Nothing on this device is lost. If the copy is gone for good, stop syncing here and set it up again.".into()
        }
        // Already in words; no need for "sync target:" in front.
        pim_sync::Error::Target(m) => m.chars().next().map(|c| c.to_uppercase().collect::<String>() + &m[c.len_utf8()..]).unwrap_or_default(),
        other => other.to_string(),
    }
}

/// Like [`friendly`], where the password is the storage's, not the vault's.
fn friendly_storage(e: &pim_sync::Error) -> String {
    match e {
        pim_sync::Error::Unauthorized => "Your storage didn't accept that user name and password. Many services need an app password, made in their security settings.".into(),
        e => friendly(e),
    }
}

/// Which files stay here because the storage doesn't take them.
fn too_big(v: &Vault, blobs: &[BlobRef]) -> Option<String> {
    let mut names: Vec<String> = Vec::new();
    for s in pim_core::Section::ALL {
        for i in v.list(s, true).unwrap_or_default() {
            for b in Vault::blobs_of(&i).iter().filter(|b| blobs.contains(b)) {
                let file = i.body.files().into_iter().find(|(f, _)| f == b).map(|(_, n)| n).filter(|n| !n.is_empty());
                let name = file.map_or_else(|| format!("a picture in \u{201c}{}\u{201d}", i.title), |n| format!("\u{201c}{n}\u{201d}"));
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
    }
    let more = names.len().saturating_sub(3);
    names.truncate(3);
    if more > 0 {
        names.push(format!("{more} more"));
    }
    let last = names.pop()?;
    let one = names.is_empty();
    let all = if one { last } else { format!("{} and {last}", names.join(", ")) };
    Some(format!("too big for your storage, so only on this device: {all}"))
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
    if r.unreadable > 0 {
        parts.push(format!("{} on the server can't be read (damaged, or this device needs an update)", plural(r.unreadable, "change", "changes")));
    }
    if r.header_rejected {
        parts.push("the server's copy of your password settings failed its check, so this device kept its own".into());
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

/// Gives a syncing vault a new password and master key, on a background
/// handle. The server has switched when this returns; drop the handle, then
/// have the app follow with [`crate::App::apply_switch`].
pub fn change_password(v: &mut Vault, new_password: &str) -> Result<Switch, String> {
    let cfg = load(v).ok_or("Sync isn't set up.")?;
    let unchanged = |e: &pim_sync::Error| match e {
        pim_sync::Error::CantRekey => "Your sync server is too old for this: update it first. The password wasn't changed.".to_string(),
        pim_sync::Error::Unreachable(_) => format!("The password wasn't changed, because your server has to change with it: {}. If Tenebrary asks you to sign in after this, use the new password.", friendly(e)),
        _ => format!("The password wasn't changed. {}", friendly(e)),
    };
    let mut make = || -> Result<Switch, pim_sync::Error> {
        let auth = match cfg {
            Config::Server { .. } => Some(HttpTarget::new_auth(new_password)?),
            Config::Folder { .. } | Config::WebDav { .. } => None,
        };
        pim_sync::change_password(v, cfg.target()?.as_ref(), new_password, auth)
    };
    make().map_err(|e| unchanged(&e))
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
    let report = pim_sync::sync(v, target.as_ref())?;
    after_round(v, target.as_ref(), &report);
    Ok(report)
}

/// Leaves a new reminder plan if it changed. Best effort: the round itself
/// is done, and the next one tries again.
fn after_round(v: &Vault, target: &dyn Target, report: &Report) {
    let _ = v.set_sync_state(SEEN, &serde_json::to_string(&report.seen).unwrap_or_default());
    let draft = reminders::draft(v, &report.seen);
    let text = json!(draft).to_string();
    if v.sync_state(PLAN).ok().flatten().as_deref() == Some(text.as_str()) {
        return;
    }
    let Some(sealed) = reminders::seal_draft(v, &draft) else { return };
    if matches!(target.put_plan(&sealed), Ok(true)) {
        let _ = v.set_sync_state(PLAN, &text);
    }
}

/// This device's own reminder plan, sealed like the one on the server.
pub fn plan(v: &Vault) -> Option<Vec<u8>> {
    let seen: Seen = v.sync_state(SEEN).ok().flatten().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
    reminders::seal_draft(v, &reminders::draft(v, &seen))
}

/// What a phone needs to fetch and read plans while locked: the keys for
/// that alone and a token for that alone. Needs a sync server.
pub fn plan_access(v: &Vault, titles: bool) -> Result<String, String> {
    let Some(Config::Server { url, account, token }) = load(v) else {
        return Err("Set up sync with a server first.".into());
    };
    let t = HttpTarget::with_token(&url, &account, &token).and_then(|t| t.new_plan_token()).map_err(|e| friendly(&e))?;
    let t = t.ok_or("Your sync server is too old for this: update it first.")?;
    serde_json::to_string(&Access::new(v, titles, &url, &account, &t)).map_err(|e| e.to_string())
}

/// Fetches the plan with a phone's access (no vault needed). The new plan if
/// it should replace `current`, else none. `Unauthorized`: ask for new access.
pub fn plan_fetch(a: &Access, current: &[u8]) -> Result<Option<Vec<u8>>, pim_sync::Error> {
    let new = HttpTarget::with_token(&a.url, &a.account, &a.token)?.get_plan()?;
    Ok(new.filter(|n| a.accepts(current, n)))
}

pub fn is_signed_out(e: &pim_sync::Error) -> bool {
    matches!(e, pim_sync::Error::Unauthorized)
}

/// Ends a phone's access on the server.
pub fn plan_release(a: &Access) {
    let _ = HttpTarget::with_token(&a.url, &a.account, &a.token).and_then(|t| t.drop_plan_token());
}

/// Ok: what the round did and a short message; Err: a message for the user.
pub type Outcome = Result<(Report, String), String>;

fn record(v: &Vault, res: &Result<Report, pim_sync::Error>) -> Outcome {
    match res {
        Ok(r) => {
            let mut msg = describe(r);
            if let Some(big) = too_big(v, &r.too_big) {
                msg = format!("{msg}, {big}");
            }
            set_status(v, json!({ "lastOk": now_ms(), "lastMessage": msg, "lastError": "", "needsSignIn": false, "unreachable": false }));
            Ok((r.clone(), msg))
        }
        Err(e) => {
            let storage = matches!(load(v), Some(Config::WebDav { .. }));
            let msg = if storage { friendly_storage(e) } else { friendly(e) };
            let with = if storage && matches!(e, pim_sync::Error::Unauthorized) { "storage" } else { "vault" };
            let signed_out = matches!(e, pim_sync::Error::Unauthorized | pim_sync::Error::PasswordChanged);
            let unreachable = matches!(e, pim_sync::Error::Unreachable(_));
            set_status(v, json!({ "lastError": msg, "lastErrorAt": now_ms(), "needsSignIn": signed_out, "signInWith": with, "unreachable": unreachable }));
            Err(msg)
        }
    }
}


/// Whether this vault syncs.
pub fn configured(v: &Vault) -> bool {
    load(v).is_some()
}

/// JSON {configured, kind ("server"|"folder"|"webdav"), url, account, lastOk (ms),
/// lastMessage, lastError, needsSignIn, signInWith (the "vault" or "storage"
/// password), unreachable, pending}.
pub fn info(v: &Vault) -> String {
    let st = status(v);
    let pending = v.sync_pending().map(|p| p.len()).unwrap_or(0);
    let mut out = match load(v) {
        Some(Config::Server { url, account, .. }) => json!({ "configured": true, "kind": "server", "url": url, "account": account }),
        Some(Config::Folder { path }) => json!({ "configured": true, "kind": "folder", "url": path.display().to_string(), "account": "" }),
        Some(Config::WebDav { url, user, .. }) => json!({ "configured": true, "kind": "webdav", "url": url, "account": user }),
        None => json!({ "configured": false }),
    };
    let o = out.as_object_mut().expect("object");
    for k in ["lastOk", "lastMessage", "lastError", "needsSignIn", "signInWith", "unreachable"] {
        o.insert(k.into(), st.get(k).cloned().unwrap_or(Value::Null));
    }
    o.insert("pending".into(), json!(pending));
    out.to_string()
}

/// Local changes waiting to upload.
pub fn has_pending(v: &Vault) -> bool {
    v.sync_pending().map(|p| !p.is_empty()).unwrap_or(false)
}

/// One round (on a background handle).
pub fn run(v: &mut Vault) -> Outcome {
    let cfg = load(v).ok_or_else(|| "Sync isn't set up.".to_string())?;
    let res = round(v, &cfg);
    let out = record(v, &res);
    if matches!(res, Err(pim_sync::Error::Unauthorized)) && !matches!(cfg, Config::WebDav { .. }) {
        let msg = "Signed out by your server. Sign in with your vault password. If you changed it on another device, use the new one.";
        set_status(v, json!({ "lastError": msg }));
        return Err(msg.into());
    }
    out
}

/// Starts syncing this vault. `url`: https://… (then account + vault
/// password; a non-empty invite creates the account) or a folder path.
pub fn setup(v: &mut Vault, dir: &Path, url: &str, account: &str, password: &str, invite: &str) -> Outcome {
    let mut make = || -> Result<Config, pim_sync::Error> {
        let cfg = match folder_path(url) {
            Some(path) => Config::Folder { path },
            None => {
                // The server sign-in comes from the vault password, so check it is that.
                Vault::open(dir, password).map_err(|_| pim_sync::Error::Core(pim_core::Error::Decrypt))?;
                let t = HttpTarget::new(url, account)?;
                if invite.trim().is_empty() {
                    t.sign_in(password)?;
                } else {
                    t.register(invite, password)?;
                }
                Config::Server { url: url.trim().trim_end_matches('/').into(), account: account.trim().into(), token: t.token().unwrap_or_default() }
            }
        };
        pim_sync::connect(v, cfg.target()?.as_ref())?;
        save(v, &cfg)?;
        Ok(cfg)
    };
    match make() {
        Ok(cfg) => {
            let res = round(v, &cfg);
            record(v, &res)
        }
        Err(e) => Err(friendly(&e)),
    }
}

/// Starts syncing this vault through WebDAV storage. `password` is the one
/// for the storage; the vault's own stays here.
pub fn setup_storage(v: &mut Vault, url: &str, user: &str, password: &str) -> Outcome {
    let mut make = || -> Result<Config, pim_sync::Error> {
        let cfg = Config::storage(url, user, password)?;
        pim_sync::connect(v, cfg.target()?.as_ref())?;
        save(v, &cfg)?;
        Ok(cfg)
    };
    match make() {
        Ok(cfg) => {
            let res = round(v, &cfg);
            record(v, &res)
        }
        Err(e) => Err(friendly_storage(&e)),
    }
}

/// The server ended this device's session, or the password was changed on
/// another device: sign in again, then sync. With a [`Switch`], drop this
/// handle, have the app follow with [`crate::App::apply_switch`], and sync.
/// If [`info`] says `signInWith` "storage", it's the storage's new password.
pub fn sign_in(v: &mut Vault, password: &str) -> (Outcome, Option<Switch>) {
    let mut cfg = match load(v) {
        Some(c) => c,
        None => return (Err("Sync isn't set up.".into()), None),
    };
    if let (Config::WebDav { password: old, .. }, Some("storage")) = (&mut cfg, status(v)["signInWith"].as_str()) {
        *old = password.into();
        let res = round(v, &cfg);
        if !matches!(res, Err(pim_sync::Error::Unauthorized)) {
            if let Err(e) = save(v, &cfg) {
                return (Err(e.to_string()), None);
            }
        }
        return (record(v, &res), None);
    }
    let mut make = || -> Result<Option<Switch>, pim_sync::Error> {
        if let Config::Server { url, account, token } = &mut cfg {
            let t = HttpTarget::new(url, account)?;
            t.sign_in(password)?;
            *token = t.token().unwrap_or_default();
            save(v, &cfg)?;
        }
        pim_sync::receive(v, cfg.target()?.as_ref(), password)
    };
    match make() {
        Ok(Some(s)) => {
            let r = Ok(Report { header_updated: true, ..Default::default() });
            (record(v, &r), Some(s))
        }
        Ok(None) => {
            let res = round(v, &cfg);
            (record(v, &res), None)
        }
        Err(e) => (Err(friendly(&e)), None),
    }
}

/// Stops syncing on this device (data stays). Ends the server session in
/// the background, best effort.
pub fn disable(v: &Vault) {
    if let Some(Config::Server { url, account, token }) = load(v) {
        std::thread::spawn(move || {
            if let Ok(t) = HttpTarget::with_token(&url, &account, &token) {
                let _ = t.sign_out();
            }
        });
    }
    let _ = v.set_sync_state(CONFIG, "");
    let _ = v.set_sync_state(STATUS, "{}");
    let _ = v.set_sync_state(PENDING_AUTH, "");
}

/// A new device: fetches the vault from where it syncs, opens it and gets
/// everything. On failure nothing is left behind in `dir`.
pub fn join(dir: &Path, url: &str, account: &str, pw: &str) -> Result<(Vault, String), String> {
    let cfg = match folder_path(url) {
        Some(path) => Config::Folder { path },
        None => {
            let t = HttpTarget::new(url, account).map_err(|e| friendly(&e))?;
            t.sign_in(pw).map_err(|e| friendly(&e))?;
            Config::Server { url: url.trim().trim_end_matches('/').into(), account: account.trim().into(), token: t.token().unwrap_or_default() }
        }
    };
    join_with(dir, cfg, pw)
}

/// Like [`join`], from WebDAV storage. `pw` is the vault's password.
pub fn join_storage(dir: &Path, url: &str, user: &str, storage_password: &str, pw: &str) -> Result<(Vault, String), String> {
    join_with(dir, Config::storage(url, user, storage_password).map_err(|e| friendly_storage(&e))?, pw)
}

/// The browser version: like [`join`], but it goes on as the device it was on
/// earlier visits. `before`: JSON from [`browser_device`], or "". Nothing
/// counts as signed in until everything has arrived.
pub fn join_browser(dir: &Path, url: &str, account: &str, pw: &str, before: &str) -> Result<Vault, String> {
    let t = HttpTarget::new(url, account).map_err(|e| friendly(&e))?;
    t.sign_in(pw).map_err(|e| friendly(&e))?;
    let run = || -> Result<Vault, pim_sync::Error> {
        pim_sync::join(dir, &t)?;
        let mut v = Vault::open(dir, pw)?;
        let before: Option<(uuid::Uuid, u64)> = serde_json::from_str(before).ok();
        let r = pim_sync::resume(&mut v, &t, before)?;
        save(&v, &Config::Server { url: url.into(), account: account.trim().into(), token: t.token().unwrap_or_default() })?;
        let _ = record(&v, &Ok(r.clone()));
        v.set_sync_state(SEEN, &serde_json::to_string(&r.seen).unwrap_or_default())?;
        Ok(v)
    };
    run().map_err(|e| {
        let _ = t.sign_out();
        let _ = pim_core::disk::remove_dir_all(dir);
        friendly(&e)
    })
}

/// What a browser keeps between visits: its device id and how many records
/// it has sent. Says nothing about you or the vault.
pub fn browser_device(v: &Vault) -> String {
    let seen: Seen = v.sync_state(SEEN).ok().flatten().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
    let id = v.device_id();
    json!([id, seen.get(&id).copied().unwrap_or(0)]).to_string()
}

/// Fetches an attachment that isn't here yet.
pub fn fetch_blob(v: &mut Vault, blob: &str) -> Result<(), String> {
    let cfg = load(v).ok_or("Sync isn't set up.")?;
    let t = cfg.target().map_err(|e| friendly(&e))?;
    match pim_sync::fetch_blob(v, t.as_ref(), &BlobRef(blob.into())) {
        Ok(true) => Ok(()),
        Ok(false) => Err("This file isn't on the server yet. Sync the device that has it.".into()),
        Err(e) => Err(friendly(&e)),
    }
}

/// Ends this device's session and waits for it.
pub fn end_session(v: &Vault) {
    if let Some(Config::Server { url, account, token }) = load(v) {
        let _ = HttpTarget::with_token(&url, &account, &token).and_then(|t| t.sign_out());
    }
}

fn join_with(dir: &Path, cfg: Config, pw: &str) -> Result<(Vault, String), String> {
    let target = cfg.target().map_err(|e| friendly(&e))?;
    pim_sync::join(dir, target.as_ref()).map_err(|e| friendly(&e))?;
    let cleanup = || {
        let _ = pim_core::disk::remove_file(dir.join("vault.json"));
        for f in ["pim.db", "pim.db-wal", "pim.db-shm"] {
            let _ = pim_core::disk::remove_file(dir.join(f));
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
    if let Ok(r) = &res {
        after_round(&v, target.as_ref(), r);
    }
    match record(&v, &res) {
        Ok(_) => {
            let n: usize = pim_core::Section::ALL.iter().map(|s| v.list(*s, false).map(|l| l.len()).unwrap_or(0)).sum();
            Ok((v, format!("Your vault is here: {} downloaded.", plural(n, "item", "items"))))
        }
        // The vault opened; a failed first round is retried by the next one.
        Err(msg) => Ok((v, format!("Signed in. The first sync didn't finish ({msg}); it will retry."))),
    }
}


#[cfg(test)]
#[path = "../../pim-sync/src/dav_server.rs"]
mod dav_server;

#[cfg(test)]
mod tests {
    use super::*;

    /// The phone's "not synced" warning reads these two fields.
    #[test]
    fn a_server_that_does_not_answer_is_reported_until_a_round_works() {
        let dir = std::env::temp_dir().join(format!("pim-app-sync-{}-{}", std::process::id(), now_ms()));
        let mut v = Vault::create_with_kdf(dir.join("vault"), "test-password", KdfParams::insecure_for_tests()).unwrap();
        // Port 9 on this machine: nothing listens there.
        save(&v, &Config::Server { url: "http://127.0.0.1:9".into(), account: "me".into(), token: "t".into() }).unwrap();
        assert!(run(&mut v).is_err());
        let i: Value = serde_json::from_str(&info(&v)).unwrap();
        assert_eq!(i["unreachable"], json!(true));
        assert!(i["lastError"].as_str().unwrap().starts_with("can't reach the server"), "{i}");
        assert_eq!(i["needsSignIn"], json!(false));

        // The next round that works clears it.
        save(&v, &Config::Folder { path: dir.join("target") }).unwrap();
        run(&mut v).unwrap();
        let i: Value = serde_json::from_str(&info(&v)).unwrap();
        assert_eq!((&i["unreachable"], &i["lastError"]), (&json!(false), &json!("")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_new_password_through_the_app() {
        let base = std::env::temp_dir().join(format!("pim-app-pw-{}-{}", std::process::id(), now_ms()));
        let (old, new) = ("the first password", "the second password");
        let mut a = crate::App::new(base.join("a"), base.join("cache"));
        a.set_vault(Vault::create_with_kdf(base.join("a"), old, KdfParams::insecure_for_tests()).unwrap());
        let folder = base.join("target").display().to_string();
        let mut h = a.background_handle().unwrap();
        setup(&mut h, &base.join("a"), &folder, "", old, "").unwrap();
        drop(h);
        let (v, _) = join(&base.join("b"), &folder, "", old).unwrap();
        let mut b = crate::App::new(base.join("b"), base.join("cache"));
        b.set_vault(v);

        assert!(a.change_password("wrong password", new).is_err());
        a.change_password(old, new).unwrap();
        assert!(a.check_password(new) && !a.check_password(old));
        let mut h = a.background_handle().unwrap();
        run(&mut h).unwrap();
        drop(h);

        let mut h = b.background_handle().unwrap();
        assert!(run(&mut h).unwrap_err().contains("changed on another device"));
        assert!(b.sync_info().contains("\"needsSignIn\":true"));
        let (out, s) = sign_in(&mut h, old);
        assert!(out.is_err() && s.is_none());
        let (out, s) = sign_in(&mut h, new);
        assert!(out.is_ok());
        drop(h);
        b.apply_switch(&s.unwrap()).unwrap();
        assert!(b.check_password(new) && !b.check_password(old));
        assert!(b.sync_info().contains("\"needsSignIn\":false"));
        let mut h = b.background_handle().unwrap();
        run(&mut h).unwrap();
        let _ = std::fs::remove_dir_all(base);
    }
    #[test]
    fn storage_through_the_app() {
        use std::sync::atomic::Ordering::Relaxed;
        let base = std::env::temp_dir().join(format!("pim-app-dav-{}-{}", std::process::id(), now_ms()));
        let faults = std::sync::Arc::new(dav_server::Faults { max: 50_000.into(), ..Default::default() });
        let url = dav_server::serve(base.join("storage"), faults.clone());
        let mut a = Vault::create_with_kdf(base.join("a"), "vault password", KdfParams::insecure_for_tests()).unwrap();
        assert!(setup_storage(&mut a, &url, "me", "wrong").unwrap_err().contains("app password"));
        assert!(!configured(&a), "nothing is set up yet");

        let mut n = pim_core::Item::new(pim_core::Section::Note, "Trip");
        let blob = a.put_blob(&[3; 60_000]).unwrap();
        n.body.blocks.push(pim_core::model::Block::File { blob, name: "map.pdf".into() });
        a.put(&mut n).unwrap();
        let (r, msg) = setup_storage(&mut a, &url, " me ", "storage-pw").unwrap();
        assert_eq!(r.sent, 1);
        assert_eq!(msg, "Sent 1 change, too big for your storage, so only on this device: \u{201c}map.pdf\u{201d}");
        let i = info(&a);
        assert!(i.contains("\"kind\":\"webdav\"") && i.contains("\"account\":\"me\"") && !i.contains("storage-pw"), "{i}");

        // Another device; the vault's password isn't the storage's.
        assert!(join_storage(&base.join("b"), &url, "me", "storage-pw", "storage-pw").is_err());
        assert!(!base.join("b/vault.json").exists());
        faults.max.store(0, Relaxed);
        let (mut b, _) = join_storage(&base.join("b"), &url, "me", "storage-pw", "vault password").unwrap();
        assert_eq!(b.get(n.id).unwrap().title, "Trip");

        // The storage's password changed: only that one is asked for.
        let Some(Config::WebDav { url: at, user, ways, .. }) = load(&b) else { panic!() };
        save(&b, &Config::WebDav { url: at, user, password: "old".into(), ways }).unwrap();
        assert!(run(&mut b).unwrap_err().contains("Your storage didn't accept"));
        assert!(info(&b).contains("\"signInWith\":\"storage\""));
        assert!(sign_in(&mut b, "vault password").0.is_err());
        assert!(sign_in(&mut b, "storage-pw").0.is_ok());
        assert!(run(&mut b).is_ok() && info(&b).contains("\"needsSignIn\":false"));

        // The vault's password changed on A: that one is asked for.
        change_password(&mut a, "new vault password").unwrap().apply(&mut a).unwrap();
        run(&mut a).unwrap();
        assert!(run(&mut b).unwrap_err().contains("changed on another device"));
        assert!(info(&b).contains("\"signInWith\":\"vault\""));
        let (out, s) = sign_in(&mut b, "new vault password");
        assert!(out.is_ok());
        s.unwrap().apply(&mut b).unwrap();
        run(&mut b).unwrap();
        let _ = std::fs::remove_dir_all(base);
    }
}
