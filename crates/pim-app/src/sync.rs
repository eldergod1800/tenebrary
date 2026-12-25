//! Sync settings and rounds, shared by every front end. A front end runs
//! these on a background thread with its own vault handle (`Vault::reopen`)
//! so the screen never waits for the network. Settings live in the vault's
//! encrypted state, never in a file. (The state keys say "desktop" for
//! historical reasons; every front end uses the same ones.)

use std::path::{Path, PathBuf};

use pim_core::crypto::KdfParams;
use pim_core::Vault;
use pim_sync::{FolderTarget, HttpTarget, Seen, Target};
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
            "This sync account holds a different vault. On a device with its own vault you can only sync to an empty account; to use the account's vault here, start Tenebrary without a vault and sign in from the first screen.".into()
        }
        pim_sync::Error::PasswordChanged => "Your vault password was changed on another device. Sign in with the new one.".into(),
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
            Config::Folder { .. } => None,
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
            let msg = describe(r);
            set_status(v, json!({ "lastOk": now_ms(), "lastMessage": msg, "lastError": "", "needsSignIn": false, "unreachable": false }));
            Ok((r.clone(), msg))
        }
        Err(e) => {
            let msg = friendly(e);
            let signed_out = matches!(e, pim_sync::Error::Unauthorized | pim_sync::Error::PasswordChanged);
            let unreachable = matches!(e, pim_sync::Error::Unreachable(_));
            set_status(v, json!({ "lastError": msg, "lastErrorAt": now_ms(), "needsSignIn": signed_out, "unreachable": unreachable }));
            Err(msg)
        }
    }
}


/// Whether this vault syncs.
pub fn configured(v: &Vault) -> bool {
    load(v).is_some()
}

/// JSON {configured, kind ("server"|"folder"), url, account, lastOk (ms),
/// lastMessage, lastError, needsSignIn, unreachable, pending}.
pub fn info(v: &Vault) -> String {
    let st = status(v);
    let pending = v.sync_pending().map(|p| p.len()).unwrap_or(0);
    let mut out = match load(v) {
        Some(Config::Server { url, account, .. }) => json!({ "configured": true, "kind": "server", "url": url, "account": account }),
        Some(Config::Folder { path }) => json!({ "configured": true, "kind": "folder", "url": path.display().to_string(), "account": "" }),
        None => json!({ "configured": false }),
    };
    let o = out.as_object_mut().expect("object");
    for k in ["lastOk", "lastMessage", "lastError", "needsSignIn", "unreachable"] {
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
    if matches!(res, Err(pim_sync::Error::Unauthorized)) {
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

/// The server ended this device's session, or the password was changed on
/// another device: sign in again, then sync. With a [`Switch`], drop this
/// handle, have the app follow with [`crate::App::apply_switch`], and sync.
pub fn sign_in(v: &mut Vault, password: &str) -> (Outcome, Option<Switch>) {
    let mut cfg = match load(v) {
        Some(c) => c,
        None => return (Err("Sync isn't set up.".into()), None),
    };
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
}
