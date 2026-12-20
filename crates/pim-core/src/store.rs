//! The encrypted local vault.
//!
//! A vault is a directory:
//!
//! ```text
//! vault.json   format version, vault id, master key wrapped by the password
//! pim.db       SQLite encrypted with SQLCipher (raw 256-bit key derived from
//!              the master key; the password never reaches SQLCipher)
//! ```

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::{Zeroize, Zeroizing};

use crate::password;
use crate::crypto::{self, KdfParams, Key, WrappedKey};
use crate::error::{Error, Result};
use crate::links;
use crate::model::{BlobRef, Hlc, Item, Section};

const VAULT_FILE: &str = "vault.json";
const DB_FILE: &str = "pim.db";
const FORMAT: u32 = 1;

#[derive(Serialize, Deserialize)]
struct VaultHeader {
    format: u32,
    vault_id: Uuid,
    /// The master key under the password (always present: the fallback).
    master: WrappedKey,
    /// More ways to unlock (security keys). Older builds ignore this field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    slots: Vec<KeySlot>,
}

/// An extra way to unlock the vault: a FIDO2 security key (YubiKey) using
/// the `hmac-secret` extension, with PIN + touch. The key returns a 32-byte
/// secret for (credential, salt); that secret, through HKDF, unwraps the
/// master key. Credential id and salt are not secret and are stored here so
/// every device can ask the key for the same secret.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct KeySlot {
    pub id: Uuid,
    /// The user's name for the key, e.g. "YubiKey (keychain)".
    pub label: String,
    /// FIDO2 relying-party id used at enrolment.
    pub rp_id: String,
    #[serde(with = "crate::hex::serde_bytes")]
    pub credential_id: Vec<u8>,
    #[serde(with = "crate::hex::serde_bytes")]
    pub salt: Vec<u8>,
    pub created_ms: u64,
    /// Master key sealed under the slot key.
    #[serde(with = "crate::hex::serde_bytes")]
    sealed: Vec<u8>,
}

fn slot_key(vault_id: Uuid, slot_id: Uuid, secret: &[u8]) -> Result<Key> {
    let secret: [u8; 32] = secret.try_into().map_err(|_| Error::InvalidKey)?;
    let ikm = Zeroizing::new(secret);
    Ok(Key::from_bytes(*ikm).subkey(&format!("pim/v1/fido2-slot/{vault_id}/{slot_id}")))
}

fn slot_aad(vault_id: Uuid, slot_id: Uuid) -> Vec<u8> {
    format!("pim/v1/key-slot/{vault_id}/{slot_id}").into_bytes()
}

fn read_header(dir: &Path) -> Result<VaultHeader> {
    let header_path = dir.join(VAULT_FILE);
    if !header_path.exists() {
        return Err(Error::NoVault(dir.display().to_string()));
    }
    let header: VaultHeader = serde_json::from_slice(&std::fs::read(&header_path)?)?;
    if header.format != FORMAT {
        return Err(Error::UnsupportedVersion(header.format as u8));
    }
    Ok(header)
}

