//! Sync engine for pim.
//!
//! A sync target holds only ciphertext, laid out as:
//!
//! ```text
//! header                 the vault header (wrapped master key + key slots),
//!                        so a new device can sign in with the password
//! log/<device>/<seq>     each device's records, numbered 1, 2, …; the device
//!                        itself removes superfluous ones (see [`tidy`])
//! blobs/<name>           attachments, named by a keyed hash; removed a while
//!                        after the last use (see [`clean`])
//! ```
//!
//! One [`sync`] round: fetch the header (take a newer one that is genuine),
//! read every other device's new records and merge them, fetch missing attachments, then upload
//! this device's pending changes (attachments first, then records, then the
//! header if the password or security keys changed).

mod folder;
#[cfg(feature = "http")]
mod http;
mod leftover;
#[cfg(feature = "http")]
mod net;
mod tidy;
#[cfg(all(feature = "webdav", not(target_family = "wasm")))]
mod webdav;
#[cfg(all(feature = "webdav", target_family = "wasm"))]
#[path = "webdav_none.rs"]
mod webdav;

pub use folder::FolderTarget;
#[cfg(feature = "http")]
pub use http::HttpTarget;
pub use leftover::{clean, Cleaned, FRESH};
pub use tidy::tidy;
#[cfg(feature = "webdav")]
pub use webdav::{Ways, WebDavTarget};

