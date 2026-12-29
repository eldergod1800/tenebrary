//! Server storage: SQLite for accounts, sessions, headers and record logs;
//! attachments as files under `blobs/<account>/<aa>/<name>`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rand_core::{OsRng, RngCore};
use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

#[derive(Debug)]
pub enum DbError {
    Sql(rusqlite::Error),
    Io(std::io::Error),
    Msg(String),
}

impl std::fmt::Display for DbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DbError::Sql(e) => write!(f, "database: {e}"),
            DbError::Io(e) => write!(f, "{e}"),
            DbError::Msg(m) => f.write_str(m),
        }
    }
}

impl From<rusqlite::Error> for DbError {
    fn from(e: rusqlite::Error) -> Self {
        DbError::Sql(e)
    }
}
impl From<std::io::Error> for DbError {
    fn from(e: std::io::Error) -> Self {
        DbError::Io(e)
    }
}

pub type DbResult<T> = Result<T, DbError>;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS accounts (
    id         INTEGER PRIMARY KEY,
    name       TEXT NOT NULL UNIQUE,
    kdf        TEXT NOT NULL,      -- client's Argon2id settings (JSON), returned before sign-in
    verifier   BLOB NOT NULL,      -- BLAKE3 of the client's auth key
    created_ms INTEGER NOT NULL,
    last_seen_ms INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS invites (
    code_hash  BLOB PRIMARY KEY,
    name       TEXT NOT NULL,
    expires_ms INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS sessions (
    token_hash BLOB PRIMARY KEY,
    account    INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    expires_ms INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS headers (
    account INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
    data    BLOB NOT NULL
);
CREATE TABLE IF NOT EXISTS records (
    account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    device  TEXT NOT NULL,
    seq     INTEGER NOT NULL,
    data    BLOB NOT NULL,
    PRIMARY KEY (account, device, seq)
);
-- Records put aside while a device replaces the vault's key.
CREATE TABLE IF NOT EXISTS staged (
    account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    device  TEXT NOT NULL,
    seq     INTEGER NOT NULL,
    data    BLOB NOT NULL,
    PRIMARY KEY (account, device, seq)
);
CREATE TABLE IF NOT EXISTS blobs (
    account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    name    TEXT NOT NULL,
    size    INTEGER NOT NULL,
    used_ms INTEGER NOT NULL DEFAULT 0, -- last put there or asked for
    PRIMARY KEY (account, name)
);
-- The sealed reminder plan (replaced, not logged), and the tokens a locked
-- phone uses: they can fetch that plan and nothing else.
CREATE TABLE IF NOT EXISTS plans (
    account INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
    data    BLOB NOT NULL
);
CREATE TABLE IF NOT EXISTS plan_tokens (
    token_hash BLOB PRIMARY KEY,
    account    INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    expires_ms INTEGER NOT NULL
);
";

pub const SESSION_DAYS: u64 = 90;
const DAY_MS: u64 = 86_400_000;

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    OsRng.fill_bytes(&mut b);
    b
}

fn hash(bytes: &[u8]) -> Vec<u8> {
    blake3::hash(bytes).as_bytes().to_vec()
}

/// Compares without an early exit, so timing doesn't reveal how much matched.
fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub fn valid_name(name: &str) -> bool {
    (1..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.@".contains(&b))
}

pub fn valid_blob_name(name: &str) -> bool {
    (16..=128).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// A vault's new key: see [`Store::commit_rekey`].
pub struct Rekey {
    pub header: Vec<u8>,
    pub device: Uuid,
    pub records: u64,
    pub blobs: Vec<String>,
    pub seen: std::collections::BTreeMap<Uuid, u64>,
    pub kdf: String,
    pub auth_key: Vec<u8>,
}

/// 0 for a header from before keys could be replaced.
pub fn epoch_of(header: &[u8]) -> u32 {
    serde_json::from_slice::<serde_json::Value>(header).ok().and_then(|h| h.get("epoch")?.as_u64()).and_then(|e| e.try_into().ok()).unwrap_or(0)
}

pub struct AccountInfo {
    pub name: String,
    pub records: u64,
    pub blobs: u64,
    pub bytes: u64,
    pub last_seen: String,
}

/// Wrong passwords in a row an account name may have before it has to wait …
const TRIES: f64 = 20.0;
/// … and how long until the next one is allowed again.
const TRY_EVERY: std::time::Duration = std::time::Duration::from_secs(30);
/// So many that using them all up takes millions of requests (6 MB).
const COUNTERS: usize = 1 << 18;

/// Limits password guessing. Only for signing in: devices that are signed in
/// go on. By account name and not by address, because behind a proxy every
/// request comes from the proxy. A name that doesn't exist is counted the
/// same way, so this doesn't tell which ones do. The number of counters is
/// fixed; names share them, in an order nobody outside knows.
struct Guesses(Mutex<Vec<(f64, std::time::Instant)>>);

impl Guesses {
    fn new() -> Guesses {
        Guesses(Mutex::new(vec![(TRIES, std::time::Instant::now()); COUNTERS]))
    }

    /// Takes one try, before the password is looked at: many requests at the
    /// same time can't get more. `false`: none left.
    fn take(&self, slot: usize, now: std::time::Instant) -> bool {
        let mut all = self.0.lock().unwrap_or_else(|p| p.into_inner());
        let (left, since) = &mut all[slot];
        *left = (*left + now.saturating_duration_since(*since).as_secs_f64() / TRY_EVERY.as_secs_f64()).min(TRIES);
        *since = now;
        let ok = *left >= 1.0;
        if ok {
            *left -= 1.0;
        }
        ok
    }

    /// It was the right password.
    fn give_back(&self, slot: usize) {
        let mut all = self.0.lock().unwrap_or_else(|p| p.into_inner());
        all[slot].0 = (all[slot].0 + 1.0).min(TRIES);
    }
}

pub enum Login {
    Token(String),
    Wrong,
    TooMany,
}

#[derive(Clone)]
pub struct Store {
    guesses: Arc<Guesses>,
    db: Arc<Mutex<Connection>>,
    dir: PathBuf,
    secret: Arc<[u8; 32]>,
}

/// Records with their numbers.
pub type Records = Vec<(u64, Vec<u8>)>;

impl Store {
    pub fn open(dir: &Path) -> DbResult<Store> {
        std::fs::create_dir_all(dir.join("blobs"))?;
        let db = Connection::open(dir.join("pim-server.db"))?;
        db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")?;
        db.execute_batch(SCHEMA)?;
        // A database from before 0.2.25. When its attachments were last asked
        // for isn't known: now, to be safe.
        if db.query_row("SELECT 1 FROM pragma_table_info('blobs') WHERE name = 'used_ms'", [], |_| Ok(())).optional()?.is_none() {
            db.execute_batch(&format!("BEGIN; ALTER TABLE blobs ADD COLUMN used_ms INTEGER NOT NULL DEFAULT 0; UPDATE blobs SET used_ms = {}; COMMIT;", now_ms()))?;
        }
        let secret: Option<Vec<u8>> = db.query_row("SELECT value FROM meta WHERE key = 'secret'", [], |r| r.get(0)).optional()?;
        let secret: [u8; 32] = match secret.and_then(|s| s.try_into().ok()) {
            Some(s) => s,
            None => {
                let s = random_bytes::<32>();
                db.execute("INSERT OR REPLACE INTO meta (key, value) VALUES ('secret', ?1)", [s.to_vec()])?;
                s
            }
        };
        Ok(Store { guesses: Arc::new(Guesses::new()), db: Arc::new(Mutex::new(db)), dir: dir.to_path_buf(), secret: Arc::new(secret) })
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// A consistent copy of the database while the server runs, for
    /// backups (attachments are plain files next to it and copy as they are).
    pub fn snapshot(&self) -> DbResult<PathBuf> {
        let tmp = self.dir.join("snapshot.db.tmp");
        let out = self.dir.join("snapshot.db");
        let _ = std::fs::remove_file(&tmp);
        self.conn().execute("VACUUM INTO ?1", [tmp.to_string_lossy().as_ref()])?;
        std::fs::rename(&tmp, &out)?;
        Ok(out)
    }

    // ── accounts ──

    /// A one-time code that lets someone create account `name`.
    pub fn invite(&self, name: &str) -> DbResult<String> {
        if !valid_name(name) {
            return Err(DbError::Msg("account names: 1–64 of a-z A-Z 0-9 - _ . @".into()));
        }
        let c = self.conn();
        if c.query_row("SELECT 1 FROM accounts WHERE name = ?1", [name], |_| Ok(())).optional()?.is_some() {
            return Err(DbError::Msg(format!("account \"{name}\" already exists")));
        }
        // 20 characters from an unambiguous alphabet, in groups of 5.
        const ALPHA: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
        let raw: String = random_bytes::<20>().iter().map(|b| ALPHA[(*b as usize) % ALPHA.len()] as char).collect();
        let code = raw.as_bytes().chunks(5).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("-");
        c.execute(
            "INSERT INTO invites (code_hash, name, expires_ms) VALUES (?1, ?2, ?3)",
            params![hash(raw.as_bytes()), name, (now_ms() + 7 * DAY_MS) as i64],
        )?;
        Ok(code)
    }

    /// Uses an invite: creates the account and returns a session token.
    pub fn register(&self, name: &str, code: &str, kdf: &str, auth_key: &[u8]) -> DbResult<Option<String>> {
        let raw: String = code.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_uppercase();
        let mut c = self.conn();
        let tx = c.transaction()?;
        tx.execute("DELETE FROM invites WHERE expires_ms < ?1", [now_ms() as i64])?;
        let ok = tx
            .query_row("SELECT 1 FROM invites WHERE code_hash = ?1 AND name = ?2", params![hash(raw.as_bytes()), name], |_| Ok(()))
            .optional()?
            .is_some();
        if !ok {
            return Ok(None);
        }
        tx.execute("DELETE FROM invites WHERE code_hash = ?1", [hash(raw.as_bytes())])?;
        tx.execute(
            "INSERT INTO accounts (name, kdf, verifier, created_ms, last_seen_ms) VALUES (?1, ?2, ?3, ?4, ?4)",
            params![name, kdf, hash(auth_key), now_ms() as i64],
        )?;
        let id = tx.last_insert_rowid();
        let token = new_session(&tx, id)?;
        tx.commit()?;
        Ok(Some(token))
    }

    /// The account's Argon2id settings, needed before signing in. Unknown
    /// names get made-up settings that stay the same, so this doesn't tell
    /// who has an account.
    pub fn kdf_for(&self, name: &str) -> DbResult<String> {
        let kdf: Option<String> = self.conn().query_row("SELECT kdf FROM accounts WHERE name = ?1", [name], |r| r.get(0)).optional()?;
        Ok(kdf.unwrap_or_else(|| {
            let mut h = blake3::Hasher::new_keyed(&self.secret);
            h.update(b"fake-kdf/");
            h.update(name.as_bytes());
            let salt: String = h.finalize().as_bytes()[..16].iter().map(|b| format!("{b:02x}")).collect();
            // Written the same way as the real ones, down to the order.
            serde_json::json!({ "m_kib": 65536, "t": 3, "p": 1, "salt": salt }).to_string()
        }))
    }

    pub fn login(&self, name: &str, auth_key: &[u8]) -> DbResult<Login> {
        let slot = blake3::keyed_hash(&self.secret, format!("guesses/{name}").as_bytes());
        let slot = u32::from_le_bytes(slot.as_bytes()[..4].try_into().unwrap()) as usize % COUNTERS;
        if !self.guesses.take(slot, std::time::Instant::now()) {
            return Ok(Login::TooMany);
        }
        let c = self.conn();
        let row: Option<(i64, Vec<u8>)> =
            c.query_row("SELECT id, verifier FROM accounts WHERE name = ?1", [name], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        let given = hash(auth_key);
        match row {
            Some((id, verifier)) if ct_eq(&verifier, &given) => {
                self.guesses.give_back(slot);
                Ok(Login::Token(new_session(&c, id)?))
            }
            _ => Ok(Login::Wrong),
        }
    }

    /// The account a session token belongs to (and keeps it alive).
    pub fn session(&self, token: &str) -> DbResult<Option<i64>> {
        let c = self.conn();
        let now = now_ms();
        let row: Option<(i64, i64)> = c
            .query_row(
                "SELECT account, expires_ms FROM sessions WHERE token_hash = ?1",
                [hash(token.as_bytes())],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((account, expires)) = row else { return Ok(None) };
        if (expires as u64) < now {
            c.execute("DELETE FROM sessions WHERE token_hash = ?1", [hash(token.as_bytes())])?;
            return Ok(None);
        }
        // Slide the expiry at most once a day.
        let fresh = now + SESSION_DAYS * DAY_MS;
        if fresh.saturating_sub(expires as u64) > DAY_MS {
            c.execute("UPDATE sessions SET expires_ms = ?2 WHERE token_hash = ?1", params![hash(token.as_bytes()), fresh as i64])?;
            c.execute("UPDATE accounts SET last_seen_ms = ?2 WHERE id = ?1", params![account, now as i64])?;
        }
        Ok(Some(account))
    }

    pub fn logout(&self, token: &str) -> DbResult<()> {
        self.conn().execute("DELETE FROM sessions WHERE token_hash = ?1", [hash(token.as_bytes())])?;
        Ok(())
    }

    /// New password: new settings and auth key. Sessions stay signed in.
    pub fn set_auth(&self, account: i64, kdf: &str, auth_key: &[u8]) -> DbResult<()> {
        self.conn().execute("UPDATE accounts SET kdf = ?2, verifier = ?3 WHERE id = ?1", params![account, kdf, hash(auth_key)])?;
        Ok(())
    }

    pub fn revoke_sessions(&self, name: &str) -> DbResult<usize> {
        let c = self.conn();
        let id: i64 = c
            .query_row("SELECT id FROM accounts WHERE name = ?1", [name], |r| r.get(0))
            .optional()?
            .ok_or_else(|| DbError::Msg(format!("no account \"{name}\"")))?;
        c.execute("DELETE FROM plan_tokens WHERE account = ?1", [id])?;
        Ok(c.execute("DELETE FROM sessions WHERE account = ?1", [id])?)
    }

    pub fn accounts(&self) -> DbResult<Vec<AccountInfo>> {
        let c = self.conn();
        let mut stmt = c.prepare(
            "SELECT a.name, a.last_seen_ms,
                (SELECT count(*) FROM records r WHERE r.account = a.id),
                (SELECT coalesce(sum(length(data)), 0) FROM records r WHERE r.account = a.id),
                (SELECT count(*) FROM blobs b WHERE b.account = a.id),
                (SELECT coalesce(sum(size), 0) FROM blobs b WHERE b.account = a.id)
             FROM accounts a ORDER BY a.name",
        )?;
        let rows = stmt.query_map([], |r| {
            let seen: i64 = r.get(1)?;
            let rec_bytes: i64 = r.get(3)?;
            let blob_bytes: i64 = r.get(5)?;
            Ok(AccountInfo {
                name: r.get(0)?,
                records: r.get::<_, i64>(2)? as u64,
                blobs: r.get::<_, i64>(4)? as u64,
                bytes: (rec_bytes + blob_bytes) as u64,
                last_seen: if seen == 0 { "never".into() } else { format!("{} days ago", (now_ms().saturating_sub(seen as u64)) / DAY_MS) },
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    // ── header ──

    pub fn header(&self, account: i64) -> DbResult<Option<Vec<u8>>> {
        Ok(self.conn().query_row("SELECT data FROM headers WHERE account = ?1", [account], |r| r.get(0)).optional()?)
    }

    /// `false`, and nothing changes, if the stored one is for another master key.
    pub fn set_header(&self, account: i64, data: &[u8]) -> DbResult<bool> {
        let c = self.conn();
        if stored_epoch(&c, account)?.is_some_and(|e| e != epoch_of(data)) {
            return Ok(false);
        }
        c.execute(
            "INSERT INTO headers (account, data) VALUES (?1, ?2) ON CONFLICT(account) DO UPDATE SET data = excluded.data",
            params![account, data],
        )?;
        Ok(true)
    }

    // ── replacing the vault's key ──

    /// Which of the vault's master keys the account's data is under.
    pub fn epoch(&self, account: i64) -> DbResult<u32> {
        Ok(stored_epoch(&self.conn(), account)?.unwrap_or(0))
    }

    pub fn start_rekey(&self, account: i64) -> DbResult<()> {
        self.conn().execute("DELETE FROM staged WHERE account = ?1", [account])?;
        Ok(())
    }

    pub fn stage(&self, account: i64, device: Uuid, seq: u64, data: &[u8]) -> DbResult<bool> {
        let n = self.conn().execute(
            "INSERT OR IGNORE INTO staged (account, device, seq, data) VALUES (?1, ?2, ?3, ?4)",
            params![account, device.to_string(), seq as i64, data],
        )?;
        Ok(n == 1)
    }

    /// The staged records replace all others, with the new header and
    /// sign-in, in one transaction. Every other session and all plan tokens
    /// end. `false`, and nothing changes: another device wrote meanwhile, or
    /// the staged records aren't complete.
    pub fn commit_rekey(&self, account: i64, token: &str, r: &Rekey) -> DbResult<bool> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        if epoch_of(&r.header) != stored_epoch(&tx, account)?.unwrap_or(0) + 1 {
            return Ok(false);
        }
        let heads: std::collections::BTreeMap<String, u64> = {
            let mut stmt = tx.prepare("SELECT device, max(seq) FROM records WHERE account = ?1 GROUP BY device")?;
            let rows = stmt.query_map([account], |x| Ok((x.get(0)?, x.get::<_, i64>(1)? as u64)))?;
            rows.collect::<Result<_, _>>()?
        };
        let seen: std::collections::BTreeMap<String, u64> = r.seen.iter().filter(|(_, n)| **n > 0).map(|(d, n)| (d.to_string(), *n)).collect();
        let (n, last): (i64, i64) = tx.query_row(
            "SELECT count(*), coalesce(max(seq), 0) FROM staged WHERE account = ?1 AND device = ?2",
            params![account, r.device.to_string()],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )?;
        if heads != seen || n as u64 != r.records || last != n {
            return Ok(false);
        }
        tx.execute("DELETE FROM records WHERE account = ?1", [account])?;
        tx.execute(
            "INSERT INTO records (account, device, seq, data) SELECT account, device, seq, data FROM staged WHERE account = ?1 AND device = ?2",
            params![account, r.device.to_string()],
        )?;
        tx.execute("DELETE FROM staged WHERE account = ?1", [account])?;
        tx.execute(
            "INSERT INTO headers (account, data) VALUES (?1, ?2) ON CONFLICT(account) DO UPDATE SET data = excluded.data",
            params![account, r.header],
        )?;
        tx.execute("UPDATE accounts SET kdf = ?2, verifier = ?3 WHERE id = ?1", params![account, r.kdf, hash(&r.auth_key)])?;
        tx.execute("DELETE FROM sessions WHERE account = ?1 AND token_hash != ?2", params![account, hash(token.as_bytes())])?;
        tx.execute("DELETE FROM plan_tokens WHERE account = ?1", [account])?;
        tx.execute("DELETE FROM plans WHERE account = ?1", [account])?;
        let gone: Vec<String> = {
            let keep: std::collections::HashSet<&str> = r.blobs.iter().map(String::as_str).collect();
            let mut stmt = tx.prepare("SELECT name FROM blobs WHERE account = ?1")?;
            let names = stmt.query_map([account], |x| x.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            names.into_iter().filter(|n| !keep.contains(n.as_str())).collect()
        };
        for name in &gone {
            tx.execute("DELETE FROM blobs WHERE account = ?1 AND name = ?2", params![account, name])?;
        }
        tx.commit()?;
        for name in &gone {
            let _ = std::fs::remove_file(self.blob_path(account, name));
        }
        // Overwrites what was deleted, in the log file as well. Best effort.
        // In memory: the container has nowhere to put temporary files.
        if let Err(e) = c.execute_batch("PRAGMA temp_store = MEMORY; VACUUM; PRAGMA wal_checkpoint(TRUNCATE);") {
            eprintln!("couldn't clear the old records' space: {e}");
        }
        Ok(true)
    }

    // ── reminder plan ──

    pub fn plan(&self, account: i64) -> DbResult<Option<Vec<u8>>> {
        Ok(self.conn().query_row("SELECT data FROM plans WHERE account = ?1", [account], |r| r.get(0)).optional()?)
    }

    pub fn set_plan(&self, account: i64, data: &[u8]) -> DbResult<()> {
        self.conn().execute(
            "INSERT INTO plans (account, data) VALUES (?1, ?2) ON CONFLICT(account) DO UPDATE SET data = excluded.data",
            params![account, data],
        )?;
        Ok(())
    }

    pub fn new_plan_token(&self, account: i64) -> DbResult<String> {
        let c = self.conn();
        let now = now_ms();
        c.execute("DELETE FROM plan_tokens WHERE expires_ms < ?1", [now as i64])?;
        let token: String = random_bytes::<32>().iter().map(|b| format!("{b:02x}")).collect();
        c.execute(
            "INSERT INTO plan_tokens (token_hash, account, expires_ms) VALUES (?1, ?2, ?3)",
            params![hash(token.as_bytes()), account, (now + SESSION_DAYS * DAY_MS) as i64],
        )?;
        Ok(token)
    }

    /// The account a plan token may read the reminder plan of. Using it
    /// keeps it alive.
    pub fn plan_token(&self, token: &str) -> DbResult<Option<i64>> {
        let c = self.conn();
        let now = now_ms();
        let h = hash(token.as_bytes());
        let account: Option<i64> = c
            .query_row("SELECT account FROM plan_tokens WHERE token_hash = ?1 AND expires_ms >= ?2", params![h, now as i64], |r| r.get(0))
            .optional()?;
        if account.is_some() {
            // At most once a day.
            let fresh = now + SESSION_DAYS * DAY_MS;
            c.execute(
                "UPDATE plan_tokens SET expires_ms = ?2 WHERE token_hash = ?1 AND expires_ms < ?3",
                params![h, fresh as i64, (fresh - DAY_MS) as i64],
            )?;
        }
        Ok(account)
    }

    pub fn drop_plan_token(&self, token: &str) -> DbResult<()> {
        self.conn().execute("DELETE FROM plan_tokens WHERE token_hash = ?1", [hash(token.as_bytes())])?;
        Ok(())
    }

    // ── records ──

    pub fn devices(&self, account: i64) -> DbResult<Vec<Uuid>> {
        let c = self.conn();
        let mut stmt = c.prepare("SELECT DISTINCT device FROM records WHERE account = ?1 ORDER BY device")?;
        let rows = stmt.query_map([account], |r| r.get::<_, String>(0))?;
        Ok(rows.filter_map(|r| r.ok().and_then(|s| Uuid::parse_str(&s).ok())).collect())
    }

    /// Up to `limit` records and about `max_bytes` (always at least one
    /// record), and whether it stopped early because of the size.
    pub fn read_log(&self, account: i64, device: Uuid, after: u64, limit: usize, max_bytes: usize) -> DbResult<(Records, bool)> {
        let c = self.conn();
        let mut stmt = c.prepare(
            "SELECT seq, data FROM records WHERE account = ?1 AND device = ?2 AND seq > ?3 ORDER BY seq LIMIT ?4",
        )?;
        let rows = stmt.query_map(params![account, device.to_string(), after as i64, limit as i64], |r| {
            Ok((r.get::<_, i64>(0)? as u64, r.get::<_, Vec<u8>>(1)?))
        })?;
        let (mut out, mut size) = (Vec::new(), 0);
        for row in rows {
            let row = row?;
            size += row.1.len();
            if size > max_bytes && !out.is_empty() {
                return Ok((out, true));
            }
            out.push(row);
        }
        Ok((out, false))
    }

    /// `false` if that record number is already taken.
    /// `None`: `epoch` isn't the vault's current master key (any more).
    pub fn append(&self, account: i64, device: Uuid, seq: u64, data: &[u8], epoch: u32) -> DbResult<Option<bool>> {
        let c = self.conn();
        if stored_epoch(&c, account)?.unwrap_or(0) != epoch {
            return Ok(None);
        }
        let n = c.execute(
            "INSERT OR IGNORE INTO records (account, device, seq, data) VALUES (?1, ?2, ?3, ?4)",
            params![account, device.to_string(), seq as i64, data],
        )?;
        Ok(Some(n == 1))
    }

    /// Removes records a device replaced by later ones, all or none. `false`:
    /// the last one was among them; it keeps the numbering, so it has to stay.
    /// `None`: `epoch` isn't the vault's current master key (any more).
    pub fn remove_records(&self, account: i64, device: Uuid, seqs: &[u64], epoch: u32) -> DbResult<Option<bool>> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        if stored_epoch(&tx, account)?.unwrap_or(0) != epoch {
            return Ok(None);
        }
        let Some(top) = seqs.iter().max() else { return Ok(Some(true)) };
        let device = device.to_string();
        let last: i64 = tx.query_row("SELECT coalesce(max(seq), 0) FROM records WHERE account = ?1 AND device = ?2", params![account, device], |r| r.get(0))?;
        if *top >= last as u64 {
            return Ok(Some(false));
        }
        {
            let mut stmt = tx.prepare("DELETE FROM records WHERE account = ?1 AND device = ?2 AND seq = ?3")?;
            for s in seqs {
                stmt.execute(params![account, device, *s as i64])?;
            }
        }
        tx.commit()?;
        // Give the space back once most of the file is empty (over 1 MiB).
        let pages = |what: &str| c.query_row(&format!("PRAGMA {what}"), [], |r| r.get::<_, i64>(0));
        let (free, all) = (pages("freelist_count")?, pages("page_count")?);
        if free > 256 && free * 2 > all {
            if let Err(e) = c.execute_batch("PRAGMA temp_store = MEMORY; VACUUM; PRAGMA wal_checkpoint(TRUNCATE);") {
                eprintln!("couldn't give back the removed records' space: {e}");
            }
        }
        Ok(Some(true))
    }

    // ── attachments ──

    fn blob_path(&self, account: i64, name: &str) -> PathBuf {
        self.dir.join("blobs").join(account.to_string()).join(&name[..2]).join(name)
    }

    /// Also notes that it was asked for: see [`Store::remove_blobs`].
    pub fn has_blob(&self, account: i64, name: &str) -> DbResult<bool> {
        self.touch_blob(&self.conn(), account, name)
    }

    /// `false`: there's no such attachment, or its file is gone.
    fn touch_blob(&self, c: &Connection, account: i64, name: &str) -> DbResult<bool> {
        if !self.blob_path(account, name).exists() {
            return Ok(false);
        }
        Ok(c.execute("UPDATE blobs SET used_ms = ?3 WHERE account = ?1 AND name = ?2", params![account, name, now_ms() as i64])? == 1)
    }

    pub fn put_blob(&self, account: i64, name: &str, data: &[u8]) -> DbResult<()> {
        if self.has_blob(account, name)? {
            return Ok(());
        }
        let path = self.blob_path(account, name);
        let dir = path.parent().expect("blob path has a parent");
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join(format!(".tmp-{}", Uuid::now_v7()));
        std::fs::write(&tmp, data)?;
        // File and entry together, so a removal comes before or after both.
        let c = self.conn();
        std::fs::rename(&tmp, &path)?;
        c.execute(
            "INSERT INTO blobs (account, name, size, used_ms) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(account, name) DO UPDATE SET size = excluded.size, used_ms = excluded.used_ms",
            params![account, name, data.len() as i64, now_ms() as i64],
        )?;
        Ok(())
    }

    pub fn blobs(&self, account: i64) -> DbResult<Vec<String>> {
        let c = self.conn();
        let mut stmt = c.prepare("SELECT name FROM blobs WHERE account = ?1 ORDER BY name")?;
        let names = stmt.query_map([account], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?;
        Ok(names.into_iter().filter(|n| self.blob_path(account, n).exists()).collect())
    }

    /// Removes attachments, except those put there or asked for since
    /// `fresh_ms`: a device may be about to use them again. How many went.
    /// `None`: `epoch` isn't the vault's current master key (any more).
    pub fn remove_blobs(&self, account: i64, names: &[String], epoch: u32, fresh_ms: u64) -> DbResult<Option<usize>> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        if stored_epoch(&tx, account)?.unwrap_or(0) != epoch {
            return Ok(None);
        }
        let mut gone = Vec::new();
        for name in names {
            if tx.execute("DELETE FROM blobs WHERE account = ?1 AND name = ?2 AND used_ms < ?3", params![account, name, fresh_ms as i64])? == 1 {
                gone.push(name);
            }
        }
        tx.commit()?;
        // Still under the lock: nobody puts one there again meanwhile.
        for name in &gone {
            let _ = std::fs::remove_file(self.blob_path(account, name));
        }
        Ok(Some(gone.len()))
    }

    pub fn get_blob(&self, account: i64, name: &str) -> DbResult<Option<Vec<u8>>> {
        if !self.has_blob(account, name)? {
            return Ok(None);
        }
        match std::fs::read(self.blob_path(account, name)) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}

fn stored_epoch(c: &Connection, account: i64) -> DbResult<Option<u32>> {
    let h: Option<Vec<u8>> = c.query_row("SELECT data FROM headers WHERE account = ?1", [account], |r| r.get(0)).optional()?;
    Ok(h.map(|h| epoch_of(&h)))
}

fn new_session(c: &Connection, account: i64) -> DbResult<String> {
    let token: String = random_bytes::<32>().iter().map(|b| format!("{b:02x}")).collect();
    c.execute(
        "INSERT INTO sessions (token_hash, account, expires_ms) VALUES (?1, ?2, ?3)",
        params![hash(token.as_bytes()), account, (now_ms() + SESSION_DAYS * DAY_MS) as i64],
    )?;
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tries_come_back() {
        let g = Guesses::new();
        let start = std::time::Instant::now();
        assert_eq!((0..50).filter(|_| g.take(7, start)).count(), 20);
        assert!(g.take(8, start), "another name");
        let later = start + TRY_EVERY * 3;
        assert_eq!((0..50).filter(|_| g.take(7, later)).count(), 3);
        assert_eq!((0..50).filter(|_| g.take(7, later + TRY_EVERY * 1000)).count(), 20);
    }
}
