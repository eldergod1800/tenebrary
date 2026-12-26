//! Replacing the vault's master key, so that an old copy of the header with
//! the old password (or a removed security key) opens nothing made since.
//!
//! The device that changes the password makes a new key and a new header one
//! **epoch** up. With sync, the target gets everything again under the new
//! key and switches in one step ([`pim_sync`]); only then does the local
//! vault switch, here. Other devices get the new key from the new header with
//! the new password, and switch the same way.
//!
//! The new header holds the earlier master keys, sealed under the new one.
//! They prove to another device that this is the same vault, and let an
//! interrupted switch be finished. Each step can be repeated:
//!
//! 1. `vault.next.json`: the new header.
//! 2. The database gets its new key, in one transaction; from here on only the
//!    new password works.
//! 3. Attachments.
//! 4. Sync starts over.
//! 5. The new header replaces `vault.json`.

use std::path::{Path, PathBuf};

use rusqlite::Connection;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::crypto::{self, KdfParams, Key, WrappedKey};
use crate::error::{Error, Result};
use crate::model::BlobRef;
use crate::password;
use crate::store::*;
use crate::sync::Record;

pub(crate) const NEXT_FILE: &str = "vault.next.json";

/// A new master key and its header, not in use yet.
pub struct Rotation {
    vault_id: Uuid,
    epoch: u32,
    master: Key,
    header: Vec<u8>,
    /// The id this device writes under after the switch.
    device: Uuid,
}

fn previous_aad(vault_id: Uuid, epoch: u32) -> Vec<u8> {
    format!("pim/v1/previous-keys/{vault_id}/{epoch}").into_bytes()
}

/// The earlier master keys in a header, the latest last.
fn previous_keys(master: &Key, h: &VaultHeader) -> Result<Vec<Key>> {
    if h.previous.is_empty() {
        return Ok(Vec::new());
    }
    let plain = Zeroizing::new(crypto::open(&master.subkey("previous-keys/v1"), &previous_aad(h.vault_id, h.epoch), &h.previous)?);
    Ok(plain.as_chunks::<{ crypto::KEY_LEN }>().0.iter().map(|c| Key::from_bytes(*c)).collect())
}

fn genuine(master: &Key, bytes: &[u8]) -> Result<bool> {
    let (content, mac) = header_parts(bytes)?;
    Ok(mac == Some(header_mac(master, &content)))
}

impl Rotation {
    pub fn header(&self) -> &[u8] {
        &self.header
    }
    pub fn epoch(&self) -> u32 {
        self.epoch
    }
    pub fn device(&self) -> Uuid {
        self.device
    }
    pub fn seal_record(&self, record: &Record) -> Result<Vec<u8>> {
        seal_record_with(&self.master, self.vault_id, self.device, record)
    }
    pub fn blob_remote_name(&self, blob: &BlobRef) -> String {
        blob_name_with(&self.master, blob)
    }
    pub fn seal_blob(&self, blob: &BlobRef, data: &[u8]) -> Vec<u8> {
        crypto::seal(&self.master.subkey("blob"), blob_aad(&blob.0).as_bytes(), data)
    }
}

impl Vault {
    /// How often the master key was replaced.
    pub fn epoch(&self) -> u32 {
        self.epoch
    }

    /// Makes a new master key under a new password. Security keys have to be
    /// added again: only the keys themselves could unlock the new one.
    pub fn new_rotation(&self, new_password: &str) -> Result<Rotation> {
        self.new_rotation_with_kdf(new_password, KdfParams::new_random())
    }

    pub fn new_rotation_with_kdf(&self, new_password: &str, kdf: KdfParams) -> Result<Rotation> {
        password::check_new(new_password)?;
        let own = read_header(self.dir())?;
        let master = Key::random();
        let epoch = self.epoch + 1;
        let mut keys = Zeroizing::new(Vec::new());
        for k in previous_keys(&self.master, &own)?.iter().chain([&self.master]) {
            keys.extend_from_slice(k.as_bytes());
        }
        let header = VaultHeader {
            format: FORMAT_ROTATED,
            vault_id: self.vault_id(),
            master: WrappedKey::wrap(&master, password::normalize(new_password).as_bytes(), kdf)?,
            slots: Vec::new(),
            rev: crate::model::Hlc::now_millis().max(own.rev.saturating_add(1)),
            epoch,
            previous: crypto::seal(&master.subkey("previous-keys/v1"), &previous_aad(self.vault_id(), epoch), &keys),
            mac: None,
        };
        let header = sealed_header(&master, header)?;
        Ok(Rotation { vault_id: self.vault_id(), epoch, master, header, device: Uuid::now_v7() })
    }

