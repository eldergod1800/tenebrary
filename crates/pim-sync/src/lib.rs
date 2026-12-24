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
//! One [`sync`] round: fetch the header (take a newer one), read every other
//! device's new records and merge them, fetch missing attachments, then upload
//! this device's pending changes (attachments first, then records, then the
//! header if the password or security keys changed).

mod folder;
#[cfg(feature = "http")]
mod http;

pub use folder::FolderTarget;
#[cfg(feature = "http")]
pub use http::HttpTarget;

use pim_core::model::BlobRef;
use pim_core::store::Vault;
use pim_core::sync::Record;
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
        if Vault::header_vault_id(&h)? != vault.vault_id() {
            return Err(Error::WrongVault);
        }
        report.header_updated = vault.adopt_remote_header(&h)?;
    }

    pull(vault, target, &mut report)?;
    push(vault, target, &mut report)?;
    report.seen.insert(vault.device_id(), state_u64(vault, target, "seq")?);

    if vault.header_dirty()? {
        target.put_header(&vault.header_bytes()?)?;
        vault.header_uploaded()?;
    }
    Ok(report)
}

fn pull(vault: &mut Vault, target: &dyn Target, report: &mut Report) -> Result<()> {
    let me = vault.device_id();
    for device in target.devices()? {
        let cursor_key = format!("cursor/{device}");
        if device == me {
            // Our own log: just check nobody else wrote under our id.
            continue;
        }
        let mut cursor = state_u64(vault, target, &cursor_key)?;
        loop {
            let page = target.read_log(device, cursor, PAGE)?;
            if page.is_empty() {
                break;
            }
            for (seq, sealed) in &page {
                let env = vault.open_record(sealed)?;
                let blobs = match &env.record {
                    Record::Item { item } => Vault::blobs_of(item),
                    _ => Vec::new(),
                };
                let applied = vault.apply_remote(env)?;
                report.received += 1;
                report.changed += applied.changed as usize;
                report.conflicts += applied.conflict as usize;
                fetch_blobs(vault, target, &blobs, report)?;
                cursor = *seq;
            }
            set_state_u64(vault, target, &cursor_key, cursor)?;
            if page.len() < PAGE {
                break;
            }
        }
        report.seen.insert(device, cursor);
    }
    Ok(())
}

fn fetch_blobs(vault: &mut Vault, target: &dyn Target, blobs: &[BlobRef], report: &mut Report) -> Result<()> {
    for b in blobs {
        if vault.has_blob(b) {
            continue;
        }
        match target.get_blob(&vault.blob_remote_name(b))? {
            Some(bytes) => {
                vault.put_sealed_blob(b, &bytes)?;
                vault.mark_blob_uploaded(b)?;
                report.blobs_down += 1;
            }
            None => report.blobs_missing += 1,
        }
    }
    Ok(())
}

fn push(vault: &mut Vault, target: &dyn Target, report: &mut Report) -> Result<()> {
    let pending = vault.sync_pending()?;
    if pending.is_empty() {
        return Ok(());
    }
    let mut seq = state_u64(vault, target, "seq")?;
    for record in &pending {
        if let Record::Item { item } = record {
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
        match target.append(vault.device_id(), seq + 1, &sealed) {
            Ok(()) => {}
            Err(Error::Exists) => {
                // Someone already wrote under this device id: this copy was
                // restored or cloned. Become a new device and re-read every
                // log (including the old id's) next round, then retry.
                vault.new_device_id()?;
                vault.reset_sync_state()?;
                seq = 0;
                let sealed = vault.seal_record(record)?;
                target.append(vault.device_id(), seq + 1, &sealed)?;
            }
            Err(e) => return Err(e),
        }
        seq += 1;
        set_state_u64(vault, target, "seq", seq)?;
        vault.sync_done(std::slice::from_ref(record))?;
        report.sent += 1;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
