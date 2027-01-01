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

use crate::disk;
use crate::password;
use crate::crypto::{self, KdfParams, Key, WrappedKey};
use crate::error::{Error, Result};
use crate::links;
use crate::model::{BlobRef, Block, Fields, Hlc, Item, Section};
use crate::sync::{merge_items, merge_set, relate, Envelope, Record, Relation, Version, ENVELOPE_VERSION};

pub(crate) const VAULT_FILE: &str = "vault.json";
const HEADER_DIRTY: &str = "sync/header-dirty";
/// Settings that sync (as string sets).
const SYNCED_META: [&str; 4] = ["task-lists", "note-folders", "shopping-lists", FOLDER_COLORS];
const FOLDER_COLORS: &str = "note-folder-colors";
/// Where a device kept its own until 0.2.22.
const OLD_FOLDER_COLORS: &str = "folder-colors";
/// Given by the app; anything else counts more.
const COLOR_AUTO: i64 = 0;
/// From before colors synced, or carried over by a rename.
const COLOR_KEPT: i64 = 1;
pub(crate) const DB_FILE: &str = "pim.db";
const FORMAT: u32 = 1;
/// A vault whose master key was replaced: versions before 0.2.12 can't follow.
pub(crate) const FORMAT_ROTATED: u32 = 2;

#[derive(Serialize, Deserialize)]
pub(crate) struct VaultHeader {
    pub(crate) format: u32,
    pub(crate) vault_id: Uuid,
    /// The master key under the password (always present: the fallback).
    pub(crate) master: WrappedKey,
    /// More ways to unlock (security keys). Older builds ignore this field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) slots: Vec<KeySlot>,
    /// Raised by every change, so an older header is recognized as such.
    #[serde(default)]
    pub(crate) rev: u64,
    /// How often the master key was replaced (see [`crate::rotate`]).
    #[serde(default, skip_serializing_if = "no_epoch")]
    pub(crate) epoch: u32,
    /// The earlier master keys, sealed under this one.
    #[serde(default, skip_serializing_if = "Vec::is_empty", with = "crate::hex::serde_bytes")]
    pub(crate) previous: Vec<u8>,
    /// Keyed hash of everything else under a key derived from the master
    /// key: only someone who can open the vault can make a header that other
    /// devices take over. Absent: written before 0.2.10.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) mac: Option<String>,
}

fn no_epoch(e: &u32) -> bool {
    *e == 0
}

/// What [`Vault::check_remote_header`] made of the sync target's header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderCheck {
    /// Nothing to do (or this device's own is to be uploaded).
    Kept,
    /// The password or security keys changed on another device: taken over.
    Taken,
    /// Damaged, altered, or from a device that needs an update: ignored.
    Rejected,
    /// The master key was replaced on another device: the new password is
    /// needed ([`Vault::receive_rotation`]). Not checked yet.
    Rotated,
    /// From before this device's master key: an old copy of the target.
    Outdated,
}