    /// Another device replaced the key: opens its header with the new
    /// password. [`Error::Decrypt`]: that isn't the password.
    pub fn receive_rotation(&self, header: &[u8], new_password: &str) -> Result<Rotation> {
        let h = parse_header(header)?;
        if h.vault_id != self.vault_id() || h.epoch <= self.epoch {
            return Err(Error::InvalidKey);
        }
        h.master.kdf.check_bounded()?;
        let master = h.master.unwrap(password::normalize(new_password).as_bytes())?;
        // Made by someone who had this vault's key, too.
        if !genuine(&master, header)? || !previous_keys(&master, &h)?.contains(&self.master) {
            return Err(Error::InvalidKey);
        }
        Ok(Rotation { vault_id: h.vault_id, epoch: h.epoch, master, header: header.to_vec(), device: Uuid::now_v7() })
    }

    /// Switches this vault to the new key. No other handle may be open.
    /// `uploaded`: this device put everything on the sync target (its id)
    /// under the new key, as that many records. If this fails, unlocking
    /// with the new password finishes it.
    pub fn rotate(&mut self, r: &Rotation, uploaded: Option<(&str, u64)>) -> Result<()> {
        if r.vault_id != self.vault_id() || r.epoch <= self.epoch {
            return Err(Error::InvalidKey);
        }
        write_private(&self.dir().join(NEXT_FILE), &r.header)?;
        // This handle's own connection has to go, too.
        let path = self.dir().join(DB_FILE);
        drop(std::mem::replace(&mut self.db, Connection::open_in_memory()?));
        let done = rekey(&path, &self.master, &r.master);
        self.db = open_db(&path, if done.is_ok() { &r.master } else { &self.master })?;
        done?;
        let old = std::mem::replace(&mut self.master, r.master.clone());
        self.epoch = r.epoch;
        self.finish_rotation(&[old], r.device, uploaded)
    }

    fn finish_rotation(&mut self, old: &[Key], device: Uuid, uploaded: Option<(&str, u64)>) -> Result<()> {
        restrict_db_files(self.dir())?;
        self.reseal_blobs(old)?;
        self.db.execute_batch("BEGIN IMMEDIATE")?;
        let done = self.restart_sync(device, uploaded).and_then(|()| Ok(self.db.execute_batch("COMMIT")?));
        if done.is_err() {
            let _ = self.db.execute_batch("ROLLBACK");
        }
        done?;
        std::fs::rename(self.dir().join(NEXT_FILE), self.dir().join(VAULT_FILE))?;
        Ok(())
    }

    fn reseal_blobs(&self, old: &[Key]) -> Result<()> {
        let new = self.master.subkey("blob");
        let old: Vec<Key> = old.iter().map(|k| k.subkey("blob")).collect();
        for dir in list_dir(&self.dir().join("blobs"))? {
            for path in list_dir(&dir)? {
                let Some(hash) = path.file_name().and_then(|n| n.to_str()).filter(|n| is_hash(n)) else { continue };
                let aad = blob_aad(hash);
                let sealed = std::fs::read(&path)?;
                if crypto::open(&new, aad.as_bytes(), &sealed).is_ok() {
                    continue; // done before an interruption
                }
                // One no key opens was damaged before; it stays as it is.
                if let Some(data) = old.iter().rev().find_map(|k| crypto::open(k, aad.as_bytes(), &sealed).ok()) {
                    write_private(&path, &crypto::seal(&new, aad.as_bytes(), &Zeroizing::new(data)))?;
                }
            }
        }
        Ok(())
    }

