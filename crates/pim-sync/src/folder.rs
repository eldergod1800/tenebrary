//! A plain folder as sync target (a mounted share, a USB stick, or tests).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use uuid::Uuid;

use crate::{Error, Result, Target};

/// After the vault's key was replaced, records and attachments live in
/// `key-<n>/`; before that, right in the folder.
pub struct FolderTarget {
    root: PathBuf,
    epoch: AtomicU32,
}

impl FolderTarget {
    pub fn new(root: impl Into<PathBuf>) -> Result<FolderTarget> {
        let root = root.into();
        std::fs::create_dir_all(&root)?;
        Ok(FolderTarget { root, epoch: AtomicU32::new(0) })
    }

    fn dir_of(&self, epoch: u32) -> PathBuf {
        if epoch == 0 { self.root.clone() } else { self.root.join(format!("key-{epoch}")) }
    }

    fn epoch(&self) -> u32 {
        self.epoch.load(Ordering::Relaxed)
    }

    fn logs(&self) -> PathBuf {
        self.dir_of(self.epoch()).join("log")
    }

    fn blob_path_in(&self, epoch: u32, name: &str) -> Result<PathBuf> {
        if name.len() < 3 || !name.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(Error::Target(format!("bad blob name {name:?}")));
        }
        Ok(self.dir_of(epoch).join("blobs").join(&name[..2]).join(name))
    }

    fn blob_path(&self, name: &str) -> Result<PathBuf> {
        self.blob_path_in(self.epoch(), name)
    }

    fn remove(&self, path: PathBuf) -> Result<()> {
        match std::fs::remove_dir_all(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    /// The highest record number of every device.
    fn heads(&self) -> Result<crate::Seen> {
        let mut out = crate::Seen::new();
        for d in self.devices()? {
            let last = std::fs::read_dir(self.logs().join(d.to_string()))?.filter_map(|e| e.ok()?.file_name().to_str()?.parse::<u64>().ok()).max();
            out.insert(d, last.unwrap_or(0));
        }
        Ok(out)
    }
}

/// Writes via a temporary file so a reader never sees half a file.
/// `exclusive`: fail with [`Error::Exists`] instead of replacing.
fn write_atomic(path: &Path, bytes: &[u8], exclusive: bool) -> Result<()> {
    let dir = path.parent().expect("path has a parent");
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".tmp-{}", Uuid::now_v7()));
    std::fs::write(&tmp, bytes)?;
    let r = if exclusive {
        // A hard link fails if the name exists: no overwrite race.
        std::fs::hard_link(&tmp, path).map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => Error::Exists,
            _ => Error::Io(e),
        })
    } else {
        std::fs::rename(&tmp, path).map_err(Error::Io)
    };
    let _ = std::fs::remove_file(&tmp);
    r
}

fn read_opt(path: &Path) -> Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

impl Target for FolderTarget {
    fn id(&self) -> String {
        format!("folder:{}", self.root.display())
    }

    fn get_header(&self) -> Result<Option<Vec<u8>>> {
        read_opt(&self.root.join("header"))
    }

    fn put_header(&self, bytes: &[u8]) -> Result<()> {
        write_atomic(&self.root.join("header"), bytes, false)
    }

    fn devices(&self) -> Result<Vec<Uuid>> {
        let mut out = Vec::new();
        let logs = match std::fs::read_dir(self.logs()) {
            Ok(l) => l,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
            Err(e) => return Err(e.into()),
        };
        for e in logs {
            if let Some(id) = e?.file_name().to_str().and_then(|n| Uuid::parse_str(n).ok()) {
                out.push(id);
            }
        }
        out.sort();
        Ok(out)
    }

    fn read_log(&self, device: Uuid, after: u64, limit: usize) -> Result<Vec<(u64, Vec<u8>)>> {
        let dir = self.logs().join(device.to_string());
        let mut seqs: Vec<u64> = match std::fs::read_dir(&dir) {
            Ok(rd) => rd
                .filter_map(|e| e.ok()?.file_name().to_str()?.parse::<u64>().ok())
                .filter(|s| *s > after)
                .collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };
        seqs.sort_unstable();
        let mut out = Vec::new();
        // Stop at a gap: a record still being written shows up next round.
        for (expect, s) in (after + 1..).zip(seqs.into_iter().take(limit)) {
            if s != expect {
                break;
            }
            out.push((s, std::fs::read(dir.join(format!("{s:020}")))?));
        }
        Ok(out)
    }

    fn append(&self, device: Uuid, seq: u64, bytes: &[u8]) -> Result<()> {
        let path = self.logs().join(device.to_string()).join(format!("{seq:020}"));
        write_atomic(&path, bytes, true)
    }

    fn has_blob(&self, name: &str) -> Result<bool> {
        Ok(self.blob_path(name)?.exists())
    }

    fn put_blob(&self, name: &str, bytes: &[u8]) -> Result<()> {
        match write_atomic(&self.blob_path(name)?, bytes, true) {
            Err(Error::Exists) => Ok(()),
            r => r,
        }
    }

    fn get_blob(&self, name: &str) -> Result<Option<Vec<u8>>> {
        read_opt(&self.blob_path(name)?)
    }

    fn set_epoch(&self, epoch: u32) {
        self.epoch.store(epoch, Ordering::Relaxed);
    }

    fn start_rekey(&self) -> Result<()> {
        self.remove(self.root.join("next"))
    }

    fn stage(&self, device: Uuid, seq: u64, bytes: &[u8]) -> Result<()> {
        write_atomic(&self.root.join("next/log").join(device.to_string()).join(format!("{seq:020}")), bytes, true)
    }

    fn commit_rekey(&self, r: &crate::Rekey) -> Result<bool> {
        let mut seen = r.seen.clone();
        seen.retain(|_, n| *n > 0);
        if self.heads()? != seen {
            return Ok(false);
        }
        // Everything under the new key first; the header makes it count.
        let next = self.dir_of(self.epoch() + 1);
        self.remove(next.clone())?;
        std::fs::create_dir_all(&next)?;
        for b in &r.blobs {
            let (from, to) = (self.blob_path(b)?, self.blob_path_in(self.epoch() + 1, b)?);
            std::fs::create_dir_all(to.parent().expect("blob path has a parent"))?;
            std::fs::rename(from, to)?;
        }
        std::fs::create_dir_all(self.root.join("next/log"))?;
        std::fs::rename(self.root.join("next/log"), next.join("log"))?;
        self.put_header(r.header)?;
        // The old ones. A leftover does no harm: nobody reads it any more.
        let old = self.dir_of(self.epoch());
        for d in ["log", "blobs"] {
            let _ = std::fs::remove_dir_all(old.join(d));
        }
        let _ = std::fs::remove_file(self.root.join("reminders"));
        Ok(true)
    }

    fn put_plan(&self, bytes: &[u8]) -> Result<bool> {
        write_atomic(&self.root.join("reminders"), bytes, false).map(|()| true)
    }
}