/// JSON with sorted keys, so every device hashes the same bytes.
fn canonical(v: &serde_json::Value, out: &mut String) {
    match v {
        serde_json::Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            out.push('{');
            for k in keys {
                out.push_str(&serde_json::Value::String(k.clone()).to_string());
                out.push(':');
                canonical(&m[k], out);
                out.push(',');
            }
            out.push('}');
        }
        serde_json::Value::Array(a) => {
            out.push('[');
            for x in a {
                canonical(x, out);
                out.push(',');
            }
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

/// A header's content without its mac, and the mac.
pub(crate) fn header_parts(bytes: &[u8]) -> Result<(String, Option<blake3::Hash>)> {
    let mut v: serde_json::Value = serde_json::from_slice(bytes)?;
    let o = v.as_object_mut().ok_or(Error::Decrypt)?;
    let mac = o.remove("mac").and_then(|m| blake3::Hash::from_hex(m.as_str()?).ok());
    // Written before `rev` existed: the same as 0.
    o.entry("rev").or_insert(serde_json::json!(0));
    let mut s = String::new();
    canonical(&v, &mut s);
    Ok((s, mac))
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

/// In place of a relying party: marks the slot of the recovery key. Versions
/// that don't know it keep the slot and offer it to no security key.
const RECOVERY: &str = "recovery";

impl KeySlot {
    pub fn is_recovery(&self) -> bool {
        self.rp_id == RECOVERY
    }
}

/// What unlocks a slot. Each has its own label, so one never opens the other.
#[derive(Clone, Copy)]
enum SlotKind {
    SecurityKey,
    Recovery,
}

fn slot_key(kind: SlotKind, vault_id: Uuid, slot_id: Uuid, secret: &[u8]) -> Result<Key> {
    let secret: [u8; 32] = secret.try_into().map_err(|_| Error::InvalidKey)?;
    let ikm = Zeroizing::new(secret);
    let label = match kind {
        SlotKind::SecurityKey => "fido2-slot",
        SlotKind::Recovery => "recovery-slot",
    };
    Ok(Key::from_bytes(*ikm).subkey(&format!("pim/v1/{label}/{vault_id}/{slot_id}")))
}

fn slot_aad(vault_id: Uuid, slot_id: Uuid) -> Vec<u8> {
    format!("pim/v1/key-slot/{vault_id}/{slot_id}").into_bytes()
}

pub(crate) fn read_header(dir: &Path) -> Result<VaultHeader> {
    parse_header(&header_file(dir)?)
}

fn header_file(dir: &Path) -> Result<Vec<u8>> {
    let header_path = dir.join(VAULT_FILE);
    if !disk::exists(&header_path) {
        return Err(Error::NoVault(dir.display().to_string()));
    }
    Ok(disk::read(&header_path)?)
}

/// Refuses a header that was altered by someone who can't open the vault,
/// before anything is made from it. One without a mac (from before 0.2.10)
/// is fine for a vault that is already here, but not when joining: a
/// dishonest server could simply leave the mac out.
fn check_header_mac(dir: &Path, master: &Key, bytes: &[u8]) -> Result<()> {
    if parse_header(bytes)?.mac.is_none() {
        if disk::exists(&dir.join(DB_FILE)) {
            return Ok(());
        }
        return Err(Error::BadFile(
            "The vault information isn't signed. Update Tenebrary on a device that already has this vault, sync it once, then try again.".into(),
        ));
    }
    let (content, mac) = header_parts(bytes)?;
    if mac != Some(header_mac(master, &content)) {
        return Err(Error::BadFile("The vault information (vault.json) was altered or damaged, so it wasn't used.".into()));
    }
    Ok(())
}

pub(crate) fn parse_header(bytes: &[u8]) -> Result<VaultHeader> {
    let header: VaultHeader = serde_json::from_slice(bytes)?;
    if !(FORMAT..=FORMAT_ROTATED).contains(&header.format) {
        return Err(Error::UnsupportedVersion(header.format as u8));
    }
    Ok(header)
}

/// The header as stored, with its mac.
pub(crate) fn sealed_header(master: &Key, mut header: VaultHeader) -> Result<Vec<u8>> {
    header.mac = None;
    let (content, _) = header_parts(&serde_json::to_vec(&header)?)?;
    header.mac = Some(header_mac(master, &content).to_hex().to_string());
    Ok(serde_json::to_vec_pretty(&header)?)
}

pub(crate) fn header_mac(master: &Key, content: &str) -> blake3::Hash {
    blake3::keyed_hash(master.subkey("header-mac/v1").as_bytes(), content.as_bytes())
}

/// The header opened but the database didn't: a password change was cut off
/// halfway.
fn interrupted(dir: &Path, e: Error) -> Error {
    if matches!(e, Error::Decrypt) && disk::exists(&dir.join(crate::rotate::NEXT_FILE)) {
        return Error::BadFile("A password change was interrupted. Unlock with the new password to finish it.".into());
    }
    e
}

pub struct Vault {
    pub(crate) dir: PathBuf,
    pub(crate) vault_id: Uuid,
    pub(crate) epoch: u32,
    pub(crate) master: Key,
    pub(crate) db: Connection,
    pub(crate) clock: Hlc,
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
-- Sync: per item, whether it has changes not yet uploaded, and the last
-- version both this device and the sync target agreed on (the merge base).
CREATE TABLE IF NOT EXISTS sync_items (
    item_id TEXT PRIMARY KEY,
    dirty   INTEGER NOT NULL DEFAULT 1,
    base    TEXT
);
-- Items deleted for good here that other devices still need to hear about.
CREATE TABLE IF NOT EXISTS sync_purges (item_id TEXT PRIMARY KEY);
-- Every item ever deleted for good, and the edits that deletion knew of, so
-- an old copy doesn't bring it back.
CREATE TABLE IF NOT EXISTS sync_tombs (item_id TEXT PRIMARY KEY, version TEXT NOT NULL);
-- Attachments already on the sync target.
";

impl Vault {
    /// Creates a new vault in `dir` (created if missing; must not already hold a vault).
    pub fn create(dir: impl AsRef<Path>, password: &str) -> Result<Vault> {
        Self::create_with_kdf(dir, password, KdfParams::new_random())
    }

    pub fn create_with_kdf(dir: impl AsRef<Path>, password: &str, kdf: KdfParams) -> Result<Vault> {
        let dir = dir.as_ref().to_path_buf();
        disk::create_dir_all(&dir)?;
        let header_path = dir.join(VAULT_FILE);
        if disk::exists(&header_path) || disk::exists(&dir.join(DB_FILE)) {
            return Err(Error::VaultExists(dir.display().to_string()));
        }
        password::check_new(password)?;
        let master = Key::random();
        let vault_id = Uuid::now_v7();
        let header = VaultHeader {
            format: FORMAT,
            vault_id,
            master: WrappedKey::wrap(&master, password::normalize(password).as_bytes(), kdf)?,
            slots: Vec::new(),
            rev: 0,
            epoch: 0,
            previous: Vec::new(),
            mac: None,
        };
        restrict_dir(&dir)?;
        write_private(&header_path, &sealed_header(&master, header)?)?;
        let db = open_db(&dir.join(DB_FILE), &master)?;
        db.execute_batch(SCHEMA)?;
        restrict_db_files(&dir)?;
        let vault = Vault { dir, vault_id, epoch: 0, master, db, clock: Hlc::default() };
        vault.init_sync()?;
        Ok(vault)
    }

    /// Opens an existing vault. A wrong password gives [`Error::Decrypt`].
    pub fn open(dir: impl AsRef<Path>, password: &str) -> Result<Vault> {
        let dir = dir.as_ref().to_path_buf();
        let nfc = password::normalize(password);
        if let Some(v) = Self::resume_rotation(&dir, &nfc)? {
            return Ok(v);
        }
        let at = dir.clone();
        let bytes = header_file(&dir)?;
        let header = parse_header(&bytes)?;
        let (master, legacy) = match header.master.unwrap(nfc.as_bytes()) {
            Ok(k) => (k, false),
            // Vaults made before passwords were normalized used the raw bytes.
            Err(Error::Decrypt) if nfc.as_str() != password => (header.master.unwrap(password.as_bytes())?, true),
            Err(e) => return Err(e),
        };
        check_header_mac(&dir, &master, &bytes)?;
        let vault = Self::open_with_master(dir, header.vault_id, header.epoch, master).map_err(|e| interrupted(&at, e))?;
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
        Self::open_slot(dir.as_ref(), SlotKind::SecurityKey, |s| s.id == slot_id && !s.is_recovery(), secret)
    }

    /// When the recovery key of the vault in `dir` was made, if it has one.
    /// Needs no password.
    pub fn recovery_key_at(dir: impl AsRef<Path>) -> Result<Option<u64>> {
        Ok(read_header(dir.as_ref())?.slots.iter().find(|s| s.is_recovery()).map(|s| s.created_ms))
    }

    /// Opens the vault with its recovery key's words.
    /// [`Error::RecoveryWords`]: they can't be right; [`Error::Decrypt`]: they
    /// are another key's; [`Error::NotFound`]: this vault has none.
    pub fn open_with_recovery_key(dir: impl AsRef<Path>, words: &str) -> Result<Vault> {
        let secret = crate::recovery::from_words(words)?;
        Self::open_slot(dir.as_ref(), SlotKind::Recovery, KeySlot::is_recovery, &secret[..])
    }

    fn open_slot(dir: &Path, kind: SlotKind, which: impl Fn(&KeySlot) -> bool, secret: &[u8]) -> Result<Vault> {
        let dir = dir.to_path_buf();
        let header_bytes = header_file(&dir)?;
        let header = parse_header(&header_bytes)?;
        let slot = header.slots.iter().find(|s| which(s)).ok_or(Error::NotFound)?;
        let kek = slot_key(kind, header.vault_id, slot.id, secret)?;
        let mut bytes = crypto::open(&kek, &slot_aad(header.vault_id, slot.id), &slot.sealed)?;
        let arr: [u8; 32] = bytes.as_slice().try_into().map_err(|_| Error::Decrypt)?;
        bytes.zeroize();
        let master = Key::from_bytes(arr);
        check_header_mac(&dir, &master, &header_bytes)?;
        let at = dir.clone();
        Self::open_with_master(dir, header.vault_id, header.epoch, master).map_err(|e| interrupted(&at, e))
    }

    pub(crate) fn open_with_master(dir: PathBuf, vault_id: Uuid, epoch: u32, master: Key) -> Result<Vault> {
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
        let mut vault = Vault { dir, vault_id, epoch, master, db, clock };
        vault.migrate_import_folders()?;
        vault.init_sync()?;
        vault.check_own_header()?;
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
        self.meta_set_synced("note-folders", &serde_json::to_string(&list)?)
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
        // a renamed main folder keeps its color
        let mut colors = self.saved_colors()?;
        if to != from && !to.contains('/') && !colors.contains_key(&to) {
            if let Some((when, c)) = colors.remove(&from) {
                colors.insert(to.clone(), (when.max(COLOR_KEPT), c));
                self.save_colors(&colors)?;
            }
        }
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
        let mut colors = self.saved_colors()?;
        if colors.remove(&path).is_some() {
            self.save_colors(&colors)?;
        }
        self.move_notes(|f| is_within(f, &path).then(|| up.clone()))
    }

    /// Colors of main folders as they sync: `"<when> <color> <folder>"`.
    /// `when` is the time of a pick in ms, [`COLOR_KEPT`] or [`COLOR_AUTO`].
    /// Two devices can each have added one for a folder: the latest counts,
    /// then the lowest number, so every device shows the same.
    fn saved_colors(&self) -> Result<std::collections::BTreeMap<String, (i64, usize)>> {
        let list: Vec<String> = self.meta_json(FOLDER_COLORS)?.unwrap_or_default();
        let mut out: std::collections::BTreeMap<String, (i64, usize)> = Default::default();
        let entry = |e: &str| -> Option<(String, (i64, usize))> {
            let mut p = e.splitn(3, ' ');
            let at = (p.next()?.parse().ok()?, p.next()?.parse().ok()?);
            Some((p.next()?.to_string(), at))
        };
        let rank = |(when, color): (i64, usize)| (when, std::cmp::Reverse(color));
        for (name, new) in list.iter().filter_map(|e| entry(e)) {
            if out.get(&name).is_none_or(|old| rank(new) > rank(*old)) {
                out.insert(name, new);
            }
        }
        // Until 0.2.22 they were kept on each device only. Written with the
        // next change; see folder_colors.
        let old: std::collections::BTreeMap<String, usize> = self.meta_json(OLD_FOLDER_COLORS)?.unwrap_or_default();
        for (name, color) in old {
            if out.get(&name).is_none_or(|(when, _)| *when < COLOR_KEPT) {
                out.insert(name, (COLOR_KEPT, color));
            }
        }
        Ok(out)
    }

    fn save_colors(&self, colors: &std::collections::BTreeMap<String, (i64, usize)>) -> Result<()> {
        let list: Vec<String> = colors.iter().map(|(name, (when, color))| format!("{when} {color} {name}")).collect();
        self.meta_set_synced(FOLDER_COLORS, &serde_json::to_string(&list)?)?;
        self.db.execute("DELETE FROM meta WHERE key = ?1", [OLD_FOLDER_COLORS])?;
        Ok(())
    }

    /// A color number (0..`palette`) for every main folder, the same on every
    /// device. New folders get the least used one and keep it.
    pub fn folder_colors(&self, palette: usize) -> Result<std::collections::BTreeMap<String, usize>> {
        let palette = palette.max(1);
        let mut all = self.saved_colors()?;
        let mut new = self.meta_get(OLD_FOLDER_COLORS)?.is_some();
        let tops: std::collections::BTreeSet<String> =
            self.note_folders()?.into_iter().map(|(p, _)| p).filter(|p| !p.contains('/')).collect();
        let mut now: std::collections::BTreeMap<String, usize> =
            tops.iter().filter_map(|n| all.get(n).map(|(_, c)| (n.clone(), c % palette))).collect();
        for name in tops {
            if !now.contains_key(&name) {
                // of those, rather not one a folder that isn't here now has:
                // it may come back
                let used = |c: &usize| (now.values().filter(|v| *v == c).count(), all.values().filter(|(_, v)| v % palette == *c).count());
                let least = (0..palette).min_by_key(used).unwrap_or(0);
                all.insert(name.clone(), (COLOR_AUTO, least));
                now.insert(name, least);
                new = true;
            }
        }
        // A color whose folder isn't here stays: the folder may still be on
        // its way from another device.
        if new {
            self.save_colors(&all)?;
        }
        Ok(now)
    }

    pub fn set_folder_color(&mut self, name: &str, color: usize) -> Result<()> {
        let mut all = self.saved_colors()?;
        let last = all.get(name).map_or(0, |(when, _)| *when);
        all.insert(name.to_string(), ((Hlc::now_millis() as i64).max(last + 1), color));
        self.save_colors(&all)
    }

    // ───────────── task lists ─────────────

    /// Folders of task lists ("Computer" of "Computer/NixOS") that are folded
    /// in the sidebar. This device only, like [`Vault::collapsed_tasks`].
    pub fn folded_lists(&self) -> Result<std::collections::BTreeSet<String>> {
        Ok(self.meta_json("lists-folded")?.unwrap_or_default())
    }

    pub fn set_list_folded(&mut self, path: &str, folded: bool) -> Result<()> {
        let mut set = self.folded_lists()?;
        let changed = if folded { set.insert(path.to_string()) } else { set.remove(path) };
        if changed {
            self.meta_set("lists-folded", &serde_json::to_string(&set)?)?;
        }
        Ok(())
    }

    fn saved_task_lists(&self) -> Result<Vec<String>> {
        Ok(self.meta_get("task-lists")?.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
    }

    fn save_task_lists(&self, mut list: Vec<String>) -> Result<()> {
        list.sort_by_key(|s| s.to_lowercase());
        list.dedup();
        self.meta_set_synced("task-lists", &serde_json::to_string(&list)?)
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

    /// Lists used for shopping (see `pim_app::App::list_tasks`).
    pub fn shopping_lists(&self) -> Result<std::collections::BTreeSet<String>> {
        Ok(self.meta_get("shopping-lists")?.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
    }

    pub fn set_shopping_list(&mut self, name: &str, on: bool) -> Result<()> {
        let mut set = self.shopping_lists()?;
        let changed = if on { set.insert(name.to_string()) } else { set.remove(name) };
        if changed {
            self.meta_set_synced("shopping-lists", &serde_json::to_string(&set)?)?;
        }
        Ok(())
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
        if to != from && self.shopping_lists()?.contains(from) {
            self.set_shopping_list(from, false)?;
            self.set_shopping_list(&to, true)?;
        }
        Ok(to)
    }

    /// Deletes a list; its tasks move to the Inbox (nothing is trashed).
    pub fn delete_task_list(&mut self, name: &str) -> Result<()> {
        let lists = self.saved_task_lists()?.into_iter().filter(|l| l != name).collect();
        self.save_task_lists(lists)?;
        self.set_shopping_list(name, false)?;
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
        if rp_id == RECOVERY {
            return Err(Error::InvalidKey);
        }
        let mut header = read_header(&self.dir)?;
        let id = Uuid::now_v7();
        let kek = slot_key(SlotKind::SecurityKey, self.vault_id, id, secret)?;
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
        self.save_header(header)?;
        Ok(slot)
    }

    /// Makes these words (from [`crate::recovery::new_words`]) the vault's
    /// recovery key, in place of an earlier one. A new password ends it, as
    /// it does for security keys: the new master key isn't sealed under it.
    pub fn set_recovery_key(&mut self, words: &str) -> Result<()> {
        let secret = crate::recovery::from_words(words)?;
        let id = Uuid::now_v7();
        let kek = slot_key(SlotKind::Recovery, self.vault_id, id, &secret[..])?;
        let mut header = read_header(&self.dir)?;
        header.slots.retain(|s| !s.is_recovery());
        header.slots.push(KeySlot {
            id,
            label: "Recovery key".into(),
            rp_id: RECOVERY.into(),
            credential_id: Vec::new(),
            salt: Vec::new(),
            created_ms: Hlc::now_millis(),
            sealed: crypto::seal(&kek, &slot_aad(self.vault_id, id), self.master.as_bytes()),
        });
        self.save_header(header)
    }

    pub fn remove_recovery_key(&mut self) -> Result<()> {
        let mut header = read_header(&self.dir)?;
        let before = header.slots.len();
        header.slots.retain(|s| !s.is_recovery());
        if header.slots.len() == before {
            return Err(Error::NotFound);
        }
        self.save_header(header)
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
        self.save_header(header)
    }

    /// Stores a changed header, to be uploaded.
    fn save_header(&self, mut header: VaultHeader) -> Result<()> {
        header.rev = Hlc::now_millis().max(header.rev.saturating_add(1));
        write_private(&self.dir.join(VAULT_FILE), &sealed_header(&self.master, header)?)?;
        self.meta_set(HEADER_DIRTY, "1")
    }

    /// Adds the mac to a header written before it existed. (A wrong one was
    /// refused before the vault opened, see [`check_header_mac`].)
    fn check_own_header(&self) -> Result<()> {
        let header = read_header(&self.dir)?;
        if header.mac.is_none() {
            write_private(&self.dir.join(VAULT_FILE), &sealed_header(&self.master, header)?)?;
        }
        Ok(())
    }

    /// A new password with a new master key, for a vault that doesn't sync.
    /// With sync the target has to switch first (see `pim_sync::change_password`).
    /// Whether this is the vault's password. Opens nothing.
    pub fn is_password(&self, password: &str) -> Result<bool> {
        match read_header(self.dir())?.master.unwrap(password::normalize(password).as_bytes()) {
            Ok(_) => Ok(true),
            Err(Error::Decrypt) => Ok(false),
            Err(e) => Err(e),
        }
    }

    pub fn change_password(&mut self, new_password: &str) -> Result<()> {
        let r = self.new_rotation(new_password)?;
        self.rotate(&r, None)
    }

    /// Writes the header with the master key wrapped under an already
    /// normalized password.
    fn rewrap(&self, normalized: &str) -> Result<()> {
        // Keep the security-key slots: only the password slot changes.
        let mut header = read_header(&self.dir)?;
        header.master = WrappedKey::wrap(&self.master, normalized.as_bytes(), KdfParams::new_random())?;
        self.save_header(header)
    }

    /// The vault's folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn vault_id(&self) -> Uuid {
        self.vault_id
    }

    /// Key for a given purpose (sync, blobs, …), derived from the master key.
    pub fn subkey(&self, purpose: &str) -> Key {
        self.master.subkey(purpose)
    }

    fn stored_hlc(&self, id: Uuid) -> Result<Option<Hlc>> {
        Ok(self
            .db
            .query_row("SELECT updated_ms, updated_c FROM items WHERE id = ?1", [id.to_string()], |r| {
                Ok(Hlc { millis: r.get::<_, i64>(0)? as u64, counter: r.get::<_, i64>(1)? as u32 })
            })
            .optional()?)
    }

    /// A second handle on the same open vault (its own database connection),
    /// e.g. for a background sync thread. No password needed.
    pub fn reopen(&self) -> Result<Vault> {
        Self::open_with_master(self.dir.clone(), self.vault_id, self.epoch, self.master.clone())
    }

    fn next_hlc(&mut self) -> Hlc {
        self.clock = self.clock.tick(Hlc::now_millis());
        self.clock
    }

    /// Inserts or replaces an item, stamping `updated` and refreshing its links.
    /// The new stamp is always later than the item's previous one, even if
    /// another handle (sync) stored a newer remote version meanwhile.
    pub fn put(&mut self, item: &mut Item) -> Result<()> {
        if let Some(stored) = self.stored_hlc(item.id)? {
            self.clock = self.clock.max(stored);
        }
        self.clock = self.clock.max(item.updated);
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

    /// Stores a change made on this device, to be uploaded.
    fn write(&mut self, item: &Item, import: Option<(&str, &str)>) -> Result<()> {
        let before = match self.stored_hlc(item.id)? {
            Some(at) => Version::of(&self.sync_row(item.id)?.version, at),
            None => self.tomb(item.id)?.unwrap_or_default(),
        };
        // Later than anything known about it, an earlier deletion included.
        let known = before.latest().max(self.tomb(item.id)?.map(|t| t.latest()).unwrap_or_default());
        let at = if item.updated > known && import.is_none() {
            item.updated
        } else {
            self.clock = self.clock.max(known);
            self.next_hlc()
        };
        let version = before.edited(self.device_id(), at);
        self.write_as(item, import, Some(&version), false, true)
    }

    /// `dirty`: still to upload (false when storing what sync brought in).
    fn write_as(&mut self, item: &Item, import: Option<(&str, &str)>, version: Option<&Version>, rough: bool, dirty: bool) -> Result<()> {
        let version = version.map(serde_json::to_string).transpose()?;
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
        tx.execute(
            "INSERT INTO sync_items (item_id, dirty, version, rough) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(item_id) DO UPDATE SET dirty = excluded.dirty, version = excluded.version, rough = excluded.rough",
            params![item.id.to_string(), dirty, version, rough],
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
                if self.get(p).map(|p| p.deleted || p.section != Section::Task).unwrap_or(true) {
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
        if !disk::exists(&path) {
            disk::create_dir_all(path.parent().expect("blob path has a parent"))?;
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
        let sealed = disk::read(&path).map_err(|e| match e.kind() {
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
            self.purge_here(s.id)?;
        }
        self.purge_here(id)
    }

    fn purge_here(&mut self, id: Uuid) -> Result<()> {
        let mut known = self.tomb(id)?.unwrap_or_default();
        if let Some(at) = self.stored_hlc(id)? {
            known.join(&Version::of(&self.sync_row(id)?.version, at));
        }
        self.clock = self.clock.max(known.latest());
        let at = self.next_hlc();
        self.purge_one(id, &known.edited(self.device_id(), at), true)
    }

    /// Deletes an item for good and remembers which edits that included.
    /// `tell_others`: sync deletes it on other devices, too.
    fn purge_one(&mut self, id: Uuid, version: &Version, tell_others: bool) -> Result<()> {
        let version = serde_json::to_string(version)?;
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM links WHERE src = ?1", [id.to_string()])?;
        tx.execute("DELETE FROM items WHERE id = ?1", [id.to_string()])?;
        tx.execute("DELETE FROM sync_items WHERE item_id = ?1", [id.to_string()])?;
        tx.execute("INSERT OR REPLACE INTO sync_tombs (item_id, version) VALUES (?1, ?2)", [&id.to_string(), &version])?;
        if tell_others {
            tx.execute("INSERT OR IGNORE INTO sync_purges (item_id) VALUES (?1)", [id.to_string()])?;
        }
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

// ───────────────────────────── sync ─────────────────────────────

/// What sync knows about one item.
#[derive(Default)]
struct SyncRow {
    dirty: bool,
    base: Option<Item>,
    version: Option<Version>,
    base_version: Option<Version>,
    rough: bool,
}

/// What applying one remote record did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// Something visible changed here.
    pub changed: bool,
    /// A conflict copy was made.
    pub conflict: bool,
}

impl Vault {
    pub(crate) fn init_schema(&self) -> Result<()> {
        self.db.execute_batch(SCHEMA)?;
        self.init_sync()
    }

    fn init_sync(&self) -> Result<()> {
        // Added in 0.2.10.
        for col in ["version TEXT", "base_version TEXT", "rough INTEGER NOT NULL DEFAULT 0"] {
            let name = col.split(' ').next().unwrap_or(col);
            let has = self
                .db
                .query_row("SELECT 1 FROM pragma_table_info('sync_items') WHERE name = ?1", [name], |_| Ok(()))
                .optional()?
                .is_some();
            if !has {
                self.db.execute_batch(&format!("ALTER TABLE sync_items ADD COLUMN {col}"))?;
            }
        }
        let now = Version::floor(Hlc { millis: Hlc::now_millis(), counter: 0 });
        self.db.execute(
            "INSERT OR IGNORE INTO sync_tombs (item_id, version) SELECT item_id, ?1 FROM sync_purges",
            [serde_json::to_string(&now)?],
        )?;
        if self.meta_get("device-id")?.is_none() {
            self.meta_set("device-id", &Uuid::now_v7().to_string())?;
        }
        // Items from before sync existed: all still to upload.
        self.db.execute("INSERT OR IGNORE INTO sync_items (item_id, dirty) SELECT id, 1 FROM items", [])?;
        Ok(())
    }

    /// This device's id (each copy of the vault has its own).
    pub fn device_id(&self) -> Uuid {
        self.meta_get("device-id").ok().flatten().and_then(|s| Uuid::parse_str(&s).ok()).unwrap_or_default()
    }

    /// Sync engine state (cursors, settings), kept encrypted with the vault.
    pub fn sync_state(&self, key: &str) -> Result<Option<String>> {
        self.meta_get(&format!("sync/state/{key}"))
    }

    pub fn set_sync_state(&self, key: &str, value: &str) -> Result<()> {
        self.meta_set(&format!("sync/state/{key}"), value)
    }

    /// Reminders up to this moment (ms) were already shown on this device.
    /// Not synced: every device shows its own reminders.
    pub fn reminders_seen(&self) -> Result<Option<i64>> {
        Ok(self.meta_get("reminders-seen")?.and_then(|s| s.parse().ok()))
    }

    pub fn set_reminders_seen(&self, ms: i64) -> Result<()> {
        self.meta_set("reminders-seen", &ms.to_string())
    }

    /// Tasks whose subtasks are folded away in lists. Kept on this device
    /// only (not synced): it's how this screen looks, not part of the task.
    pub fn collapsed_tasks(&self) -> Result<std::collections::BTreeSet<Uuid>> {
        Ok(self.meta_get("tasks-collapsed")?.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
    }

    pub fn set_task_collapsed(&mut self, id: Uuid, collapsed: bool) -> Result<()> {
        let mut set = self.collapsed_tasks()?;
        let changed = if collapsed { set.insert(id) } else { set.remove(&id) };
        if changed {
            self.meta_set("tasks-collapsed", &serde_json::to_string(&set)?)?;
        }
        Ok(())
    }

    fn meta_set_synced(&self, key: &str, value: &str) -> Result<()> {
        self.meta_set(key, value)?;
        let prev: Hlc = self.meta_json(&format!("sync/meta-hlc/{key}"))?.unwrap_or_default();
        let at = prev.tick(Hlc::now_millis());
        let version = Version::of(&self.meta_json(&format!("sync/meta-version/{key}"))?, prev).edited(self.device_id(), at);
        self.meta_set(&format!("sync/meta-hlc/{key}"), &serde_json::to_string(&at)?)?;
        self.meta_set(&format!("sync/meta-version/{key}"), &serde_json::to_string(&version)?)?;
        self.meta_set(&format!("sync/meta-dirty/{key}"), "1")
    }

    fn meta_json<T: serde::de::DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        Ok(self.meta_get(key)?.and_then(|j| serde_json::from_str(&j).ok()))
    }

    /// The vault header (wrapped master key + key slots). The sync target
    /// keeps a copy so a new device can sign in with the password.
    pub fn header_bytes(&self) -> Result<Vec<u8>> {
        Ok(disk::read(self.dir.join(VAULT_FILE))?)
    }

    /// True when the password or security keys changed since the header was
    /// last uploaded (or it never was).
    pub fn header_dirty(&self) -> Result<bool> {
        Ok(self.meta_get(HEADER_DIRTY)?.as_deref() != Some("0"))
    }

    pub fn header_uploaded(&self) -> Result<()> {
        self.meta_set(HEADER_DIRTY, "0")
    }

    /// The vault id inside a header, or an error if it isn't one.
    pub fn header_vault_id(bytes: &[u8]) -> Result<Uuid> {
        Ok(parse_header(bytes)?.vault_id)
    }

    /// Looks at the header on the sync target. A newer one that was made by
    /// someone who can open this vault replaces this device's (the password
    /// or security keys changed elsewhere); anything else never does.
    pub fn check_remote_header(&self, bytes: &[u8]) -> Result<HeaderCheck> {
        let Ok(remote) = serde_json::from_slice::<VaultHeader>(bytes) else { return Ok(HeaderCheck::Rejected) };
        if remote.vault_id != self.vault_id {
            return Err(Error::BadFile("sync target holds a different vault".into()));
        }
        match remote.epoch.cmp(&self.epoch) {
            std::cmp::Ordering::Greater => return Ok(HeaderCheck::Rotated),
            std::cmp::Ordering::Less => return Ok(HeaderCheck::Outdated),
            std::cmp::Ordering::Equal => {}
        }
        let (content, mac) = header_parts(bytes)?;
        let genuine = mac == Some(header_mac(&self.master, &content));
        let own_bytes = self.header_bytes()?;
        let own = read_header(&self.dir)?;
        if header_parts(&own_bytes)?.0 == content {
            if !genuine {
                self.meta_set(HEADER_DIRTY, "1")?; // give it the mac
            }
            return Ok(HeaderCheck::Kept);
        }
        if !genuine {
            if mac.is_some() {
                self.meta_set(HEADER_DIRTY, "1")?; // altered: put ours back
            }
            return Ok(HeaderCheck::Rejected);
        }
        if self.header_dirty()? {
            // Changed here, too: this device's change is the later one.
            if own.rev <= remote.rev {
                self.save_header(VaultHeader { rev: remote.rev, ..own })?;
            }
            return Ok(HeaderCheck::Kept);
        }
        if remote.rev < own.rev {
            self.meta_set(HEADER_DIRTY, "1")?; // an old one came back
            return Ok(HeaderCheck::Kept);
        }
        write_private(&self.dir.join(VAULT_FILE), bytes)?;
        Ok(HeaderCheck::Taken)
    }

    /// Gives this copy of the vault a new device id. Used when the sync
    /// target already has records under the old id that this copy didn't
    /// write (it was restored from a backup or copied to another machine).
    pub fn new_device_id(&self) -> Result<Uuid> {
        self.change_device_id(Uuid::now_v7())
    }

    /// Goes on as a device that wrote to the sync target before and kept only
    /// its id. This copy must have read all that device's records.
    pub fn take_device_id(&self, id: Uuid) -> Result<()> {
        self.change_device_id(id).map(|_| ())
    }

    pub(crate) fn change_device_id(&self, id: Uuid) -> Result<Uuid> {
        let old = self.device_id();
        self.meta_set("device-id", &id.to_string())?;
        // What wasn't uploaded yet is the new device's edit: under the old id
        // it would claim to include what the other copy wrote since.
        let moved = |v: Option<Version>, base: Option<Version>| {
            let mut v = v?;
            let at = v.edits.remove(&old)?;
            if let Some(b) = base.and_then(|b| b.edits.get(&old).copied()) {
                v.edits.insert(old, b);
            }
            v.edits.insert(id, at);
            Some(v)
        };
        let dirty: Vec<String> = {
            let mut stmt = self.db.prepare("SELECT item_id FROM sync_items WHERE dirty = 1")?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        for item in dirty {
            let Ok(uuid) = Uuid::parse_str(&item) else { continue };
            let row = self.sync_row(uuid)?;
            if let Some(v) = moved(row.version, row.base_version) {
                self.db.execute("UPDATE sync_items SET version = ?2 WHERE item_id = ?1", [&item, &serde_json::to_string(&v)?])?;
            }
        }
        for key in SYNCED_META {
            if self.meta_get(&format!("sync/meta-dirty/{key}"))?.as_deref() == Some("1") {
                let name = format!("sync/meta-version/{key}");
                if let Some(v) = moved(self.meta_json(&name)?, self.meta_json(&format!("sync/meta-base-version/{key}"))?) {
                    self.meta_set(&name, &serde_json::to_string(&v)?)?;
                }
            }
        }
        Ok(id)
    }

    /// Clears sync engine state (cursors), e.g. after switching targets.
    pub fn reset_sync_state(&self) -> Result<()> {
        self.db.execute("DELETE FROM meta WHERE key LIKE 'sync/state/%'", [])?;
        Ok(())
    }

    /// Marks every item and synced setting as still to upload (a new or
    /// emptied sync target).
    pub fn mark_all_unsynced(&self) -> Result<()> {
        self.db.execute("INSERT OR IGNORE INTO sync_items (item_id, dirty) SELECT id, 1 FROM items", [])?;
        self.db.execute("UPDATE sync_items SET dirty = 1", [])?;
        for key in SYNCED_META {
            if self.meta_get(key)?.is_some() {
                self.meta_set(&format!("sync/meta-dirty/{key}"), "1")?;
            }
        }
        self.meta_set(HEADER_DIRTY, "1")
    }

    /// Joining from another device: writes the header fetched from the sync
    /// target into an empty `dir`. Then [`Vault::open`] (or a security key)
    /// unlocks it and creates the local database, which sync fills.
    pub fn adopt_header(dir: impl AsRef<Path>, bytes: &[u8]) -> Result<Uuid> {
        let dir = dir.as_ref();
        let header = parse_header(bytes)?;
        header.master.kdf.check_bounded()?;
        let id = header.vault_id;
        disk::create_dir_all(dir)?;
        if disk::exists(&dir.join(VAULT_FILE)) || disk::exists(&dir.join(DB_FILE)) {
            return Err(Error::VaultExists(dir.display().to_string()));
        }
        restrict_dir(dir)?;
        write_private(&dir.join(VAULT_FILE), bytes)?;
        Ok(id)
    }

    /// Everything waiting to be uploaded: changed items, changed synced
    /// settings, and purges.
    pub fn sync_pending(&self) -> Result<Vec<Record>> {
        self.records(false)
    }

    /// Everything a new device needs: all items, settings and deletions.
    pub fn sync_snapshot(&self) -> Result<Vec<Record>> {
        self.records(true)
    }

    fn records(&self, all: bool) -> Result<Vec<Record>> {
        let mut out = Vec::new();
        {
            let mut stmt = self.db.prepare(
                "SELECT i.json, s.version, s.rough FROM sync_items s JOIN items i ON i.id = s.item_id
                 WHERE s.dirty = 1 OR ?1 ORDER BY i.updated_ms, i.updated_c",
            )?;
            let rows = stmt.query_map([all], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, bool>(2)?)))?;
            for row in rows {
                let (json, version, rough) = row?;
                let version = version.and_then(|v| serde_json::from_str(&v).ok());
                out.push(Record::Item { item: Box::new(serde_json::from_str(&json)?), version, rough });
            }
        }
        for key in SYNCED_META {
            if (all && self.meta_get(key)?.is_some()) || self.meta_get(&format!("sync/meta-dirty/{key}"))?.as_deref() == Some("1") {
                let value = self.meta_get(key)?.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or(serde_json::json!([]));
                let hlc = self.meta_get(&format!("sync/meta-hlc/{key}"))?.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
                let version = self.meta_json(&format!("sync/meta-version/{key}"))?;
                out.push(Record::Meta { key: key.to_string(), value, hlc, version });
            }
        }
        let mut stmt = self.db.prepare(if all { "SELECT item_id FROM sync_tombs" } else { "SELECT item_id FROM sync_purges" })?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        for id in rows {
            if let Ok(id) = Uuid::parse_str(&id?) {
                out.push(Record::Purge { id, version: self.tomb(id)? });
            }
        }
        Ok(out)
    }

    /// After `sent` reached the sync target: they become the merge base, and
    /// stop being pending unless they changed again meanwhile.
    pub fn sync_done(&mut self, sent: &[Record]) -> Result<()> {
        for r in sent {
            match r {
                Record::Item { item, version, .. } => {
                    let unchanged = self.get(item.id).map(|cur| cur == **item).unwrap_or(false) && self.sync_row(item.id)?.version == *version;
                    self.set_sync_base(item, version, unchanged)?;
                }
                Record::Meta { key, value, hlc, version } => {
                    let cur: Hlc = self.meta_get(&format!("sync/meta-hlc/{key}"))?.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
                    if cur == *hlc {
                        self.meta_set(&format!("sync/meta-dirty/{key}"), "0")?;
                    }
                    self.set_meta_base(key, value, *hlc, version)?;
                }
                // Unless it was deleted again meanwhile, knowing of more.
                Record::Purge { id, version } if self.tomb(*id)? != *version => {}
                Record::Purge { id, .. } => {
                    self.db.execute("DELETE FROM sync_purges WHERE item_id = ?1", [id.to_string()])?;
                }
            }
        }
        Ok(())
    }

    /// Encrypts a record for upload, stamped with this device's id.
    pub fn seal_record(&self, record: &Record) -> Result<Vec<u8>> {
        seal_record_with(&self.master, self.vault_id, self.device_id(), record)
    }

    /// Decrypts a downloaded record. Fails if it was altered or belongs to
    /// another vault.
    pub fn open_record(&self, sealed: &[u8]) -> Result<Envelope> {
        let json = Zeroizing::new(crypto::open(&self.master.subkey(RECORDS), &record_aad(self.vault_id), sealed)?);
        let env: Envelope = serde_json::from_slice(&json)?;
        if env.v > ENVELOPE_VERSION {
            return Err(Error::UnsupportedVersion(env.v as u8));
        }
        Ok(env)
    }

    fn sync_row(&self, id: Uuid) -> Result<SyncRow> {
        fn parsed<T: serde::de::DeserializeOwned>(j: Option<String>) -> Option<T> {
            j.and_then(|j| serde_json::from_str(&j).ok())
        }
        Ok(self
            .db
            .query_row("SELECT dirty, base, version, base_version, rough FROM sync_items WHERE item_id = ?1", [id.to_string()], |r| {
                Ok(SyncRow { dirty: r.get(0)?, base: parsed(r.get(1)?), version: parsed(r.get(2)?), base_version: parsed(r.get(3)?), rough: r.get(4)? })
            })
            .optional()?
            .unwrap_or_default())
    }

    /// The edits known when this item was deleted for good, if it was.
    fn tomb(&self, id: Uuid) -> Result<Option<Version>> {
        let j: Option<String> = self.db.query_row("SELECT version FROM sync_tombs WHERE item_id = ?1", [id.to_string()], |r| r.get(0)).optional()?;
        Ok(j.and_then(|j| serde_json::from_str(&j).ok()))
    }

    fn set_sync_base(&self, item: &Item, version: &Option<Version>, clear_dirty: bool) -> Result<()> {
        let version = version.as_ref().map(serde_json::to_string).transpose()?;
        self.db.execute(
            "UPDATE sync_items SET base = ?2, base_version = ?3, dirty = CASE WHEN ?4 THEN 0 ELSE dirty END WHERE item_id = ?1",
            params![item.id.to_string(), serde_json::to_string(item)?, version, clear_dirty],
        )?;
        Ok(())
    }

    fn set_meta_base(&self, key: &str, value: &serde_json::Value, hlc: Hlc, version: &Option<Version>) -> Result<()> {
        self.meta_set(&format!("sync/meta-base/{key}"), &value.to_string())?;
        self.meta_set(&format!("sync/meta-base-hlc/{key}"), &serde_json::to_string(&hlc)?)?;
        self.meta_set(&format!("sync/meta-base-version/{key}"), &serde_json::to_string(version)?)
    }

    /// Merges a record another device wrote into this vault. The result is
    /// the same whatever order records come in, and however often.
    pub fn apply_remote(&mut self, env: Envelope) -> Result<Applied> {
        if env.device == self.device_id() {
            return Ok(Applied::default());
        }
        match env.record {
            Record::Item { item, version, rough } => self.apply_item(env.device, *item, version, rough),
            Record::Meta { key, value, hlc, version } => self.apply_meta(&key, value, hlc, version),
            Record::Purge { id, version } => self.apply_purge(id, version.unwrap_or_default()),
        }
    }

    fn apply_item(&mut self, device: Uuid, remote: Item, version: Option<Version>, rough: bool) -> Result<Applied> {
        let me = self.device_id();
        let latest = version.as_ref().map(Version::latest).unwrap_or_default();
        self.clock = self.clock.observe(remote.updated.max(latest), Hlc::now_millis());
        if let Some(t) = self.tomb(remote.id)? {
            if version.as_ref().map_or(remote.updated <= t.latest(), |v| t.covers(v)) {
                return Ok(Applied::default());
            }
        }
        let local = match self.get(remote.id) {
            Ok(i) => i,
            Err(Error::NotFound) => {
                self.write_as(&remote, None, version.as_ref(), rough, false)?;
                self.set_sync_base(&remote, &version, true)?;
                return Ok(Applied { changed: true, conflict: false });
            }
            Err(e) => return Err(e),
        };
        let row = self.sync_row(remote.id)?;
        let both = match (&row.version, &version) {
            (None, None) => None,
            (l, r) => {
                let mut v = Version::of(l, local.updated);
                v.join(&Version::of(r, remote.updated));
                Some(v)
            }
        };
        // An edit of ours that wasn't uploaded and that the remote one doesn't
        // include: the others must hear of it even if nothing of it is left,
        // or a later deletion there wouldn't count here.
        let unheard = row.dirty && matches!((&row.version, &version), (Some(l), Some(r)) if !r.covers(l));
        let take = |v: &mut Vault| -> Result<Applied> {
            v.write_as(&remote, None, both.as_ref(), rough, unheard)?;
            v.set_sync_base(&remote, &version, false)?;
            Ok(Applied { changed: remote != local, conflict: false })
        };
        let base = row.base.as_ref().map(|b| (&row.base_version, b.updated));
        let relation = relate((&row.version, local.updated), row.dirty, base, (&version, remote.updated));
        if relation == Relation::Older {
            return Ok(Applied::default());
        }
        if local == remote {
            return take(self);
        }
        let base_ok = match relation {
            Relation::Newer => return take(self),
            // The same edits merged in two ways: every device picks the same one.
            Relation::Same => {
                let rank = |i: &Item, rough: bool| -> Result<(bool, Vec<u8>)> { Ok((!rough, serde_json::to_vec(i)?)) };
                return if rank(&remote, rough)? > rank(&local, row.rough)? { take(self) } else { Ok(Applied::default()) };
            }
            Relation::Apart { base_ok } => base_ok,
            Relation::Older => unreachable!("returned above"),
        };
        let m = merge_items(row.base.as_ref().filter(|_| base_ok), &local, me, &remote, device);
        let mut conflict = false;
        if let Some(c) = &m.conflict {
            if matches!(self.get(c.id), Err(Error::NotFound)) && self.tomb(c.id)?.is_none() {
                self.write(c, None)?;
                conflict = true;
            }
        }
        self.write_as(&m.item, None, both.as_ref(), !base_ok, m.item != remote || unheard)?;
        self.set_sync_base(&remote, &version, false)?;
        Ok(Applied { changed: m.item != local, conflict })
    }

    fn apply_meta(&mut self, key: &str, value: serde_json::Value, hlc: Hlc, version: Option<Version>) -> Result<Applied> {
        if !SYNCED_META.contains(&key) {
            return Ok(Applied::default());
        }
        let name = |what: &str| format!("sync/meta-{what}/{key}");
        let strings = |v: &serde_json::Value| -> Vec<String> { serde_json::from_value(v.clone()).unwrap_or_default() };
        let sorted = |v: &[String]| {
            let mut v = v.to_vec();
            v.sort();
            v
        };
        let remote = strings(&value);
        let stored: Option<Vec<String>> = self.meta_json(key)?;
        let cur: Hlc = self.meta_json(&name("hlc"))?.unwrap_or_default();
        let cur_version: Option<Version> = self.meta_json(&name("version"))?;
        let dirty = self.meta_get(&name("dirty"))?.as_deref() == Some("1");
        let base: Option<Vec<String>> = self.meta_json(&name("base"))?;
        let base_hlc: Hlc = self.meta_json(&name("base-hlc"))?.unwrap_or_default();
        let base_version: Option<Version> = self.meta_json::<Option<Version>>(&name("base-version"))?.flatten();
        let relation = match &stored {
            None => Relation::Newer,
            Some(_) => relate((&cur_version, cur), dirty, base.as_ref().map(|_| (&base_version, base_hlc)), (&version, hlc)),
        };
        let local = stored.unwrap_or_default();
        let merged = match relation {
            Relation::Older => return Ok(Applied::default()),
            Relation::Newer => remote.clone(),
            Relation::Same if sorted(&remote) > sorted(&local) => remote.clone(),
            Relation::Same => return Ok(Applied::default()),
            Relation::Apart { base_ok } => merge_set(base.as_deref().filter(|_| base_ok), &local, &remote),
        };
        self.meta_set(key, &serde_json::to_string(&merged)?)?;
        self.set_meta_base(key, &value, hlc, &version)?;
        let same_as_remote = sorted(&merged) == sorted(&remote);
        let mut at = cur.max(hlc);
        if !same_as_remote {
            at = at.tick(Hlc::now_millis());
        }
        if cur_version.is_some() || version.is_some() {
            let mut both = Version::of(&cur_version, cur);
            both.join(&Version::of(&version, hlc));
            self.meta_set(&name("version"), &serde_json::to_string(&both)?)?;
        }
        self.meta_set(&name("hlc"), &serde_json::to_string(&at)?)?;
        self.meta_set(&name("dirty"), if same_as_remote { "0" } else { "1" })?;
        Ok(Applied { changed: sorted(&merged) != sorted(&local), conflict: false })
    }

    /// Deleted for good elsewhere. An edit that deletion didn't know of wins:
    /// the item stays, here and (once that edit arrives) everywhere.
    fn apply_purge(&mut self, id: Uuid, mut version: Version) -> Result<Applied> {
        self.clock = self.clock.observe(version.latest(), Hlc::now_millis());
        // Written before 0.2.10, by a device that had read everything before.
        let old_style = version.edits.is_empty();
        if let Some(t) = self.tomb(id)? {
            version.join(&t);
        }
        let mut gone = false;
        if let Some(at) = self.stored_hlc(id)? {
            let row = self.sync_row(id)?;
            gone = match &row.version {
                Some(v) if !old_style => version.covers(v),
                _ => !row.dirty,
            };
            if gone {
                version.join(&Version::of(&row.version, at));
            }
        }
        if gone {
            self.purge_one(id, &version, false)?;
        } else {
            self.db.execute(
                "INSERT OR REPLACE INTO sync_tombs (item_id, version) VALUES (?1, ?2)",
                [&id.to_string(), &serde_json::to_string(&version)?],
            )?;
        }
        Ok(Applied { changed: gone, conflict: false })
    }

    // ── attachments over sync ──

    /// Attachments an item's body refers to.
    pub fn blobs_of(item: &Item) -> Vec<BlobRef> {
        let mut out: Vec<BlobRef> = Vec::new();
        for b in &item.body.blocks {
            if let Block::Image { blob, .. } | Block::File { blob, .. } = b {
                if !out.contains(blob) {
                    out.push(blob.clone());
                }
            }
        }
        for (blob, _) in item.body.files() {
            if is_hash(&blob.0) && !out.contains(&blob) {
                out.push(blob);
            }
        }
        out
    }

    /// The name an attachment has on the sync target: a keyed hash, so the
    /// target can't tell which file it is from the plaintext hash.
    pub fn blob_remote_name(&self, blob: &BlobRef) -> String {
        blob_name_with(&self.master, blob)
    }

    pub fn has_blob(&self, blob: &BlobRef) -> bool {
        is_hash(&blob.0) && disk::exists(&self.blob_path(&blob.0))
    }

    /// The attachment's size in bytes, without opening it.
    pub fn blob_size(&self, blob: &BlobRef) -> Option<u64> {
        if !is_hash(&blob.0) {
            return None;
        }
        disk::len(&self.blob_path(&blob.0)).ok().map(|n| n.saturating_sub(crypto::SEAL_OVERHEAD as u64))
    }

    /// The attachment exactly as stored (already encrypted).
    pub fn blob_sealed(&self, blob: &BlobRef) -> Result<Vec<u8>> {
        if !self.has_blob(blob) {
            return Err(Error::NotFound);
        }
        Ok(disk::read(self.blob_path(&blob.0))?)
    }

    /// Stores an attachment downloaded from the sync target after checking
    /// it decrypts to the expected content.
    pub fn put_sealed_blob(&mut self, blob: &BlobRef, sealed: &[u8]) -> Result<()> {
        if !is_hash(&blob.0) {
            return Err(Error::NotFound);
        }
        let data = Zeroizing::new(crypto::open(&self.master.subkey("blob"), blob_aad(&blob.0).as_bytes(), sealed)?);
        if blake3::hash(&data).to_hex().as_str() != blob.0 {
            return Err(Error::Decrypt);
        }
        let path = self.blob_path(&blob.0);
        disk::create_dir_all(path.parent().expect("blob path has a parent"))?;
        write_private(&path, sealed)
    }

    /// Attachments any item refers to, in the trash as well, stored here or not.
    pub fn referenced_blobs(&self) -> Result<Vec<BlobRef>> {
        let mut out = std::collections::BTreeMap::new();
        let mut stmt = self.db.prepare("SELECT json FROM items WHERE instr(json, '\"blob\"') > 0")?;
        for json in stmt.query_map([], |r| r.get::<_, String>(0))? {
            let item: Item = serde_json::from_str(&json?)?;
            out.extend(Self::blobs_of(&item).into_iter().map(|b| (b.0.clone(), b)));
        }
        Ok(out.into_values().collect())
    }

    /// Attachments used by any item and stored here.
    pub fn used_blobs(&self) -> Result<Vec<BlobRef>> {
        let mut out = std::collections::BTreeMap::new();
        for r in self.sync_snapshot()? {
            if let Record::Item { item, .. } = r {
                out.extend(Self::blobs_of(&item).into_iter().filter(|b| self.has_blob(b)).map(|b| (b.0.clone(), b)));
            }
        }
        Ok(out.into_values().collect())
    }

    /// After another device replaced everything on the target: an attachment
    /// only this device has must be put there again.
    pub fn blobs_recheck(&self) -> Result<bool> {
        Ok(self.meta_get("sync/recheck-blobs")?.as_deref() == Some("1"))
    }

    pub fn set_blobs_recheck(&self, on: bool) -> Result<()> {
        self.meta_set("sync/recheck-blobs", if on { "1" } else { "0" })
    }

}

const RECORDS: &str = "sync/v1/records";

fn record_aad(vault_id: Uuid) -> Vec<u8> {
    format!("pim/v1/sync-record/{vault_id}").into_bytes()
}

pub(crate) fn seal_record_with(master: &Key, vault_id: Uuid, device: Uuid, record: &Record) -> Result<Vec<u8>> {
    let env = Envelope { v: ENVELOPE_VERSION, device, record: record.clone() };
    let json = Zeroizing::new(serde_json::to_vec(&env)?);
    Ok(crypto::seal(&master.subkey(RECORDS), &record_aad(vault_id), &json))
}

pub(crate) fn blob_name_with(master: &Key, blob: &BlobRef) -> String {
    let key = master.subkey("sync/v1/blob-name");
    blake3::keyed_hash(key.as_bytes(), blob.0.as_bytes()).to_hex().to_string()
}

pub(crate) fn blob_aad(hash: &str) -> String {
    format!("pim/v1/blob/{hash}")
}

pub(crate) fn is_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub(crate) fn open_db(path: &Path, master: &Key) -> Result<Connection> {
    let db = connect_db(path, master)?;
    // busy_timeout: the app's sync thread has its own connection; writers wait
    // for each other instead of failing.
    db.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 10000;")?;
    Ok(db)
}

/// A bare connection with the right key.
pub(crate) fn connect_db(path: &Path, master: &Key) -> Result<Connection> {
    let db = Connection::open(path)?;
    let k = master.subkey("local-db");
    // Raw-key form: SQLCipher uses the 256-bit key as-is (no extra PBKDF).
    let pragma = zeroize::Zeroizing::new(format!("PRAGMA key = \"x'{}'\";", crate::hex::encode(k.as_bytes())));
    db.execute_batch(&pragma)?;
    // Fails here (SQLITE_NOTADB) if the key is wrong.
    db.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))
        .map_err(|_| Error::Decrypt)?;
    Ok(db)
}

/// Changes the key of an open database (raw-key form, as in [`open_db`]).
pub(crate) fn rekey_pragma(master: &Key) -> Zeroizing<String> {
    Zeroizing::new(format!("PRAGMA rekey = \"x'{}'\";", crate::hex::encode(master.subkey("local-db").as_bytes())))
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
pub(crate) fn restrict_db_files(dir: &Path) -> Result<()> {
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

/// Writes a file readable only by the owner (0600 on Unix), all or nothing.
/// The temporary file has a name of its own: two writers never share one,
/// and nothing that was there before is written into.
pub fn write_private(path: &Path, data: &[u8]) -> Result<()> {
    let tmp = path.with_file_name(format!(".tmp-{}", Uuid::now_v7()));
    let done = write_new_private(&tmp, data).and_then(|_| disk::rename(&tmp, path));
    if done.is_err() {
        let _ = disk::remove_file(&tmp);
    }
    Ok(done?)
}

#[cfg(target_family = "wasm")]
fn write_new_private(tmp: &Path, data: &[u8]) -> std::io::Result<()> {
    disk::write(tmp, data)
}

#[cfg(not(target_family = "wasm"))]
fn write_new_private(tmp: &Path, data: &[u8]) -> std::io::Result<()> {
    {
        use std::io::Write;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Block, Marks, RichDoc, Span};

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pim-test-{name}-{}", Uuid::now_v7()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn new_vault(dir: &Path) -> Vault {
        Vault::create_with_kdf(dir, "test-password", KdfParams::insecure_for_tests()).unwrap()
    }

    /// A second device: joins with the header, like signing in from a new machine.
    fn second_device(a: &Vault, name: &str) -> Vault {
        let d = tmpdir(name);
        Vault::adopt_header(&d, &a.header_bytes().unwrap()).unwrap();
        Vault::open(&d, "test-password").unwrap()
    }

    /// Uploads everything pending on `from` and applies it on `to`.
    fn exchange(from: &mut Vault, to: &mut Vault) -> Vec<Applied> {
        let pending = from.sync_pending().unwrap();
        let mut out = Vec::new();
        for r in &pending {
            let sealed = from.seal_record(r).unwrap();
            out.push(to.apply_remote(to.open_record(&sealed).unwrap()).unwrap());
        }
        from.sync_done(&pending).unwrap();
        out
    }

    #[test]
    fn sync_two_devices() {
        let mut a = new_vault(&tmpdir("sync-a"));
        let mut b = second_device(&a, "sync-b");
        assert_ne!(a.device_id(), b.device_id());
        assert_eq!(a.vault_id(), b.vault_id());

        // A writes a note; B receives it.
        let mut n = Item::new(Section::Note, "Groceries");
        n.body = RichDoc { blocks: vec![Block::Paragraph { content: vec![Span::plain("milk")] }] };
        a.put(&mut n).unwrap();
        a.add_task_list("Errands").unwrap();
        a.set_shopping_list("Errands", true).unwrap();
        exchange(&mut a, &mut b);
        assert!(b.shopping_lists().unwrap().contains("Errands"));
        assert_eq!(b.get(n.id).unwrap().title, "Groceries");
        assert!(b.task_lists().unwrap().iter().any(|l| l.0 == "Errands"));
        // Nothing pending on B: what it received isn't a local change.
        assert!(b.sync_pending().unwrap().is_empty(), "{:?}", b.sync_pending().unwrap());
        assert!(a.sync_pending().unwrap().is_empty());

        // Both edit different fields offline, then sync both ways.
        let mut na = a.get(n.id).unwrap();
        na.title = "Groceries for Sunday".into();
        a.put(&mut na).unwrap();
        let mut nb = b.get(n.id).unwrap();
        nb.tags = vec!["home".into()];
        b.put(&mut nb).unwrap();
        exchange(&mut a, &mut b);
        exchange(&mut b, &mut a);
        exchange(&mut a, &mut b);
        let (fa, fb) = (a.get(n.id).unwrap(), b.get(n.id).unwrap());
        assert_eq!(fa, fb, "both devices end up identical");
        assert_eq!(fa.title, "Groceries for Sunday");
        assert_eq!(fa.tags, ["home"]);

        // Both change the text: the later wins, the other is a conflict copy on both.
        let mut na = a.get(n.id).unwrap();
        na.body = RichDoc { blocks: vec![Block::Paragraph { content: vec![Span::plain("milk, eggs")] }] };
        a.put(&mut na).unwrap();
        let mut nb = b.get(n.id).unwrap();
        nb.body = RichDoc { blocks: vec![Block::Paragraph { content: vec![Span::plain("milk, bread")] }] };
        b.put(&mut nb).unwrap();
        let got = exchange(&mut a, &mut b);
        assert!(got.iter().any(|g| g.conflict), "B sees both changed the text: {got:?}");
        exchange(&mut b, &mut a);
        exchange(&mut a, &mut b);
        exchange(&mut b, &mut a);
        let notes_a = a.list(Section::Note, false).unwrap();
        let notes_b = b.list(Section::Note, false).unwrap();
        assert_eq!(notes_a.len(), 2, "original + one conflict copy");
        assert_eq!(notes_b.len(), 2, "the same copy on both, not two");
        assert_eq!(a.get(n.id).unwrap().body.plain_text().trim(), "milk, bread");
        assert_eq!(a.get(n.id).unwrap(), b.get(n.id).unwrap());

        // Trash, then empty trash on A: gone on B too.
        a.delete(n.id).unwrap();
        exchange(&mut a, &mut b);
        assert!(b.get(n.id).unwrap().deleted);
        a.purge(n.id).unwrap();
        exchange(&mut a, &mut b);
        assert!(matches!(b.get(n.id), Err(Error::NotFound)));
        assert!(a.sync_pending().unwrap().is_empty());
    }

    #[test]
    fn sync_records_and_blobs_are_sealed() {
        let mut a = new_vault(&tmpdir("seal-a"));
        let mut b = second_device(&a, "seal-b");
        let mut n = Item::new(Section::Note, "Secret title");
        let img = a.put_blob(b"picture bytes").unwrap();
        n.body = RichDoc { blocks: vec![Block::Image { blob: img.clone(), alt: String::new(), width: None }] };
        a.put(&mut n).unwrap();
        let sealed = a.seal_record(&Record::Item { item: Box::new(n.clone()), version: None, rough: false }).unwrap();
        assert!(!String::from_utf8_lossy(&sealed).contains("Secret"), "ciphertext only");
        // Another vault can't read it.
        let other = new_vault(&tmpdir("seal-other"));
        assert!(matches!(other.open_record(&sealed), Err(Error::Decrypt)));
        // Attachment: names on the target hide the plaintext hash; B checks content.
        assert_eq!(Vault::blobs_of(&n), std::slice::from_ref(&img));
        assert_ne!(a.blob_remote_name(&img), img.0);
        assert_eq!(a.blob_remote_name(&img), b.blob_remote_name(&img));
        let bytes = a.blob_sealed(&img).unwrap();
        assert!(!b.has_blob(&img));
        assert!(b.put_sealed_blob(&BlobRef("0".repeat(64)), &bytes).is_err(), "wrong hash refused");
        b.put_sealed_blob(&img, &bytes).unwrap();
        assert_eq!(b.get_blob(&img).unwrap(), b"picture bytes");
        // Header: a new security key marks it for upload.
        a.header_uploaded().unwrap();
        assert!(!a.header_dirty().unwrap());
        a.add_key_slot("Key", "pim", b"c", b"s", &[7; 32]).unwrap();
        assert!(a.header_dirty().unwrap());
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
        v.set_shopping_list("Bills", true).unwrap();
        v.rename_task_list("Bills", "Money").unwrap();
        assert_eq!(v.shopping_lists().unwrap().into_iter().collect::<Vec<_>>(), ["Money"], "renamed along");
        assert!(matches!(&v.get(t.id).unwrap().fields, Fields::Task(f) if f.list == "Money"));
        v.delete_task_list("Money").unwrap();
        assert!(v.shopping_lists().unwrap().is_empty());
        let back = v.get(t.id).unwrap();
        assert!(!back.deleted && matches!(&back.fields, Fields::Task(f) if f.list.is_empty()));
        assert_eq!(v.task_lists().unwrap(), [("Errands".into(), 0)]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn folder_colors_stay_put() {
        let dir = tmpdir("foldercolors");
        let mut v = new_vault(&dir);
        v.add_folder("Linux/NixOS").unwrap();
        v.add_folder("Recipes").unwrap();
        let first = v.folder_colors(3).unwrap();
        assert_eq!(first.len(), 2, "main folders only: {first:?}");
        assert_ne!(first["Linux"], first["Recipes"]);
        // one that sorts first doesn't shift the others
        v.add_folder("Aquarium").unwrap();
        let then = v.folder_colors(3).unwrap();
        assert_eq!((then["Linux"], then["Recipes"]), (first["Linux"], first["Recipes"]));
        assert!(!first.values().any(|c| *c == then["Aquarium"]));
        v.set_folder_color("Linux", 2).unwrap();
        v.rename_folder("Linux", "Computers").unwrap();
        let after = v.folder_colors(3).unwrap();
        assert_eq!(after["Computers"], 2, "renamed along");
        assert!(!after.contains_key("Linux"));
        // looking at them again writes nothing (it would sync for ever)
        let version = v.meta_get("sync/meta-version/note-folder-colors").unwrap();
        v.folder_colors(3).unwrap();
        assert_eq!(v.meta_get("sync/meta-version/note-folder-colors").unwrap(), version);
        // a folder that's gone for a while finds its color still free
        let mut n = Item::new(Section::Note, "clip");
        n.fields = Fields::Note { folder: "Web clips".into(), notebook: None, pinned: false, favorite: false };
        v.put(&mut n).unwrap();
        let clips = v.folder_colors(12).unwrap()["Web clips"];
        n.deleted = true;
        v.put(&mut n).unwrap();
        assert!(!v.folder_colors(12).unwrap().contains_key("Web clips"));
        v.add_folder("Garage").unwrap();
        assert_ne!(v.folder_colors(12).unwrap()["Garage"], clips);
        n.deleted = false;
        v.put(&mut n).unwrap();
        assert_eq!(v.folder_colors(12).unwrap()["Web clips"], clips);
        // what 0.2.22 kept on this device wins from an automatic one
        v.meta_set(OLD_FOLDER_COLORS, r#"{"Aquarium":2,"Computers":0}"#).unwrap();
        let kept = v.folder_colors(3).unwrap();
        assert_eq!((kept["Aquarium"], kept["Computers"]), (2, 2), "but not from a pick");
        assert!(v.meta_get(OLD_FOLDER_COLORS).unwrap().is_none());
        v.set_list_folded("Computer", true).unwrap();
        assert!(v.folded_lists().unwrap().contains("Computer"));
        v.set_list_folded("Computer", false).unwrap();
        assert!(v.folded_lists().unwrap().is_empty());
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
        // Removing a slot stops it from working; the password still does.
        let mut v = Vault::open(&dir, "test-password").unwrap();
        v.remove_key_slot(id).unwrap();
        drop(v);
        assert!(matches!(Vault::open_with_key_slot(&dir, id, &secret), Err(Error::NotFound)));
        assert_eq!(Vault::key_slots_at(&dir).unwrap().len(), 1);
        // A new password means a new master key, which the keys can't open.
        Vault::open(&dir, "test-password").unwrap().change_password("another-password").unwrap();
        assert!(Vault::key_slots_at(&dir).unwrap().is_empty());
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
    fn joining_refuses_an_altered_or_unsigned_header() {
        let mut a = new_vault(&tmpdir("join-mac"));
        let slot = a.add_key_slot("key", "pim", b"cred", &[1; 32], &[2; 32]).unwrap();
        let good: serde_json::Value = serde_json::from_slice(&a.header_bytes().unwrap()).unwrap();
        let join = |name: &str, h: &serde_json::Value, key: bool| {
            let d = tmpdir(name);
            Vault::adopt_header(&d, &serde_json::to_vec(h).unwrap()).unwrap();
            let r = if key { Vault::open_with_key_slot(&d, slot.id, &[2; 32]) } else { Vault::open(&d, "test-password") };
            assert!(r.is_ok() || !d.join(DB_FILE).exists(), "nothing made from a bad header");
            r.map(drop)
        };
        for key in [false, true] {
            join("join-good", &good, key).unwrap();
            for change in ["rev", "label", "bad-mac", "no-mac"] {
                let mut h = good.clone();
                match change {
                    "rev" => h["rev"] = serde_json::json!(u64::MAX),
                    "label" => h["slots"][0]["label"] = "other".into(),
                    "bad-mac" => h["mac"] = "zz".into(),
                    _ => drop(h.as_object_mut().unwrap().remove("mac")),
                }
                assert!(matches!(join("join-bad", &h, key), Err(Error::BadFile(_))), "{change}, key: {key}");
            }
        }
        let mut h = good.clone();
        h["slots"] = serde_json::json!([]);
        assert!(join("join-bad", &h, false).is_err(), "security keys taken out");
        h["master"]["kdf"]["m_kib"] = serde_json::json!(1 << 20);
        assert!(Vault::adopt_header(tmpdir("join-kdf"), &serde_json::to_vec(&h).unwrap()).is_err());
    }

    #[test]
    fn private_files_never_go_through_an_existing_one() {
        let d = tmpdir("private");
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("x.json");
        std::fs::write(d.join("x.tmp"), "someone else's").unwrap();
        std::thread::scope(|s| {
            for i in 0..8u8 {
                let f = &f;
                s.spawn(move || (0..20).for_each(|_| write_private(f, &[i; 5000]).unwrap()));
            }
        });
        let got = std::fs::read(&f).unwrap();
        assert!(got.len() == 5000 && got.iter().all(|b| *b == got[0]));
        assert_eq!(std::fs::read(d.join("x.tmp")).unwrap(), b"someone else's");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2, "no temporary files left");
        std::fs::remove_dir_all(&d).unwrap();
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
                rev: 0,
                epoch: 0,
                previous: Vec::new(),
                mac: None,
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
    fn recovery_key() {
        let dir = tmpdir("recovery");
        let (first, words) = (crate::recovery::new_words(), crate::recovery::new_words());
        {
            let mut v = new_vault(&dir);
            v.put(&mut Item::new(Section::Note, "still here")).unwrap();
            assert!(matches!(Vault::open_with_recovery_key(&dir, &words), Err(Error::NotFound)));
            assert!(matches!(v.remove_recovery_key(), Err(Error::NotFound)));
            v.add_key_slot("YubiKey", "pim", b"cred", &[1; 32], &[7; 32]).unwrap();
            assert!(v.add_key_slot("no", RECOVERY, b"", &[], &[7; 32]).is_err());
            v.set_recovery_key(&first).unwrap();
            v.set_recovery_key(&words).unwrap();
            assert!(v.header_dirty().unwrap(), "goes to the other devices");
        }
        assert!(Vault::recovery_key_at(&dir).unwrap().is_some());
        assert_eq!(Vault::key_slots_at(&dir).unwrap().len(), 2, "one recovery key, and the security key stays");
        // Neither the words nor what they stand for is in the header.
        let header = std::fs::read_to_string(dir.join(VAULT_FILE)).unwrap();
        let hex: String = crate::recovery::from_words(&words).unwrap().iter().map(|b| format!("{b:02x}")).collect();
        assert!(!header.contains(words.as_str()) && !header.contains(&hex));
        // Only the newest one opens it, and only as a recovery key.
        assert!(matches!(Vault::open_with_recovery_key(&dir, &first), Err(Error::Decrypt)));
        assert!(matches!(Vault::open_with_recovery_key(&dir, "abandon"), Err(Error::RecoveryWords(_))));
        let secret = crate::recovery::from_words(&words).unwrap();
        for s in Vault::key_slots_at(&dir).unwrap() {
            assert!(Vault::open_with_key_slot(&dir, s.id, &secret[..]).is_err());
        }
        let mut v = Vault::open_with_recovery_key(&dir, &words).unwrap();
        assert_eq!(v.list(Section::Note, false).unwrap()[0].title, "still here");
        // A new password: the old one and the words are both done.
        v.change_password("a new password").unwrap();
        drop(v);
        assert!(Vault::open(&dir, "test-password").is_err());
        assert!(matches!(Vault::open_with_recovery_key(&dir, &words), Err(Error::NotFound)));
        let mut v = Vault::open(&dir, "a new password").unwrap();
        v.set_recovery_key(&words).unwrap();
        v.remove_recovery_key().unwrap();
        drop(v);
        assert!(Vault::recovery_key_at(&dir).unwrap().is_none());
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
