//! Sync engine for pim.
//!
//! A sync target holds only ciphertext, laid out as:
//!
//! ```text
//! header                 the vault header (wrapped master key + key slots),
//!                        so a new device can sign in with the password
//! log/<device>/<seq>     each device's records, append-only, numbered 1, 2, …
//! blobs/<name>           attachments, named by a keyed hash
//! ```
//!
//! One [`sync`] round: fetch the header (take a newer one that is genuine),
//! read every other device's new records and merge them, fetch missing attachments, then upload
//! this device's pending changes (attachments first, then records, then the
//! header if the password or security keys changed).

mod folder;
#[cfg(feature = "http")]
mod http;

pub use folder::FolderTarget;
#[cfg(feature = "http")]
pub use http::HttpTarget;

use pim_core::model::BlobRef;
use pim_core::store::{HeaderCheck, Vault};
use pim_core::sync::{Envelope, Record, Version};
use pim_core::Hlc;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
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
    #[error("the sync target has no vault yet")]
    NoVault,
    /// No answer: offline, a VPN is off, or the server is down.
    #[error("can't reach the server: {0}")]
    Unreachable(String),
    #[error("sync target: {0}")]
    Target(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// A place records are kept: a folder, pim-server, (later) WebDAV or S3.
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
    fn has_blob(&self, name: &str) -> Result<bool>;
    fn put_blob(&self, name: &str, bytes: &[u8]) -> Result<()>;
    fn get_blob(&self, name: &str) -> Result<Option<Vec<u8>>>;
    /// Replaces the sealed reminder plan. `false`: this target has no place
    /// for one (an older server).
    fn put_plan(&self, _bytes: &[u8]) -> Result<bool> {
        Ok(false)
    }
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
    /// The password or security keys were updated from another device.
    pub header_updated: bool,
    /// The target's vault header didn't pass the check and was ignored.
    pub header_rejected: bool,
    /// Records on the target that this device can't read. The rest syncs.
    pub unreadable: usize,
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

/// One full sync round.
pub fn sync(vault: &mut Vault, target: &dyn Target) -> Result<Report> {
    let mut report = Report::default();

    // Header first: refuse another vault; take a newer password/keys.
    if let Some(h) = target.get_header()? {
        // One that can't be read at all is rejected below.
        if Vault::header_vault_id(&h).is_ok_and(|id| id != vault.vault_id()) {
            return Err(Error::WrongVault);
        }
        match vault.check_remote_header(&h)? {
            HeaderCheck::Kept => {}
            HeaderCheck::Taken => report.header_updated = true,
            HeaderCheck::Rejected => report.header_rejected = true,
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

    if vault.header_dirty()? {
        target.put_header(&vault.header_bytes()?)?;
        vault.header_uploaded()?;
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
            match page.first().filter(|(s, _)| *s == seq).and_then(|(_, b)| open(vault, device, b)) {
                Some(env) => logs.push([env].into()),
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
    let mut wanted: Vec<BlobRef> = state_json(vault, target, "blobs-wanted")?;
    while let Some(log) = logs.iter_mut().filter(|l| !l.is_empty()).min_by_key(|l| written(&l[0].record)) {
        let Some(mut env) = log.pop_front() else { break };
        match &mut env.record {
            Record::Item { item, .. } => {
                for b in Vault::blobs_of(item) {
                    if !vault.has_blob(&b) && !wanted.contains(&b) {
                        wanted.push(b);
                    }
                }
            }
            Record::Purge { id, version: v @ None } => *v = Some(Version::floor(old.get(id).copied().unwrap_or_default())),
            _ => {}
        }
        let applied = vault.apply_remote(env)?;
        report.received += 1;
        report.changed += applied.changed as usize;
        report.conflicts += applied.conflict as usize;
    }

    // Only now: if this round is cut short, the next one reads them again.
    set_state_json(vault, target, "blobs-wanted", &wanted)?;
    set_state_json(vault, target, "unread", &unread)?;
    for (device, cursor) in cursors {
        set_state_u64(vault, target, &format!("cursor/{device}"), cursor)?;
        report.seen.insert(device, cursor);
    }
    report.unreadable = unread.records.len();
    fetch_blobs(vault, target, wanted, report)
}

/// Fetches attachments. Those the target doesn't have (or has damaged)
/// stay wanted for the next round.
fn fetch_blobs(vault: &mut Vault, target: &dyn Target, wanted: Vec<BlobRef>, report: &mut Report) -> Result<()> {
    if wanted.is_empty() {
        return Ok(());
    }
    let mut missing = Vec::new();
    for b in wanted {
        if vault.has_blob(&b) || !vault.uses_blob(&b)? {
            continue;
        }
        let got = target.get_blob(&vault.blob_remote_name(&b))?;
        if got.is_some_and(|bytes| vault.put_sealed_blob(&b, &bytes).is_ok()) {
            vault.mark_blob_uploaded(&b)?;
            report.blobs_down += 1;
        } else {
            missing.push(b);
        }
    }
    report.blobs_missing = missing.len();
    set_state_json(vault, target, "blobs-wanted", &missing)
}

/// Remembered before a record is sent: if the answer gets lost, the next
/// round recognizes it on the target.
#[derive(Default, Serialize, Deserialize)]
struct Sending {
    seq: u64,
    hash: String,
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
    for record in &vault.sync_pending()? {
        if let Record::Item { item, .. } = record {
            for b in Vault::blobs_of(item) {
                if vault.has_blob(&b) && !vault.blob_uploaded(&b)? {
                    let name = vault.blob_remote_name(&b);
                    if !target.has_blob(&name)? {
                        target.put_blob(&name, &vault.blob_sealed(&b)?)?;
                        report.blobs_up += 1;
                    }
                    vault.mark_blob_uploaded(&b)?;
                }
            }
        }
        let sealed = vault.seal_record(record)?;
        set_state_json(vault, target, "sending", &Sending { seq: seq + 1, hash: pim_core::crypto::fingerprint(&sealed) })?;
        match target.append(vault.device_id(), seq + 1, &sealed) {
            Ok(()) => {}
            Err(Error::Exists) => {
                // Someone else wrote under this device id: this copy was
                // restored or cloned. Become a new device, and read what the
                // other one wrote since they parted.
                let old = vault.device_id();
                vault.new_device_id()?;
                set_state_u64(vault, target, &format!("cursor/{old}"), seq)?;
                set_state_u64(vault, target, "seq", 0)?;
                return Ok(false);
            }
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
