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
use crate::model::{BlobRef, Fields, Hlc, Item, Section};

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
-- Small settings and lists (e.g. empty note folders). Encrypted with the
-- rest of the database by SQLCipher.
CREATE TABLE IF NOT EXISTS meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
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
        let mut vault = Vault { dir, vault_id, master, db, clock };
        vault.migrate_import_folders()?;
        Ok(vault)
    }

    /// One-time: notes imported before folders existed got their export
    /// folder as a tag. Move them into that folder and drop the tag.
    fn migrate_import_folders(&mut self) -> Result<()> {
        const KEY: &str = "migrated/import-folders-v1";
        if self.meta_get(KEY)?.is_some() {
            return Ok(());
        }
        let rows: Vec<(String, String)> = {
            let mut stmt = self.db.prepare(
                "SELECT i.item_id, i.source_id FROM imports i
                 WHERE i.source IN ('notesnook', 'markdown')",
            )?;
            let r = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            r.collect::<std::result::Result<_, _>>()?
        };
        for (id, source_id) in rows {
            let Ok(id) = Uuid::parse_str(&id) else { continue };
            let Ok(mut item) = self.get(id) else { continue };
            // a/b/Note.md → a/b ; a/b/Note.textbundle/text.markdown → a/b
            let mut dir = crate::folders::parent(&source_id);
            if dir.to_lowercase().ends_with(".textbundle") {
                dir = crate::folders::parent(dir);
            }
            let folder = crate::folders::clean(dir);
            let Fields::Note { folder: f, .. } = &mut item.fields else { continue };
            if folder.is_empty() || !f.is_empty() {
                continue;
            }
            *f = folder.clone();
            item.tags.retain(|t| *t != folder);
            let json = serde_json::to_string(&item)?;
            // Keep the item's own `updated` time: this is housekeeping, not an edit.
            self.db.execute("UPDATE items SET json = ?1 WHERE id = ?2", params![json, id.to_string()])?;
        }
        self.meta_set(KEY, "1")
    }

    fn meta_get(&self, key: &str) -> Result<Option<String>> {
        Ok(self.db.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    fn meta_set(&self, key: &str, value: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    // ───────────── note folders ─────────────

    fn saved_folders(&self) -> Result<Vec<String>> {
        Ok(self.meta_get("note-folders")?.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
    }

    fn save_folders(&self, mut list: Vec<String>) -> Result<()> {
        list.sort();
        list.dedup();
        self.meta_set("note-folders", &serde_json::to_string(&list)?)
    }

    /// Every note folder (made on purpose, or holding notes, plus their
    /// parents), sorted, with how many notes (not in the trash) sit directly
    /// in each.
    pub fn note_folders(&self) -> Result<Vec<(String, usize)>> {
        let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
        for f in self.saved_folders()? {
            for a in crate::folders::with_ancestors(&f) {
                counts.entry(a).or_default();
            }
        }
        for item in self.list(Section::Note, false)? {
            if let Fields::Note { folder, .. } = &item.fields {
                for a in crate::folders::with_ancestors(folder) {
                    counts.entry(a).or_default();
                }
                if !folder.is_empty() {
                    *counts.entry(folder.clone()).or_default() += 1;
                }
            }
        }
        Ok(counts.into_iter().collect())
    }

    /// Creates a (possibly empty) folder. Returns its cleaned path.
    pub fn add_folder(&mut self, path: &str) -> Result<String> {
        let path = crate::folders::clean(path);
        if path.is_empty() {
            return Err(Error::BadFile("Give the folder a name.".into()));
        }
        let mut list = self.saved_folders()?;
        list.push(path.clone());
        self.save_folders(list)?;
        Ok(path)
    }

    /// Renames or moves a folder, with its subfolders and notes.
    pub fn rename_folder(&mut self, from: &str, to: &str) -> Result<String> {
        use crate::folders::{clean, is_within, reparent};
        let (from, to) = (clean(from), clean(to));
        if from.is_empty() || to.is_empty() {
            return Err(Error::BadFile("Give the folder a name.".into()));
        }
        if is_within(&to, &from) && to != from {
            return Err(Error::BadFile("A folder can't go inside itself.".into()));
        }
        let list = self
            .saved_folders()?
            .into_iter()
            .map(|f| if is_within(&f, &from) { reparent(&f, &from, &to) } else { f })
            .chain(std::iter::once(to.clone()))
            .collect();
        self.save_folders(list)?;
        self.move_notes(|f| is_within(f, &from).then(|| reparent(f, &from, &to)))?;
        Ok(to)
    }

    /// Deletes a folder and its subfolders. Their notes move to the deleted
    /// folder's parent (nothing goes to the trash).
    pub fn delete_folder(&mut self, path: &str) -> Result<()> {
        use crate::folders::{clean, is_within, parent};
        let path = clean(path);
        let up = parent(&path).to_string();
        let list = self.saved_folders()?.into_iter().filter(|f| !is_within(f, &path)).collect();
        self.save_folders(list)?;
        self.move_notes(|f| is_within(f, &path).then(|| up.clone()))
    }

    // ───────────── task lists ─────────────

    fn saved_task_lists(&self) -> Result<Vec<String>> {
        Ok(self.meta_get("task-lists")?.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
    }

    fn save_task_lists(&self, mut list: Vec<String>) -> Result<()> {
        list.sort_by_key(|s| s.to_lowercase());
        list.dedup();
        self.meta_set("task-lists", &serde_json::to_string(&list)?)
    }

    /// Every task list (made on purpose, or holding tasks), sorted by name,
    /// with its number of open top-level tasks.
    pub fn task_lists(&self) -> Result<Vec<(String, usize)>> {
        let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
        for l in self.saved_task_lists()? {
            counts.entry(l).or_default();
        }
        for item in self.list(Section::Task, false)? {
            if let Fields::Task(t) = &item.fields {
                if t.list.is_empty() {
                    continue;
                }
                let c = counts.entry(t.list.clone()).or_default();
                if t.is_open() && t.parent.is_none() {
                    *c += 1;
                }
            }
        }
        let mut out: Vec<(String, usize)> = counts.into_iter().collect();
        out.sort_by_key(|(n, _)| n.to_lowercase());
        Ok(out)
    }

    pub fn add_task_list(&mut self, name: &str) -> Result<String> {
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err(Error::BadFile("Give the list a name.".into()));
        }
        let mut lists = self.saved_task_lists()?;
        lists.push(name.clone());
        self.save_task_lists(lists)?;
        Ok(name)
    }

    pub fn rename_task_list(&mut self, from: &str, to: &str) -> Result<String> {
        let to = to.trim().to_string();
        if to.is_empty() {
            return Err(Error::BadFile("Give the list a name.".into()));
        }
        let lists = self.saved_task_lists()?.into_iter().map(|l| if l == from { to.clone() } else { l }).chain([to.clone()]).collect();
        self.save_task_lists(lists)?;
        self.retarget_tasks(from, &to)?;
        Ok(to)
    }

    /// Deletes a list; its tasks move to the Inbox (nothing is trashed).
    pub fn delete_task_list(&mut self, name: &str) -> Result<()> {
        let lists = self.saved_task_lists()?.into_iter().filter(|l| l != name).collect();
        self.save_task_lists(lists)?;
        self.retarget_tasks(name, "")
    }

    fn retarget_tasks(&mut self, from: &str, to: &str) -> Result<()> {
        for mut item in self.list(Section::Task, true)? {
            let changed = match &mut item.fields {
                Fields::Task(t) if t.list == from => {
                    t.list = to.to_string();
                    true
                }
                _ => false,
            };
            if changed {
                self.put(&mut item)?;
            }
        }
        Ok(())
    }

    fn move_notes(&mut self, new_folder: impl Fn(&str) -> Option<String>) -> Result<()> {
        for mut item in self.list(Section::Note, true)? {
            let changed = match &mut item.fields {
                Fields::Note { folder, .. } => match new_folder(folder) {
                    Some(n) if n != *folder => {
                        *folder = n;
                        true
                    }
                    _ => false,
                },
                _ => false,
            };
            if changed {
                self.put(&mut item)?;
            }
        }
        Ok(())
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

    /// Every subtask under a task, any depth, trashed or not.
    pub fn task_descendants(&self, id: Uuid) -> Result<Vec<Item>> {
        let all = self.list(Section::Task, true)?;
        let mut out = Vec::new();
        let mut frontier = vec![id];
        while let Some(p) = frontier.pop() {
            for it in &all {
                if matches!(&it.fields, Fields::Task(t) if t.parent == Some(p)) && !out.iter().any(|o: &Item| o.id == it.id) {
                    frontier.push(it.id);
                    out.push(it.clone());
                }
            }
        }
        Ok(out)
    }

    /// Moves an item to the trash (a tombstone that sync can carry). A
    /// task takes its subtasks with it.
    pub fn delete(&mut self, id: Uuid) -> Result<()> {
        let mut item = self.get(id)?;
        let subs = if item.section == Section::Task { self.task_descendants(id)? } else { Vec::new() };
        item.deleted = true;
        self.put(&mut item)?;
        for mut s in subs.into_iter().filter(|s| !s.deleted) {
            s.deleted = true;
            self.put(&mut s)?;
        }
        Ok(())
    }

    /// Takes an item out of the trash; a task brings its subtasks back. A
    /// subtask whose parent is still in the trash becomes a task of its own.
    pub fn restore(&mut self, id: Uuid) -> Result<()> {
        let mut item = self.get(id)?;
        if let Fields::Task(t) = &mut item.fields {
            if let Some(p) = t.parent {
                if self.get(p).map(|p| p.deleted).unwrap_or(true) {
                    t.parent = None;
                }
            }
        }
        let subs = if item.section == Section::Task { self.task_descendants(id)? } else { Vec::new() };
        item.deleted = false;
        self.put(&mut item)?;
        for mut s in subs.into_iter().filter(|s| s.deleted) {
            s.deleted = false;
            self.put(&mut s)?;
        }
        Ok(())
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
        for s in self.task_descendants(id)? {
            self.purge_one(s.id)?;
        }
        self.purge_one(id)
    }

    fn purge_one(&mut self, id: Uuid) -> Result<()> {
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
    fn note_folders() {
        let dir = tmpdir("folders");
        let mut v = new_vault(&dir);
        let mut a = Item::new(Section::Note, "a");
        a.fields = Fields::Note { folder: "Linux/NixOS".into(), notebook: None, pinned: false, favorite: false };
        v.put(&mut a).unwrap();
        let mut b = Item::new(Section::Note, "b");
        v.put(&mut b).unwrap();
        v.add_folder(" Recipes / ").unwrap();
        let names = |v: &Vault| v.note_folders().unwrap();
        assert_eq!(names(&v), [("Linux".into(), 0), ("Linux/NixOS".into(), 1), ("Recipes".into(), 0)]);
        // Rename moves notes and subfolders.
        v.rename_folder("Linux", "Computers/Linux").unwrap();
        assert!(matches!(&v.get(a.id).unwrap().fields, Fields::Note { folder, .. } if folder == "Computers/Linux/NixOS"));
        assert!(v.rename_folder("Computers", "Computers/Linux/x").is_err());
        // Delete moves notes up to the parent, never to the trash.
        v.delete_folder("Computers/Linux").unwrap();
        let a2 = v.get(a.id).unwrap();
        assert!(!a2.deleted && matches!(&a2.fields, Fields::Note { folder, .. } if folder == "Computers"));
        assert_eq!(names(&v), [("Computers".into(), 1), ("Recipes".into(), 0)]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn subtasks_go_to_trash_and_back_together() {
        let dir = tmpdir("subtrash");
        let mut v = new_vault(&dir);
        let task = |title: &str, parent: Option<Uuid>| {
            let mut it = Item::new(Section::Task, title);
            if let Fields::Task(t) = &mut it.fields {
                t.parent = parent;
            }
            it
        };
        let mut top = task("Top", None);
        v.put(&mut top).unwrap();
        let mut a = task("A", Some(top.id));
        v.put(&mut a).unwrap();
        let mut a1 = task("A1", Some(a.id));
        v.put(&mut a1).unwrap();
        assert_eq!(v.task_descendants(top.id).unwrap().len(), 2);
        v.delete(top.id).unwrap();
        assert!(v.get(a1.id).unwrap().deleted);
        v.restore(top.id).unwrap();
        assert!(!v.get(a1.id).unwrap().deleted && !v.get(a.id).unwrap().deleted);
        // a subtask restored alone, parent still trashed: becomes top-level
        v.delete(top.id).unwrap();
        v.restore(a.id).unwrap();
        assert!(matches!(&v.get(a.id).unwrap().fields, Fields::Task(t) if t.parent.is_none()));
        assert!(!v.get(a1.id).unwrap().deleted);
        v.purge(top.id).unwrap();
        assert!(v.get(top.id).is_err());
    }

    #[test]
    fn task_lists() {
        let dir = tmpdir("tasklists");
        let mut v = new_vault(&dir);
        let mut t = Item::new(Section::Task, "Pay rent");
        if let Fields::Task(f) = &mut t.fields {
            f.list = "Bills".into();
        }
        v.put(&mut t).unwrap();
        v.add_task_list("Errands").unwrap();
        assert_eq!(v.task_lists().unwrap(), [("Bills".into(), 1), ("Errands".into(), 0)]);
        v.rename_task_list("Bills", "Money").unwrap();
        assert!(matches!(&v.get(t.id).unwrap().fields, Fields::Task(f) if f.list == "Money"));
        v.delete_task_list("Money").unwrap();
        let back = v.get(t.id).unwrap();
        assert!(!back.deleted && matches!(&back.fields, Fields::Task(f) if f.list.is_empty()));
        assert_eq!(v.task_lists().unwrap(), [("Errands".into(), 0)]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn import_folder_tags_migrate_to_folders() {
        let dir = tmpdir("migrate");
        let id;
        {
            let mut v = new_vault(&dir);
            // As an older build stored it: folder as a tag, no folder field.
            let mut n = Item::new(Section::Note, "Trip");
            n.tags = vec!["Journal/2026".into(), "travel".into()];
            v.put_imported(&mut n, "notesnook", "Journal/2026/Trip.md").unwrap();
            id = n.id;
            v.db.execute("DELETE FROM meta", []).unwrap();
        }
        let v = Vault::open(&dir, "test-password").unwrap();
        let n = v.get(id).unwrap();
        assert_eq!(n.tags, vec!["travel"]);
        assert!(matches!(&n.fields, Fields::Note { folder, .. } if folder == "Journal/2026"));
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