use pim_core::model::BlobRef;
use pim_core::rotate::Rotation;
use pim_core::store::{HeaderCheck, Vault};
use pim_core::sync::{Envelope, Record, Version};
use pim_core::Hlc;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Core(#[from] pim_core::Error),
    #[error("i/o: {0}")]
    Io(#[from] std::io::Error),
    /// A record with this number already exists on the target.
    #[error("record already exists")]
    Exists,
    #[error("sign-in failed")]
    Unauthorized,
    #[error("the sync target holds a different vault")]
    WrongVault,
    /// The vault's key was replaced elsewhere: this device needs the new
    /// password (see [`receive`]).
    #[error("the vault password was changed on another device")]
    PasswordChanged,
    #[error("the sync target can't replace a vault's key")]
    CantRekey,
    #[error("the sync target has no vault yet")]
    NoVault,
    /// No answer: offline, a VPN is off, or the server is down.
    #[error("can't reach the server: {0}")]
    Unreachable(String),
    /// The target takes no file this big.
    #[error("the file is too big for the sync target")]
    TooBig,
    #[error("the sync target has no space left")]
    Full,
    /// Everything this vault put there has disappeared.
    #[error("the synced copy of your vault is gone (was its folder deleted or moved, or a drive not mounted?). Nothing on this device is lost. If it's gone for good, stop syncing and set it up again")]
    Gone,
    #[error("sync target: {0}")]
    Target(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// A place records are kept: a folder, pim-server or WebDAV storage.
/// Every byte passed in or out is already encrypted.
pub trait Target {
    /// Identifies the target, so cursors from one aren't used on another.
    fn id(&self) -> String;
    fn get_header(&self) -> Result<Option<Vec<u8>>>;
    fn put_header(&self, bytes: &[u8]) -> Result<()>;
    /// Devices that have written records.
    fn devices(&self) -> Result<Vec<Uuid>>;
    /// Records of `device` numbered above `after`, in order, at most `limit`.
    fn read_log(&self, device: Uuid, after: u64, limit: usize) -> Result<Vec<(u64, Vec<u8>)>>;
    /// Writes record `seq` for `device`. Must fail with [`Error::Exists`]
    /// if that number is taken, never overwrite.
    fn append(&self, device: Uuid, seq: u64, bytes: &[u8]) -> Result<()>;
    /// Removes records from `device`'s log; the numbers aren't used again.
    /// Must refuse the last one. `false`: can't do that (an older server). An
    /// empty list asks whether it can.
    fn remove_records(&self, _device: Uuid, _seqs: &[u64]) -> Result<bool> {
        Ok(false)
    }
    /// Whether it's there. Asking counts as using it: [`Target::remove_blobs`]
    /// leaves it alone for a day ([`FRESH`]).
    fn has_blob(&self, name: &str) -> Result<bool>;
    /// Does nothing if it's there already, but counts as using it, too.
    fn put_blob(&self, name: &str, bytes: &[u8]) -> Result<()>;
    fn get_blob(&self, name: &str) -> Result<Option<Vec<u8>>>;
    /// The names of all attachments. `None`: can't tell (an older server).
    fn blobs(&self) -> Result<Option<Vec<String>>> {
        Ok(None)
    }
    /// Removes attachments, except those used in the last day. How many went.
    fn remove_blobs(&self, _names: &[String]) -> Result<usize> {
        Ok(0)
    }
    /// Attachments are fetched when they're opened ([`fetch_blob`]), not all
    /// at once: for a browser, which starts empty every time.
    fn blobs_on_demand(&self) -> bool {
        false
    }
    /// Which of the vault's master keys this device uses. A target refuses
    /// (or hides) records of any other.
    fn set_epoch(&self, _epoch: u32) {}
    /// Clears the holding area for [`Target::stage`].
    /// [`Error::CantRekey`]: this target doesn't support it.
    fn start_rekey(&self) -> Result<()> {
        Err(Error::CantRekey)
    }
    /// Puts a record aside for [`Target::commit_rekey`].
    fn stage(&self, _device: Uuid, _seq: u64, _bytes: &[u8]) -> Result<()> {
        Err(Error::CantRekey)
    }
    /// In one step: the staged records become the only ones, and the header
    /// and sign-in change. `false`, and nothing changes, if a device wrote
    /// something `seen` doesn't include.
    fn commit_rekey(&self, _r: &Rekey) -> Result<bool> {
        Err(Error::CantRekey)
    }
    /// Replaces the sealed reminder plan. `false`: this target has no place
    /// for one (an older server).
    fn put_plan(&self, _bytes: &[u8]) -> Result<bool> {
        Ok(false)
    }
}

/// Replaces everything on a target by the same vault under a new key.
pub struct Rekey<'a> {
    pub header: &'a [u8],
    /// The device id the staged records are under, and how many they are.
    pub device: Uuid,
    pub records: u64,
    /// The only attachments to keep.
    pub blobs: Vec<String>,
    /// The state of the target that the staged records include.
    pub seen: &'a Seen,
    /// The account's new sign-in, for a server.
    pub auth: Option<(pim_core::crypto::KdfParams, [u8; 32])>,
}

/// What one sync round did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    pub sent: usize,
    pub received: usize,
    /// Received records that changed something here.
    pub changed: usize,
    pub conflicts: usize,
    pub blobs_up: usize,
    pub blobs_down: usize,
    /// Attachments an item refers to that the target doesn't have (yet).
    pub blobs_missing: usize,
    /// Attachments that are too big for the target: they stay on this device.
    pub too_big: Vec<BlobRef>,
    /// The password or security keys were updated from another device.
    pub header_updated: bool,
    /// The target's vault header didn't pass the check and was ignored.
    pub header_rejected: bool,
    /// Records on the target that this device can't read. The rest syncs.
    pub unreadable: usize,
    /// Superfluous records of this device removed from the target.
    pub tidied: usize,
    /// Attachments nothing used any more, removed from the target.
    pub blobs_removed: usize,
    /// How far this device has read each device's log, its own included.
    pub seen: Seen,
}

/// Per device, the last record taken into account.
pub type Seen = std::collections::BTreeMap<Uuid, u64>;

const PAGE: usize = 500;

fn key(target: &dyn Target, k: &str) -> String {
    format!("{}/{k}", target.id())
}

fn state_u64(vault: &Vault, target: &dyn Target, k: &str) -> Result<u64> {
    Ok(vault.sync_state(&key(target, k))?.and_then(|v| v.parse().ok()).unwrap_or(0))
}

fn set_state_u64(vault: &Vault, target: &dyn Target, k: &str, v: u64) -> Result<()> {
    Ok(vault.set_sync_state(&key(target, k), &v.to_string())?)
}

/// Starts syncing a vault to a target for the first time. Fails with
/// [`Error::WrongVault`] if the target already holds another vault.
pub fn connect(vault: &mut Vault, target: &dyn Target) -> Result<()> {
    match target.get_header()? {
        Some(h) if Vault::header_vault_id(&h)? != vault.vault_id() => return Err(Error::WrongVault),
        _ => {}
    }
    vault.reset_sync_state()?;
    vault.mark_all_unsynced()?;
    Ok(())
}

/// Signing in on a new device: copies the vault header from the target into
/// an empty `dir`. Afterwards open the vault with the password (or a
/// security key) and run [`sync`] to fetch everything.
pub fn join(dir: &std::path::Path, target: &dyn Target) -> Result<Uuid> {
    let h = target.get_header()?.ok_or(Error::NoVault)?;
    Ok(Vault::adopt_header(dir, &h)?)
}

/// After [`join`] and opening the vault, for a device that keeps nothing but
/// its id between visits (a browser): reads everything, its own earlier
/// records included, then goes on under that id. A device per visit would
/// leave the target with ever more logs for everyone to read.
///
/// `before`: the id and the number of its last record, from
/// [`Report::seen`]. Only one copy may use an id at a time.
pub fn resume(vault: &mut Vault, target: &dyn Target, before: Option<(Uuid, u64)>) -> Result<Report> {
    let mut report = Report::default();
    target.set_epoch(vault.epoch());
    // Under the new vault's own id its earlier log is one like any other.
    pull(vault, target, &mut report)?;
    let mut seq = 0;
    if let Some((id, last)) = before {
        let there = state_u64(vault, target, &format!("cursor/{id}"))?;
        // Fewer than it wrote (the server is an older copy, or has a new
        // key): others may have read those numbers and would skip them. Then
        // it's a new device.
        if there >= last {
            vault.take_device_id(id)?;
            seq = there;
        }
    }
    set_state_u64(vault, target, "seq", seq)?;
    report.seen.insert(vault.device_id(), seq);
    Ok(report)
}

/// Fetches one attachment, unless it's here. `false`: the target lacks it.
pub fn fetch_blob(vault: &mut Vault, target: &dyn Target, b: &BlobRef) -> Result<bool> {
    if vault.has_blob(b) {
        return Ok(true);
    }
    target.set_epoch(vault.epoch());
    let Some(bytes) = target.get_blob(&vault.blob_remote_name(b))? else { return Ok(false) };
    vault.put_sealed_blob(b, &bytes)?;
    Ok(true)
}

/// The target switched to a new key; [`Switch::apply`] makes this device follow.
pub struct Switch {
    rotation: Rotation,
    uploaded: Option<(String, u64)>,
    /// Attachments were too big: look at them again under the new key.
    too_big: bool,
}

impl Switch {
    /// Needs the only open handle on the vault. If it fails, unlocking with
    /// the new password finishes it.
    pub fn apply(&self, vault: &mut Vault) -> Result<()> {
        vault.rotate(&self.rotation, self.uploaded.as_ref().map(|(t, n)| (t.as_str(), *n)))?;
        if self.too_big {
            vault.set_blobs_recheck(true)?;
        }
        Ok(())
    }
}

/// Changes the vault's password and master key: puts everything on the
/// target again under the new key, then switches the target in one step. An
/// error means nothing changed, except [`Error::Unreachable`] from the very
/// last step, when the answer was lost and can't be asked for.
pub fn change_password(vault: &mut Vault, target: &dyn Target, new_password: &str, auth: Option<(pim_core::crypto::KdfParams, [u8; 32])>) -> Result<Switch> {
    rekey(vault, target, &|v| Ok(v.new_rotation(new_password)?), auth)
}

fn rekey(vault: &mut Vault, target: &dyn Target, make: &dyn Fn(&Vault) -> Result<Rotation>, auth: Option<(pim_core::crypto::KdfParams, [u8; 32])>) -> Result<Switch> {
    target.set_epoch(vault.epoch());
    target.start_rekey()?;
    for _ in 0..4 {
        let report = sync(vault, target)?;
        if report.unreadable > 0 || report.header_rejected {
            return Err(Error::Target("some of what the server holds can't be read here, and would be lost. Update Tenebrary on this device and sync first".into()));
        }
        let rotation = make(vault)?;
        target.start_rekey()?;
        let mut blobs = Vec::new();
        let mut too_big = false;
        for b in vault.used_blobs()? {
            // A damaged one can't be saved by this device; another may have it.
            let Ok(data) = vault.get_blob(&b) else { continue };
            let name = rotation.blob_remote_name(&b);
            match target.put_blob(&name, &rotation.seal_blob(&b, &data)) {
                Ok(()) => blobs.push(name),
                Err(Error::TooBig) => too_big = true,
                Err(e) => return Err(e),
            }
        }
        let mut records = 0;
        for r in vault.sync_snapshot()? {
            records += 1;
            target.stage(rotation.device(), records, &rotation.seal_record(&r)?)?;
        }
        let commit = Rekey { header: rotation.header(), device: rotation.device(), records, blobs, seen: &report.seen, auth: auth.clone() };
        let done = match target.commit_rekey(&commit) {
            // Did it happen, and only the answer got lost?
            Err(e @ (Error::Unreachable(_) | Error::Io(_))) => match target.get_header() {
                Ok(h) if h.as_deref() == Some(rotation.header()) => true,
                Ok(_) => return Err(Error::Target("the connection dropped, so the password wasn't changed. Try again".into())),
                Err(_) => return Err(e),
            },
            r => r?,
        };
        if done {
            return Ok(Switch { rotation, uploaded: Some((target.id(), records)), too_big });
        }
        // Another device wrote something meanwhile: take that in first.
    }
    Err(Error::Target("your other devices kept syncing meanwhile. Try again in a minute".into()))
}

/// The key was replaced on another device: gets the new one with the new
/// password. `None`: nothing was replaced.
pub fn receive(vault: &Vault, target: &dyn Target, new_password: &str) -> Result<Option<Switch>> {
    let Some(h) = target.get_header()? else { return Ok(None) };
    if Vault::header_vault_id(&h)? != vault.vault_id() {
        return Err(Error::WrongVault);
    }
    if vault.check_remote_header(&h)? != HeaderCheck::Rotated {
        return Ok(None);
    }
    Ok(Some(Switch { rotation: vault.receive_rotation(&h, new_password)?, uploaded: None, too_big: false }))
}

/// Attachments the target refused for their size, and the day of the last
/// try: it's worth another one a day later (the limit may have changed).
#[derive(Default, Serialize, Deserialize)]
struct TooBig {
    day: u64,
    blobs: Vec<String>,
}

impl TooBig {
    fn load(vault: &Vault, target: &dyn Target) -> Result<TooBig> {
        state_json(vault, target, "too-big")
    }

    fn still_used(&self, vault: &Vault) -> Result<Vec<BlobRef>> {
        if self.blobs.is_empty() {
            return Ok(Vec::new());
        }
        Ok(vault.referenced_blobs()?.into_iter().filter(|b| self.blobs.contains(&b.0)).collect())
    }
}

/// `false`: too big for the target. That is noted, and the rest goes on.
pub(crate) fn send_blob(vault: &Vault, target: &dyn Target, b: &BlobRef, name: &str) -> Result<bool> {
    let mut known = TooBig::load(vault, target)?;
    let today = Hlc::now_millis() / 86_400_000;
    let refused = known.blobs.contains(&b.0);
    if refused && known.day == today {
        return Ok(false);
    }
    let sent = match target.put_blob(name, &vault.blob_sealed(b)?) {
        Ok(()) => true,
        Err(Error::TooBig) => false,
        Err(e) => return Err(e),
    };
    if refused || !sent {
        known.blobs.retain(|x| *x != b.0);
        if !sent {
            known.blobs.push(b.0.clone());
            known.day = today;
        }
        set_state_json(vault, target, "too-big", &known)?;
    }
    Ok(sent)
}

/// Puts back attachments that only this device has.
fn recheck_blobs(vault: &Vault, target: &dyn Target, report: &mut Report) -> Result<()> {
    if !vault.blobs_recheck()? {
        return Ok(());
    }
    for b in vault.used_blobs()? {
        let name = vault.blob_remote_name(&b);
        if !target.has_blob(&name)? && send_blob(vault, target, &b, &name)? {
            report.blobs_up += 1;
        }
    }
    Ok(vault.set_blobs_recheck(false)?)
}

/// One full sync round.
pub fn sync(vault: &mut Vault, target: &dyn Target) -> Result<Report> {
    let mut report = Report::default();
    target.set_epoch(vault.epoch());

    // Header first: refuse another vault; take a newer password/keys.
    let had_header = key(target, "header");
    let header = target.get_header()?;
    match &header {
        // Going on would start over with only what is new.
        None if vault.sync_state(&had_header)?.is_some() => return Err(Error::Gone),
        None => {}
        Some(_) => vault.set_sync_state(&had_header, "1")?,
    }
    if let Some(h) = header {
        // One that can't be read at all is rejected below.
        if Vault::header_vault_id(&h).is_ok_and(|id| id != vault.vault_id()) {
            return Err(Error::WrongVault);
        }
        match vault.check_remote_header(&h)? {
            HeaderCheck::Kept => {}
            HeaderCheck::Taken => report.header_updated = true,
            HeaderCheck::Rejected => report.header_rejected = true,
            HeaderCheck::Rotated => return Err(Error::PasswordChanged),
            HeaderCheck::Outdated => {
                return Err(Error::Target("it holds an old copy from before your last password change (was the server restored from a backup?)".into()))
            }
        }
    }

    pull(vault, target, &mut report)?;
    if !push(vault, target, &mut report)? {
        pull(vault, target, &mut report)?;
        if !push(vault, target, &mut report)? {
            return Err(Error::Target("it keeps refusing this device's records".into()));
        }
    }
    report.seen.insert(vault.device_id(), state_u64(vault, target, "seq")?);
    recheck_blobs(vault, target, &mut report)?;
    report.too_big = TooBig::load(vault, target)?.still_used(vault)?;

    if vault.header_dirty()? {
        target.put_header(&vault.header_bytes()?)?;
        vault.header_uploaded()?;
        vault.set_sync_state(&had_header, "1")?;
    }
    report.tidied = tidy::if_due(vault, target);
    if !target.blobs_on_demand() {
        leftover::if_due(vault, target, &mut report);
    }
    Ok(report)
}

/// Records that couldn't be read, to try again later.
#[derive(Default, Serialize, Deserialize)]
struct Unread {
    /// App version and day of the last try.
    tried: String,
    records: Vec<(Uuid, u64)>,
}

/// When a try is worth repeating: after an update (the record may come from
/// a newer version), and once a day (it may have been repaired).
fn try_stamp() -> String {
    format!("{}/{}", env!("CARGO_PKG_VERSION"), pim_core::Hlc::now_millis() / 86_400_000)
}

fn state_json<T: Default + serde::de::DeserializeOwned>(vault: &Vault, target: &dyn Target, k: &str) -> Result<T> {
    Ok(vault.sync_state(&key(target, k))?.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
}

fn set_state_json<T: Serialize>(vault: &Vault, target: &dyn Target, k: &str, v: &T) -> Result<()> {
    let j = serde_json::to_string(v).map_err(pim_core::Error::from)?;
    Ok(vault.set_sync_state(&key(target, k), &j)?)
}

/// Opens a record from `device`'s log. `None`: damaged, altered, moved from
/// another log, or written by a newer version of the app.
fn open(vault: &Vault, device: Uuid, sealed: &[u8]) -> Option<Envelope> {
    vault.open_record(sealed).ok().filter(|e| e.device == device)
}

/// When a record was written, as far as it says.
fn written(r: &Record) -> Hlc {
    match r {
        Record::Item { item, .. } => item.updated,
        Record::Meta { hlc, .. } => *hlc,
        Record::Purge { version, .. } => version.as_ref().map(|v| v.latest()).unwrap_or_default(),
    }
}

fn pull(vault: &mut Vault, target: &dyn Target, report: &mut Report) -> Result<()> {
    let me = vault.device_id();
    let mut logs: Vec<VecDeque<Envelope>> = Vec::new();
    let mut cursors: Vec<(Uuid, u64)> = Vec::new();

    let mut unread: Unread = state_json(vault, target, "unread")?;
    let stamp = try_stamp();
    if !unread.records.is_empty() && unread.tried != stamp {
        let mut still = Vec::new();
        for (device, seq) in std::mem::take(&mut unread.records) {
            let page = target.read_log(device, seq - 1, 1)?;
            match page.first() {
                // Its device replaced it by a later record and removed it.
                Some((s, _)) if *s > seq => {}
                Some((_, b)) => match open(vault, device, b) {
                    Some(env) => logs.push([env].into()),
                    None => still.push((device, seq)),
                },
                None => still.push((device, seq)),
            }
        }
        unread.records = still;
    }
    unread.tried = stamp;

    for device in target.devices()? {
        // Our own log holds nothing new.
        if device == me {
            continue;
        }
        let cursor_key = format!("cursor/{device}");
        let mut cursor = state_u64(vault, target, &cursor_key)?;
        let mut log = VecDeque::new();
        loop {
            let page = target.read_log(device, cursor, PAGE)?;
            let full = page.len() >= PAGE;
            for (seq, sealed) in page {
                if seq <= cursor {
                    return Err(Error::Target("it sent records out of order".into()));
                }
                cursor = seq;
                match open(vault, device, &sealed) {
                    Some(env) => log.push_back(env),
                    None if unread.records.len() < 1000 => unread.records.push((device, seq)),
                    None => {}
                }
            }
            if !full {
                break;
            }
        }
        logs.push(log);
        cursors.push((device, cursor));
    }

    // A deletion from before 0.2.10 doesn't say what it knew of: everything
    // from that time about the same item.
    let mut old: HashMap<Uuid, Hlc> = HashMap::new();
    for env in logs.iter().flatten() {
        if let Record::Item { item, version: None, .. } = &env.record {
            let e = old.entry(item.id).or_default();
            *e = (*e).max(item.updated);
        }
    }

    // Oldest first across all logs: versions then mostly build on each
    // other, which gives merges a common base.
    while let Some(log) = logs.iter_mut().filter(|l| !l.is_empty()).min_by_key(|l| written(&l[0].record)) {
        let Some(mut env) = log.pop_front() else { break };
        if let Record::Purge { id, version: v @ None } = &mut env.record {
            *v = Some(Version::floor(old.get(id).copied().unwrap_or_default()));
        }
        let applied = vault.apply_remote(env)?;
        report.received += 1;
        report.changed += applied.changed as usize;
        report.conflicts += applied.conflict as usize;
    }

    // Only now: if this round is cut short, the next one reads them again.
    set_state_json(vault, target, "unread", &unread)?;
    for (device, cursor) in cursors {
        set_state_u64(vault, target, &format!("cursor/{device}"), cursor)?;
        report.seen.insert(device, cursor);
    }
    report.unreadable = unread.records.len();
    fetch_blobs(vault, target, report)
}

/// Fetches attachments. Those the target doesn't have (or has damaged)
/// are tried again next round. Whatever the items here use and this device lacks, looked up anew each
/// round: a list of what is still missing could get lost.
fn fetch_blobs(vault: &mut Vault, target: &dyn Target, report: &mut Report) -> Result<()> {
    report.blobs_missing = 0;
    if target.blobs_on_demand() {
        return Ok(());
    }
    for b in vault.referenced_blobs()? {
        if vault.has_blob(&b) {
            continue;
        }
        let got = target.get_blob(&vault.blob_remote_name(&b))?;
        if got.is_some_and(|bytes| vault.put_sealed_blob(&b, &bytes).is_ok()) {
            report.blobs_down += 1;
        } else {
            report.blobs_missing += 1;
        }
    }
    Ok(())
}

/// Remembered before a record is sent: if the answer gets lost, the next
/// round recognizes it on the target.
#[derive(Default, Serialize, Deserialize)]
struct Sending {
    seq: u64,
    hash: String,
}

/// Someone else wrote under this device id after record `seq`: this copy was
/// restored from a backup, or cloned. Become a new device, and read what the
/// other one wrote since they parted.
fn part_ways(vault: &mut Vault, target: &dyn Target, seq: u64) -> Result<()> {
    let old = vault.device_id();
    vault.new_device_id()?;
    set_state_u64(vault, target, &format!("cursor/{old}"), seq)?;
    set_state_u64(vault, target, "seq", 0)
}

/// `false`: this device had to take a new id; read the target again, then
/// push again.
fn push(vault: &mut Vault, target: &dyn Target, report: &mut Report) -> Result<bool> {
    let mut seq = state_u64(vault, target, "seq")?;
    let sending: Sending = state_json(vault, target, "sending")?;
    if sending.seq == seq + 1 {
        let page = target.read_log(vault.device_id(), seq, 1)?;
        if let Some((s, bytes)) = page.first().filter(|(s, b)| *s == sending.seq && pim_core::crypto::fingerprint(b) == sending.hash) {
            seq = *s;
            set_state_u64(vault, target, "seq", seq)?;
            vault.sync_done(&[vault.open_record(bytes)?.record])?;
            report.sent += 1;
        }
    }
    if !target.read_log(vault.device_id(), seq, 1)?.is_empty() {
        part_ways(vault, target, seq)?;
        return Ok(false);
    }
    // Asked every round, even for one this device sent before: it may have
    // been unused for a while, and removed.
    let mut there: HashSet<String> = HashSet::new();
    for record in &vault.sync_pending()? {
        if let Record::Item { item, .. } = record {
            for b in Vault::blobs_of(item) {
                let name = vault.blob_remote_name(&b);
                if vault.has_blob(&b) && !there.contains(&name) {
                    if !target.has_blob(&name)? && send_blob(vault, target, &b, &name)? {
                        report.blobs_up += 1;
                    }
                    there.insert(name);
                }
            }
        }
        let sealed = vault.seal_record(record)?;
        set_state_json(vault, target, "sending", &Sending { seq: seq + 1, hash: pim_core::crypto::fingerprint(&sealed) })?;
        match target.append(vault.device_id(), seq + 1, &sealed) {
            Ok(()) => {}
            Err(Error::Exists) => return part_ways(vault, target, seq).map(|_| false),
            Err(e) => return Err(e),
        }
        seq += 1;
        set_state_u64(vault, target, "seq", seq)?;
        vault.sync_done(std::slice::from_ref(record))?;
        report.sent += 1;
    }
    Ok(true)
}

#[cfg(test)]
mod tests;
