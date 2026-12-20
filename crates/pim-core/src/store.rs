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

use crate::crypto::{KdfParams, Key, WrappedKey};
use crate::error::{Error, Result};
use crate::links;
use crate::model::{Hlc, Item, Section};

const VAULT_FILE: &str = "vault.json";
const DB_FILE: &str = "pim.db";
const FORMAT: u32 = 1;

#[derive(Serialize, Deserialize)]
struct VaultHeader {
    format: u32,
    vault_id: Uuid,
    master: WrappedKey,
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
        let master = Key::random();
        let header = VaultHeader {
            format: FORMAT,
            vault_id: Uuid::now_v7(),
            master: WrappedKey::wrap(&master, password.as_bytes(), kdf)?,
        };
        write_private(&header_path, serde_json::to_vec_pretty(&header)?.as_slice())?;
        let db = open_db(&dir.join(DB_FILE), &master)?;
        db.execute_batch(SCHEMA)?;
        Ok(Vault { dir, vault_id: header.vault_id, master, db, clock: Hlc::default() })
    }

    /// Opens an existing vault. A wrong password gives [`Error::Decrypt`].
    pub fn open(dir: impl AsRef<Path>, password: &str) -> Result<Vault> {
        let dir = dir.as_ref().to_path_buf();
        let header_path = dir.join(VAULT_FILE);
        if !header_path.exists() {
            return Err(Error::NoVault(dir.display().to_string()));
        }
        let header: VaultHeader = serde_json::from_slice(&std::fs::read(&header_path)?)?;
        if header.format != FORMAT {
            return Err(Error::UnsupportedVersion(header.format as u8));
        }
        let master = header.master.unwrap(password.as_bytes())?;
        let db = open_db(&dir.join(DB_FILE), &master)?;
        db.execute_batch(SCHEMA)?;
        let clock = db
            .query_row("SELECT updated_ms, updated_c FROM items ORDER BY updated_ms DESC, updated_c DESC LIMIT 1", [], |r| {
                Ok(Hlc { millis: r.get::<_, i64>(0)? as u64, counter: r.get::<_, i64>(1)? as u32 })
            })
            .optional()?
            .unwrap_or_default();
        Ok(Vault { dir, vault_id: header.vault_id, master, db, clock })
    }

    /// Re-wraps the master key under a new password. Data is not re-encrypted
    /// (it is encrypted under the master key, which does not change).
    pub fn change_password(&mut self, new_password: &str) -> Result<()> {
        let header = VaultHeader {
            format: FORMAT,
            vault_id: self.vault_id,
            master: WrappedKey::wrap(&self.master, new_password.as_bytes(), KdfParams::new_random())?,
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
        let json = serde_json::to_string(&*item)?;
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
        Vault::create_with_kdf(dir, "pw", KdfParams::insecure_for_tests()).unwrap()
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
        let v = Vault::open(&dir, "pw").unwrap();
        let n = v.get(id).unwrap();
        assert_eq!(n.title, "Groceries secret-word");
        assert_eq!(v.list(Section::Note, false).unwrap().len(), 1);
        assert!(v.list(Section::Memo, false).unwrap().is_empty());
        assert!(matches!(Vault::open(&dir, "wrong"), Err(Error::Decrypt)));
        assert!(matches!(Vault::create(&dir, "x"), Err(Error::VaultExists(_))));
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
            let mode = std::fs::metadata(dir.join(VAULT_FILE)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn change_password() {
        let dir = tmpdir("pw");
        let mut v = new_vault(&dir);
        let mut n = Item::new(Section::Note, "x");
        v.put(&mut n).unwrap();
        v.change_password("new").unwrap();
        drop(v);
        assert!(Vault::open(&dir, "pw").is_err());
        assert_eq!(Vault::open(&dir, "new").unwrap().get(n.id).unwrap().title, "x");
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