    /// The target's records were all replaced: read them from the start, as
    /// a new device.
    fn restart_sync(&self, device: Uuid, uploaded: Option<(&str, u64)>) -> Result<()> {
        self.db.execute("DELETE FROM meta WHERE key LIKE 'sync/state/%' AND key NOT LIKE 'sync/state/desktop/%'", [])?;
        for k in ["desktop/seen", "desktop/plan", "desktop/pending-auth"] {
            self.set_sync_state(k, "")?;
        }
        self.change_device_id(device)?;
        match uploaded {
            Some((target, seq)) => self.set_sync_state(&format!("{target}/seq"), &seq.to_string())?,
            None => {
                // Whatever the target has already is recognized when it's
                // read, before anything is sent.
                self.mark_all_unsynced()?;
                self.set_blobs_recheck(true)?;
            }
        }
        self.header_uploaded()
    }

    /// Unlocking after an interrupted switch: `Some` if `password` is the new
    /// one and the switch is now complete.
    pub(crate) fn resume_rotation(dir: &Path, normalized: &str) -> Result<Option<Vault>> {
        let next = dir.join(NEXT_FILE);
        let Ok(bytes) = std::fs::read(&next) else { return Ok(None) };
        let own = read_header(dir)?;
        let Ok(h) = parse_header(&bytes) else { return Ok(None) };
        if h.vault_id != own.vault_id || h.epoch <= own.epoch {
            let _ = std::fs::remove_file(&next); // left over
            return Ok(None);
        }
        let Ok(master) = h.master.unwrap(normalized.as_bytes()) else { return Ok(None) };
        if !genuine(&master, &bytes)? {
            return Ok(None);
        }
        let old = previous_keys(&master, &h)?;
        let path = dir.join(DB_FILE);
        let db = match open_db(&path, &master) {
            Ok(db) => db,
            Err(Error::Decrypt) => {
                let was = old.iter().rev().find(|k| connect_db(&path, k).is_ok()).ok_or(Error::Decrypt)?;
                rekey(&path, was, &master)?;
                open_db(&path, &master)?
            }
            Err(e) => return Err(e),
        };
        let mut v = Vault { dir: dir.to_path_buf(), vault_id: h.vault_id, epoch: h.epoch, master: master.clone(), db, clock: Default::default() };
        v.init_schema()?;
        v.finish_rotation(&old, Uuid::now_v7(), None)?;
        drop(v);
        Ok(Some(Vault::open_with_master(dir.to_path_buf(), h.vault_id, h.epoch, master)?))
    }
}

fn list_dir(dir: &Path) -> Result<Vec<PathBuf>> {
    match std::fs::read_dir(dir) {
        Ok(rd) => Ok(rd.collect::<std::io::Result<Vec<_>>>()?.into_iter().map(|e| e.path()).collect()),
        Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => Ok(Vec::new()),
        Err(e) => Err(e.into()),
    }
}