pub struct Vault {
    dir: PathBuf,
    vault_id: Uuid,
    master: Key,
    db: Connection,
    clock: Hlc,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS items (
    id        TEXT PRIMARY KEY,
    section   TEXT NOT NULL,
    updated_ms INTEGER NOT NULL,
    updated_c  INTEGER NOT NULL,
    deleted   INTEGER NOT NULL DEFAULT 0,
    json      TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS items_section ON items(section, deleted, updated_ms DESC);
CREATE TABLE IF NOT EXISTS links (
    src TEXT NOT NULL,
    dst TEXT NOT NULL,
    PRIMARY KEY (src, dst)
);
CREATE INDEX IF NOT EXISTS links_dst ON links(dst);
-- Items brought in by an importer, so importing the same export twice
-- doesn't create duplicates. source = 'anchor', 'notesnook', 'markdown', ...
CREATE TABLE IF NOT EXISTS imports (
    source    TEXT NOT NULL,
    source_id TEXT NOT NULL,
    item_id   TEXT NOT NULL,
    PRIMARY KEY (source, source_id)
);
";

impl Vault {
    /// Creates a new vault in `dir` (created if missing; must not already hold a vault).
    pub fn create(dir: impl AsRef<Path>, password: &str) -> Result<Vault> {
        Self::create_with_kdf(dir, password, KdfParams::new_random())
    }

    pub fn create_with_kdf(dir: impl AsRef<Path>, password: &str, kdf: KdfParams) -> Result<Vault> {
        let dir = dir.as_ref().to_path_buf();
        std::fs::create_dir_all(&dir)?;
        let header_path = dir.join(VAULT_FILE);
        if header_path.exists() || dir.join(DB_FILE).exists() {
            return Err(Error::VaultExists(dir.display().to_string()));
        }
        password::check_new(password)?;
        let master = Key::random();
        let header = VaultHeader {
            format: FORMAT,
            vault_id: Uuid::now_v7(),
            master: WrappedKey::wrap(&master, password::normalize(password).as_bytes(), kdf)?,
            slots: Vec::new(),
        };
        restrict_dir(&dir)?;
        write_private(&header_path, serde_json::to_vec_pretty(&header)?.as_slice())?;
        let db = open_db(&dir.join(DB_FILE), &master)?;
        db.execute_batch(SCHEMA)?;
        restrict_db_files(&dir)?;
        Ok(Vault { dir, vault_id: header.vault_id, master, db, clock: Hlc::default() })
    }

    /// Opens an existing vault. A wrong password gives [`Error::Decrypt`].
    pub fn open(dir: impl AsRef<Path>, password: &str) -> Result<Vault> {
        let dir = dir.as_ref().to_path_buf();
        let header = read_header(&dir)?;
        let nfc = password::normalize(password);
        let (master, legacy) = match header.master.unwrap(nfc.as_bytes()) {
            Ok(k) => (k, false),
            // Vaults made before passwords were normalized used the raw bytes.
            Err(Error::Decrypt) if nfc.as_str() != password => (header.master.unwrap(password.as_bytes())?, true),
            Err(e) => return Err(e),
        };
        let vault = Self::open_with_master(dir, header.vault_id, master)?;
        if legacy {
            // Same password, now stored in normalized form so other devices accept it.
            vault.rewrap(&nfc)?;
        }
        Ok(vault)
    }

    /// Security-key slots of the vault in `dir`, readable without a password
    /// (the unlock screen needs their credential ids and salts).
    pub fn key_slots_at(dir: impl AsRef<Path>) -> Result<Vec<KeySlot>> {
        Ok(read_header(dir.as_ref())?.slots)
    }

    /// Opens the vault with the `hmac-secret` a security key returned for
    /// `slot_id`. A wrong secret gives [`Error::Decrypt`].
    pub fn open_with_key_slot(dir: impl AsRef<Path>, slot_id: Uuid, secret: &[u8]) -> Result<Vault> {
        let dir = dir.as_ref().to_path_buf();
        let header = read_header(&dir)?;
        let slot = header.slots.iter().find(|s| s.id == slot_id).ok_or(Error::NotFound)?;
        let kek = slot_key(header.vault_id, slot.id, secret)?;
        let mut bytes = crypto::open(&kek, &slot_aad(header.vault_id, slot.id), &slot.sealed)?;
        let arr: [u8; 32] = bytes.as_slice().try_into().map_err(|_| Error::Decrypt)?;
        bytes.zeroize();
        Self::open_with_master(dir, header.vault_id, Key::from_bytes(arr))
    }

    fn open_with_master(dir: PathBuf, vault_id: Uuid, master: Key) -> Result<Vault> {
        // Also tightens vaults created before these checks existed.
        restrict_dir(&dir)?;
        let db = open_db(&dir.join(DB_FILE), &master)?;
        db.execute_batch(SCHEMA)?;
        restrict_db_files(&dir)?;
        let clock = db
            .query_row("SELECT updated_ms, updated_c FROM items ORDER BY updated_ms DESC, updated_c DESC LIMIT 1", [], |r| {
                Ok(Hlc { millis: r.get::<_, i64>(0)? as u64, counter: r.get::<_, i64>(1)? as u32 })
            })
            .optional()?
            .unwrap_or_default();
        Ok(Vault { dir, vault_id, master, db, clock })
    }

    /// Adds a security key as another way to unlock. `secret` is what the key
    /// returned for (`credential_id`, `salt`) with user verification.
    pub fn add_key_slot(
        &mut self,
        label: &str,
        rp_id: &str,
        credential_id: &[u8],
        salt: &[u8],
        secret: &[u8],
    ) -> Result<KeySlot> {
        let mut header = read_header(&self.dir)?;
        let id = Uuid::now_v7();
        let kek = slot_key(self.vault_id, id, secret)?;
        let slot = KeySlot {
            id,
            label: label.trim().to_string(),
            rp_id: rp_id.to_string(),
            credential_id: credential_id.to_vec(),
            salt: salt.to_vec(),
            created_ms: Hlc::now_millis(),
            sealed: crypto::seal(&kek, &slot_aad(self.vault_id, id), self.master.as_bytes()),
        };
        header.slots.push(slot.clone());
        write_private(&self.dir.join(VAULT_FILE), serde_json::to_vec_pretty(&header)?.as_slice())?;
        Ok(slot)
    }

    pub fn key_slots(&self) -> Result<Vec<KeySlot>> {
        Self::key_slots_at(&self.dir)
    }

    pub fn remove_key_slot(&mut self, id: Uuid) -> Result<()> {
        let mut header = read_header(&self.dir)?;
        let before = header.slots.len();
        header.slots.retain(|s| s.id != id);
        if header.slots.len() == before {
            return Err(Error::NotFound);
        }
        write_private(&self.dir.join(VAULT_FILE), serde_json::to_vec_pretty(&header)?.as_slice())
    }

    /// Re-wraps the master key under a new password. Data is not re-encrypted
    /// (it is encrypted under the master key, which does not change).
    pub fn change_password(&mut self, new_password: &str) -> Result<()> {
        password::check_new(new_password)?;
        self.rewrap(&password::normalize(new_password))
    }

    /// Writes the header with the master key wrapped under an already
    /// normalized password.
    fn rewrap(&self, normalized: &str) -> Result<()> {
        // Keep the security-key slots: only the password slot changes.
        let slots = read_header(&self.dir).map(|h| h.slots).unwrap_or_default();
        let header = VaultHeader {
            format: FORMAT,
            vault_id: self.vault_id,
            master: WrappedKey::wrap(&self.master, normalized.as_bytes(), KdfParams::new_random())?,
            slots,
        };
        write_private(&self.dir.join(VAULT_FILE), serde_json::to_vec_pretty(&header)?.as_slice())
    }

    pub fn vault_id(&self) -> Uuid {
        self.vault_id
    }

    /// Key for a given purpose (sync, blobs, …), derived from the master key.
    pub fn subkey(&self, purpose: &str) -> Key {
        self.master.subkey(purpose)
    }

    fn next_hlc(&mut self) -> Hlc {
        self.clock = self.clock.tick(Hlc::now_millis());
        self.clock
    }

    /// Inserts or replaces an item, stamping `updated` and refreshing its links.
    pub fn put(&mut self, item: &mut Item) -> Result<()> {
        item.updated = self.next_hlc();
        self.write(item, None)
    }

    /// Stores an item from an importer, keeping its original `created` and
    /// `updated` times. Returns `false` (and stores nothing) when this
    /// `(source, source_id)` was imported before and that item still exists.
    pub fn put_imported(&mut self, item: &mut Item, source: &str, source_id: &str) -> Result<bool> {
        if self.imported_item(source, source_id)?.is_some() {
            return Ok(false);
        }
        if item.updated.millis == 0 {
            item.updated = self.next_hlc();
        }
        self.write(item, Some((source, source_id)))?;
        Ok(true)
    }

    /// The item an earlier import created for `(source, source_id)`, if it
    /// still exists (in the trash counts; purged does not).
    pub fn imported_item(&self, source: &str, source_id: &str) -> Result<Option<Uuid>> {
        let id: Option<String> = self
            .db
            .query_row(
                "SELECT i.item_id FROM imports i JOIN items t ON t.id = i.item_id
                 WHERE i.source = ?1 AND i.source_id = ?2",
                [source, source_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(id.and_then(|s| Uuid::parse_str(&s).ok()))
    }

    fn write(&mut self, item: &Item, import: Option<(&str, &str)>) -> Result<()> {
        let json = serde_json::to_string(item)?;
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO items (id, section, updated_ms, updated_c, deleted, json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET section=excluded.section, updated_ms=excluded.updated_ms,
               updated_c=excluded.updated_c, deleted=excluded.deleted, json=excluded.json",
            params![
                item.id.to_string(),
                item.section.as_str(),
                item.updated.millis as i64,
                item.updated.counter as i64,
                item.deleted as i64,
                json
            ],
        )?;
        if let Some((source, source_id)) = import {
            tx.execute(
                "INSERT OR REPLACE INTO imports (source, source_id, item_id) VALUES (?1, ?2, ?3)",
                [source, source_id, &item.id.to_string()],
            )?;
        }
        tx.execute("DELETE FROM links WHERE src = ?1", [item.id.to_string()])?;
        if !item.deleted {
            for target in item.body.link_targets() {
                if let Ok(l) = target.parse::<links::Link>() {
                    tx.execute(
                        "INSERT OR IGNORE INTO links (src, dst) VALUES (?1, ?2)",
                        [item.id.to_string(), l.id.to_string()],
                    )?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get(&self, id: Uuid) -> Result<Item> {
        let json: String = self
            .db
            .query_row("SELECT json FROM items WHERE id = ?1", [id.to_string()], |r| r.get(0))
            .optional()?
            .ok_or(Error::NotFound)?;
        Ok(serde_json::from_str(&json)?)
    }

    /// Items in a section, newest first. Deleted items (trash) only if asked.
    pub fn list(&self, section: Section, include_deleted: bool) -> Result<Vec<Item>> {
        let mut stmt = self.db.prepare(
            "SELECT json FROM items WHERE section = ?1 AND (deleted = 0 OR ?2)
             ORDER BY updated_ms DESC, updated_c DESC",
        )?;
        let rows = stmt.query_map(params![section.as_str(), include_deleted], |r| r.get::<_, String>(0))?;
        rows.map(|j| Ok(serde_json::from_str(&j?)?)).collect()
    }

    /// Moves an item to the trash (a tombstone that sync can carry).
    pub fn delete(&mut self, id: Uuid) -> Result<()> {
        let mut item = self.get(id)?;
        item.deleted = true;
        self.put(&mut item)
    }

    /// Stores an attachment (image, file) encrypted, content-addressed by the
    /// BLAKE3 hash of its plaintext. Storing the same bytes twice is a no-op.
    pub fn put_blob(&mut self, data: &[u8]) -> Result<BlobRef> {
        let hash = blake3::hash(data).to_hex().to_string();
        let path = self.blob_path(&hash);
        if !path.exists() {
            std::fs::create_dir_all(path.parent().expect("blob path has a parent"))?;
            let sealed = crypto::seal(&self.master.subkey("blob"), blob_aad(&hash).as_bytes(), data);
            write_private(&path, &sealed)?;
        }
        Ok(BlobRef(hash))
    }

    /// Reads and decrypts an attachment. Fails if it was altered.
    pub fn get_blob(&self, blob: &BlobRef) -> Result<Vec<u8>> {
        if !is_hash(&blob.0) {
            return Err(Error::NotFound);
        }
        let path = self.blob_path(&blob.0);
        let sealed = std::fs::read(&path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Error::NotFound,
            _ => Error::Io(e),
        })?;
        let data = crypto::open(&self.master.subkey("blob"), blob_aad(&blob.0).as_bytes(), &sealed)?;
        if blake3::hash(&data).to_hex().as_str() != blob.0 {
            return Err(Error::Decrypt);
        }
        Ok(data)
    }

    fn blob_path(&self, hash: &str) -> PathBuf {
        self.dir.join("blobs").join(&hash[..2]).join(hash)
    }

    /// Case-insensitive search over titles and text, newest first.
    /// `section = None` searches every section (used by the link picker).
    pub fn search(&self, query: &str, section: Option<Section>) -> Result<Vec<Item>> {
        let q = query.trim().to_lowercase();
        let sections: Vec<Section> = match section {
            Some(s) => vec![s],
            None => Section::ALL.to_vec(),
        };
        let mut out = Vec::new();
        for s in sections {
            for item in self.list(s, false)? {
                if q.is_empty()
                    || item.title.to_lowercase().contains(&q)
                    || item.body.plain_text().to_lowercase().contains(&q)
                {
                    out.push(item);
                }
            }
        }
        out.sort_by_key(|i| std::cmp::Reverse(i.updated));
        Ok(out)
    }

    /// Permanently removes an item (used by "empty trash"). Its attachments are
    /// left for a later garbage-collection pass.
    pub fn purge(&mut self, id: Uuid) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM links WHERE src = ?1", [id.to_string()])?;
        tx.execute("DELETE FROM items WHERE id = ?1", [id.to_string()])?;
        tx.commit()?;
        Ok(())
    }

    /// Every item in the trash, in any section, newest first.
    pub fn trash(&self) -> Result<Vec<Item>> {
        let mut stmt = self.db.prepare(
            "SELECT json FROM items WHERE deleted = 1 ORDER BY updated_ms DESC, updated_c DESC",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.map(|j| Ok(serde_json::from_str(&j?)?)).collect()
    }

    /// Items (in any section) whose body links to `id`.
    pub fn backlinks(&self, id: Uuid) -> Result<Vec<Item>> {
        let mut stmt = self.db.prepare(
            "SELECT i.json FROM links l JOIN items i ON i.id = l.src
             WHERE l.dst = ?1 AND i.deleted = 0 ORDER BY i.updated_ms DESC",
        )?;
        let rows = stmt.query_map([id.to_string()], |r| r.get::<_, String>(0))?;
        rows.map(|j| Ok(serde_json::from_str(&j?)?)).collect()
    }
}

fn blob_aad(hash: &str) -> String {
    format!("pim/v1/blob/{hash}")
}

fn is_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn open_db(path: &Path, master: &Key) -> Result<Connection> {
    let db = Connection::open(path)?;
    let k = master.subkey("local-db");
    // Raw-key form: SQLCipher uses the 256-bit key as-is (no extra PBKDF).
    let pragma = zeroize::Zeroizing::new(format!("PRAGMA key = \"x'{}'\";", crate::hex::encode(k.as_bytes())));
    db.execute_batch(&pragma)?;
    // Fails here (SQLITE_NOTADB) if the key is wrong.
    db.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))
        .map_err(|_| Error::Decrypt)?;
    db.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
    Ok(db)
}

/// Makes the vault directory private to its owner (0700 on Unix). Everything
/// inside is encrypted; this keeps other local accounts from even listing it.
fn restrict_dir(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let _ = dir;
    Ok(())
}

/// Sets the database and its WAL/SHM side files to 0600 (SQLite creates them
/// with the process umask, usually 0644).
fn restrict_db_files(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    for name in [DB_FILE.to_string(), format!("{DB_FILE}-wal"), format!("{DB_FILE}-shm")] {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join(name);
        if p.exists() {
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600))?;
        }
    }
    let _ = dir;
    Ok(())
}

/// Writes a file readable only by the owner (0600 on Unix).
fn write_private(path: &Path, data: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    {
        use std::io::Write;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Block, Marks, Span};

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pim-test-{name}-{}", Uuid::now_v7()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn new_vault(dir: &Path) -> Vault {
        Vault::create_with_kdf(dir, "test-password", KdfParams::insecure_for_tests()).unwrap()
    }

    #[test]
    fn create_put_reopen() {
        let dir = tmpdir("reopen");
        let id;
        {
            let mut v = new_vault(&dir);
            let mut n = Item::new(Section::Note, "Groceries secret-word");
            n.body.blocks.push(Block::Paragraph { content: vec![Span::plain("milk")] });
            v.put(&mut n).unwrap();
            id = n.id;
        }
        let v = Vault::open(&dir, "test-password").unwrap();
        let n = v.get(id).unwrap();
        assert_eq!(n.title, "Groceries secret-word");
        assert_eq!(v.list(Section::Note, false).unwrap().len(), 1);
        assert!(v.list(Section::Memo, false).unwrap().is_empty());
        assert!(matches!(Vault::open(&dir, "wrong"), Err(Error::Decrypt)));
        assert!(matches!(Vault::create(&dir, "another-password"), Err(Error::VaultExists(_))));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn security_key_slots() {
        let dir = tmpdir("slots");
        let secret = [7u8; 32];
        let id;
        {
            let mut v = new_vault(&dir);
            let mut n = Item::new(Section::Note, "behind a yubikey");
            v.put(&mut n).unwrap();
            id = v.add_key_slot("YubiKey keychain", "pim", b"cred-1", &[1u8; 32], &secret).unwrap().id;
            v.add_key_slot("YubiKey backup", "pim", b"cred-2", &[2u8; 32], &[9u8; 32]).unwrap();
        }
        // Public info readable while locked; the sealed key is not exposed.
        let slots = Vault::key_slots_at(&dir).unwrap();
        assert_eq!(slots.iter().map(|s| s.label.as_str()).collect::<Vec<_>>(), ["YubiKey keychain", "YubiKey backup"]);
        assert_eq!(slots[0].credential_id, b"cred-1");
        // Right secret opens; wrong secret or another slot's secret doesn't.
        let v = Vault::open_with_key_slot(&dir, id, &secret).unwrap();
        assert_eq!(v.list(Section::Note, false).unwrap().len(), 1);
        drop(v);
        assert!(matches!(Vault::open_with_key_slot(&dir, id, &[9u8; 32]), Err(Error::Decrypt)));
        assert!(matches!(Vault::open_with_key_slot(&dir, id, &[7u8; 16]), Err(Error::InvalidKey)));
        // The password still works, and changing it keeps the key slots.
        let mut v = Vault::open(&dir, "test-password").unwrap();
        v.change_password("another-password").unwrap();
        assert_eq!(v.key_slots().unwrap().len(), 2);
        drop(v);
        assert!(Vault::open_with_key_slot(&dir, id, &secret).is_ok());
        // Removing a slot stops it from working.
        let mut v = Vault::open(&dir, "another-password").unwrap();
        v.remove_key_slot(id).unwrap();
        drop(v);
        assert!(matches!(Vault::open_with_key_slot(&dir, id, &secret), Err(Error::NotFound)));
        assert_eq!(Vault::key_slots_at(&dir).unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn password_rules_and_normalization() {
        let dir = tmpdir("nfc");
        assert!(matches!(
            Vault::create_with_kdf(&dir, "short", KdfParams::insecure_for_tests()),
            Err(Error::PasswordTooShort(8))
        ));
        let composed = "p\u{00e4}ssw\u{00f6}rd-1";
        let decomposed = "pa\u{0308}sswo\u{0308}rd-1";
        drop(Vault::create_with_kdf(&dir, decomposed, KdfParams::insecure_for_tests()).unwrap());
        // Typed differently on another device: still opens.
        assert!(Vault::open(&dir, composed).is_ok());
        let mut v = Vault::open(&dir, decomposed).unwrap();
        assert!(matches!(v.change_password(&"x".repeat(1025)), Err(Error::PasswordTooLong(1024))));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn legacy_unnormalized_vault_is_upgraded() {
        let dir = tmpdir("legacy");
        let decomposed = "pa\u{0308}sswo\u{0308}rd-1";
        {
            // Simulate a vault from before normalization: header wrapped with raw NFD bytes.
            let v = new_vault(&dir);
            let header = VaultHeader {
                format: FORMAT,
                vault_id: v.vault_id,
                master: WrappedKey::wrap(&v.master, decomposed.as_bytes(), KdfParams::insecure_for_tests()).unwrap(),
                slots: Vec::new(),
            };
            write_private(&dir.join(VAULT_FILE), &serde_json::to_vec(&header).unwrap()).unwrap();
        }
        assert!(Vault::open(&dir, "p\u{00e4}ssw\u{00f6}rd-1").is_err()); // other form fails before upgrade
        drop(Vault::open(&dir, decomposed).unwrap()); // raw form works and upgrades the header
        assert!(Vault::open(&dir, "p\u{00e4}ssw\u{00f6}rd-1").is_ok()); // now both forms work
        assert!(Vault::open(&dir, decomposed).is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn database_file_is_encrypted() {
        let dir = tmpdir("enc");
        {
            let mut v = new_vault(&dir);
            let mut n = Item::new(Section::Memo, "PLAINTEXT-CANARY");
            v.put(&mut n).unwrap();
            v.db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").unwrap();
        }
        for f in std::fs::read_dir(&dir).unwrap() {
            let bytes = std::fs::read(f.unwrap().path()).unwrap();
            assert!(!bytes.windows(16).any(|w| w == b"PLAINTEXT-CANARY"));
            assert!(!bytes.starts_with(b"SQLite format 3"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&dir.join(VAULT_FILE)), 0o600);
            assert_eq!(mode(&dir.join(DB_FILE)), 0o600);
            assert_eq!(mode(&dir), 0o700);
            // An older vault with loose permissions is tightened on open.
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
            std::fs::set_permissions(dir.join(DB_FILE), std::fs::Permissions::from_mode(0o644)).unwrap();
            drop(Vault::open(&dir, "test-password").unwrap());
            assert_eq!(mode(&dir), 0o700);
            assert_eq!(mode(&dir.join(DB_FILE)), 0o600);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn change_password() {
        let dir = tmpdir("test-password");
        let mut v = new_vault(&dir);
        let mut n = Item::new(Section::Note, "x");
        v.put(&mut n).unwrap();
        v.change_password("new-password").unwrap();
        drop(v);
        assert!(Vault::open(&dir, "test-password").is_err());
        assert_eq!(Vault::open(&dir, "new-password").unwrap().get(n.id).unwrap().title, "x");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn backlinks_across_sections_and_trash() {
        let dir = tmpdir("links");
        let mut v = new_vault(&dir);
        let mut task = Item::new(Section::Task, "Buy tent");
        v.put(&mut task).unwrap();
        let mut note = Item::new(Section::Note, "Camping plan");
        note.body.blocks.push(Block::Paragraph {
            content: vec![Span {
                text: "tent".into(),
                marks: Marks { link: Some(task.link()), ..Default::default() },
            }],
        });
        v.put(&mut note).unwrap();
        let mut memo = Item::new(Section::Memo, "reminder");
        memo.body.blocks.push(Block::Embed { link: task.link() });
        v.put(&mut memo).unwrap();

        let mut back: Vec<_> = v.backlinks(task.id).unwrap().into_iter().map(|i| i.title).collect();
        back.sort();
        assert_eq!(back, vec!["Camping plan", "reminder"]);

        v.delete(memo.id).unwrap();
        assert_eq!(v.backlinks(task.id).unwrap().len(), 1);
        assert!(v.list(Section::Memo, false).unwrap().is_empty());
        assert_eq!(v.list(Section::Memo, true).unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn blobs_roundtrip_dedupe_and_detect_tampering() {
        let dir = tmpdir("blobs");
        let mut v = new_vault(&dir);
        let data = b"\x89PNG fake image bytes CANARY";
        let a = v.put_blob(data).unwrap();
        let b = v.put_blob(data).unwrap();
        assert_eq!(a, b);
        assert_eq!(v.get_blob(&a).unwrap(), data);
        let path = v.blob_path(&a.0);
        let mut raw = std::fs::read(&path).unwrap();
        assert!(!raw.windows(6).any(|w| w == b"CANARY"));
        raw[30] ^= 1;
        std::fs::write(&path, &raw).unwrap();
        assert!(matches!(v.get_blob(&a), Err(Error::Decrypt)));
        assert!(matches!(v.get_blob(&BlobRef("../../etc/passwd".into())), Err(Error::NotFound)));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn search_titles_and_bodies() {
        let dir = tmpdir("search");
        let mut v = new_vault(&dir);
        let mut a = Item::new(Section::Note, "Camping");
        a.body.blocks.push(Block::Paragraph { content: vec![Span::plain("bring the Tent")] });
        v.put(&mut a).unwrap();
        let mut b = Item::new(Section::Memo, "tent pegs");
        v.put(&mut b).unwrap();
        assert_eq!(v.search("tent", None).unwrap().len(), 2);
        assert_eq!(v.search("TENT", Some(Section::Note)).unwrap().len(), 1);
        assert_eq!(v.search("", Some(Section::Memo)).unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn updated_clock_increases() {
        let dir = tmpdir("clock");
        let mut v = new_vault(&dir);
        let mut n = Item::new(Section::Note, "a");
        v.put(&mut n).unwrap();
        let first = n.updated;
        v.put(&mut n).unwrap();
        assert!(n.updated > first);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