/// Encrypts the whole database under a new key, in one transaction. Leaves
/// WAL mode for it, which only works (and is only safe) with no other
/// connection open; opening the database normally goes back to it.
fn rekey(path: &Path, old: &Key, new: &Key) -> Result<()> {
    let busy = || Error::BadFile("The vault is busy. Lock Tenebrary, then unlock it with the new password to finish.".into());
    {
        let db = connect_db(path, old)?;
        let mode: String = db.query_row("PRAGMA journal_mode = DELETE", [], |r| r.get(0)).map_err(|_| busy())?;
        if !mode.eq_ignore_ascii_case("delete") {
            return Err(busy());
        }
    }
    // A connection that has read nothing yet: rekeying writes back every page
    // the connection has in memory, even if another handle changed it since.
    let db = connect_db(path, old)?;
    db.execute_batch(&rekey_pragma(new))?;
    drop(db);
    connect_db(path, new).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Block, Item, RichDoc, Section, Span};

    const OLD: &str = "old password 1";
    const NEW: &str = "new password 2";

    fn kdf() -> KdfParams {
        KdfParams::insecure_for_tests()
    }

    fn vault() -> (PathBuf, Vault, Uuid, BlobRef) {
        let dir = std::env::temp_dir().join(format!("pim-rotate-{}", Uuid::now_v7()));
        let mut v = Vault::create_with_kdf(&dir, OLD, kdf()).unwrap();
        let blob = v.put_blob(b"picture").unwrap();
        let mut n = Item::new(Section::Note, "Secret");
        n.body = RichDoc { blocks: vec![Block::Paragraph { content: vec![Span::plain("words")] }, Block::Image { blob: blob.clone(), alt: String::new(), width: None }] };
        v.put(&mut n).unwrap();
        (dir, v, n.id, blob)
    }

    fn intact(v: &Vault, id: Uuid, blob: &BlobRef) {
        assert_eq!(v.get(id).unwrap().title, "Secret");
        assert_eq!(v.get_blob(blob).unwrap(), b"picture");
    }

    #[test]
    fn the_old_key_opens_nothing_any_more() {
        let (dir, mut v, id, blob) = vault();
        v.add_key_slot("Key", "pim", b"c", b"s", &[7; 32]).unwrap();
        let old_master = v.master.clone();
        let old_header = std::fs::read(dir.join(VAULT_FILE)).unwrap();
        let r = v.new_rotation_with_kdf(NEW, kdf()).unwrap();
        v.rotate(&r, None).unwrap();
        intact(&v, id, &blob);
        // still usable, also by a second handle
        let mut n = Item::new(Section::Note, "After");
        v.put(&mut n).unwrap();
        assert_eq!(v.reopen().unwrap().get(n.id).unwrap().title, "After");
        drop(v);

        assert!(matches!(Vault::open(&dir, OLD), Err(Error::Decrypt)));
        let v = Vault::open(&dir, NEW).unwrap();
        intact(&v, id, &blob);
        assert_eq!((v.epoch(), v.key_slots().unwrap().len()), (1, 0));
        assert!(!dir.join(NEXT_FILE).exists());
        drop(v);

        // An old copy of the header and the old password, on today's files.
        assert!(matches!(open_db(&dir.join(DB_FILE), &old_master), Err(Error::Decrypt)));
        let sealed = std::fs::read(dir.join("blobs").join(&blob.0[..2]).join(&blob.0)).unwrap();
        assert!(crypto::open(&old_master.subkey("blob"), blob_aad(&blob.0).as_bytes(), &sealed).is_err());
        std::fs::write(dir.join(VAULT_FILE), old_header).unwrap();
        assert!(Vault::open(&dir, OLD).is_err());
        assert!(Vault::open_with_key_slot(&dir, Vault::key_slots_at(&dir).unwrap()[0].id, &[7; 32]).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_interrupted_switch_is_finished_with_the_new_password() {
        for stop in 0..4 {
            let (dir, mut v, id, blob) = vault();
            let r = v.new_rotation_with_kdf(NEW, kdf()).unwrap();
            write_private(&dir.join(NEXT_FILE), &r.header).unwrap();
            if stop >= 1 {
                let path = dir.join(DB_FILE);
                v.db = Connection::open_in_memory().unwrap();
                rekey(&path, &v.master, &r.master).unwrap();
                v.db = open_db(&path, &r.master).unwrap();
            }
            let old = std::mem::replace(&mut v.master, r.master.clone());
            if stop >= 2 {
                v.reseal_blobs(std::slice::from_ref(&old)).unwrap();
            }
            if stop >= 3 {
                v.restart_sync(r.device, None).unwrap();
            }
            drop(v);
            if stop == 0 {
                // nothing switched yet: the old one still works
                intact(&Vault::open(&dir, OLD).unwrap(), id, &blob);
            } else {
                assert!(Vault::open(&dir, OLD).is_err(), "step {stop}");
            }
            assert!(matches!(Vault::open(&dir, "neither of them"), Err(Error::Decrypt)));
            for _ in 0..2 {
                let v = Vault::open(&dir, NEW).unwrap();
                intact(&v, id, &blob);
                assert_eq!(v.epoch(), 1);
            }
            assert!(!dir.join(NEXT_FILE).exists());
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn a_second_handle_blocks_the_switch_without_harm() {
        let (dir, mut v, id, blob) = vault();
        let other = v.reopen().unwrap();
        let r = v.new_rotation_with_kdf(NEW, kdf()).unwrap();
        assert!(v.rotate(&r, None).is_err());
        intact(&v, id, &blob);
        intact(&other, id, &blob);
        drop((v, other));
        intact(&Vault::open(&dir, NEW).unwrap(), id, &blob);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_this_vaults_own_new_header_is_accepted() {
        let (dir, mut v, id, blob) = vault();
        let (dir2, other, ..) = vault();
        let r = v.new_rotation_with_kdf(NEW, kdf()).unwrap();
        assert!(matches!(v.receive_rotation(&r.header, OLD), Err(Error::Decrypt)));
        assert!(v.receive_rotation(&r.header, NEW).is_ok());
        assert!(other.receive_rotation(&r.header, NEW).is_err());
        // made with the right password by someone who never had the vault
        let mut h = parse_header(&other.new_rotation_with_kdf(NEW, kdf()).unwrap().header).unwrap();
        let k = h.master.unwrap(NEW.as_bytes()).unwrap();
        h.vault_id = v.vault_id();
        h.previous = Vec::new();
        assert!(v.receive_rotation(&sealed_header(&k, h).unwrap(), NEW).is_err());
        // altered
        let mut j: serde_json::Value = serde_json::from_slice(&r.header).unwrap();
        j["epoch"] = 9.into();
        assert!(v.receive_rotation(&serde_json::to_vec(&j).unwrap(), NEW).is_err());
        // twice in a row; a device that slept through both can follow
        let asleep = v.master.clone();
        v.rotate(&r, None).unwrap();
        let r2 = v.new_rotation_with_kdf("third password", kdf()).unwrap();
        let h2 = parse_header(&r2.header).unwrap();
        assert!(previous_keys(&r2.master, &h2).unwrap().contains(&asleep));
        v.rotate(&r2, None).unwrap();
        intact(&v, id, &blob);
        assert!(v.rotate(&r, None).is_err());
        drop((v, other));
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(dir2).unwrap();
    }

    /// What another handle wrote last must not be undone by pages this one
    /// still had in memory.
    #[test]
    fn a_background_handles_last_writes_survive() {
        let (dir, mut v, id, blob) = vault();
        let mut h = v.reopen().unwrap();
        h.set_sync_state("desktop/status", "one").unwrap();
        assert_eq!(v.sync_state("desktop/status").unwrap().as_deref(), Some("one"));
        assert_eq!(v.list(Section::Note, false).unwrap().len(), 1);
        h.set_sync_state("desktop/status", "two").unwrap();
        let mut n = h.get(id).unwrap();
        n.title = "Edited by sync".into();
        h.put(&mut n).unwrap();
        drop(h);
        let r = v.new_rotation_with_kdf(NEW, kdf()).unwrap();
        v.rotate(&r, None).unwrap();
        for v in [&v, &Vault::open(&dir, NEW).unwrap()] {
            assert_eq!(v.sync_state("desktop/status").unwrap().as_deref(), Some("two"));
            assert_eq!(v.get(id).unwrap().title, "Edited by sync");
            assert_eq!(v.get_blob(&blob).unwrap(), b"picture");
        }
        drop(v);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// PIM_ROUNDS=400 for a longer run.
    #[test]
    fn the_open_handle_keeps_working_after_a_switch() {
        let rounds: usize = std::env::var("PIM_ROUNDS").ok().and_then(|s| s.parse().ok()).unwrap_or(10);
        std::thread::scope(|sc| {
            for t in 0..6 {
                sc.spawn(move || {
                    for i in 0..rounds {
                        let at = |step: &str| format!("thread {t} round {i}: {step}");
                        let (dir, mut v, id, blob) = vault();
                        let h = v.reopen().unwrap();
                        h.set_sync_state("desktop/status", "before").unwrap();
                        drop(h);
                        let r = v.new_rotation_with_kdf(NEW, kdf()).unwrap();
                        v.rotate(&r, None).unwrap_or_else(|e| panic!("{}: {e}", at("rotate")));
                        for _ in 0..3 {
                            drop(Vault::open(&dir, NEW).unwrap_or_else(|e| panic!("{}: {e}", at("open"))));
                            assert!(Vault::open(&dir, OLD).is_err());
                            let s = v.sync_state("desktop/status").unwrap_or_else(|e| panic!("{}: {e}", at("read")));
                            assert_eq!(s.as_deref(), Some("before"));
                        }
                        let h = v.reopen().unwrap();
                        h.set_sync_state("desktop/status", "after").unwrap_or_else(|e| panic!("{}: {e}", at("write")));
                        drop(h);
                        assert_eq!(v.sync_state("desktop/status").unwrap().as_deref(), Some("after"));
                        let ok: String = v.db.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
                        assert_eq!(ok, "ok");
                        intact(&v, id, &blob);
                        drop(v);
                        std::fs::remove_dir_all(dir).unwrap();
                    }
                });
            }
        });
    }
}
