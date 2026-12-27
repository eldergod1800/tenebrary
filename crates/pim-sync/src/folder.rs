//! A plain folder as sync target (a mounted share, a USB stick, or tests).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::SystemTime;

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

    #[cfg(test)]
    pub(crate) fn blob_file(&self, name: &str) -> PathBuf {
        self.blob_path(name).unwrap()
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

    /// Which records of a log were removed on purpose: `removed`, one range
    /// `first-last` per line.
    fn removed(&self, device: Uuid) -> Result<Vec<(u64, u64)>> {
        let text = read_opt(&self.logs().join(device.to_string()).join("removed"))?.unwrap_or_default();
        Ok(String::from_utf8_lossy(&text).lines().filter_map(|l| l.split_once('-')).filter_map(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).collect())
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

/// The text of a `removed` file: what it held, and `seqs`.
pub(crate) fn ranges(removed: Vec<(u64, u64)>, seqs: &[u64]) -> String {
    let mut all: Vec<(u64, u64)> = removed.into_iter().chain(seqs.iter().map(|s| (*s, *s))).collect();
    all.sort_unstable();
    let mut ranges: Vec<(u64, u64)> = Vec::new();
    for (a, b) in all {
        match ranges.last_mut() {
            Some(r) if a <= r.1 + 1 => r.1 = r.1.max(b),
            _ => ranges.push((a, b)),
        }
    }
    ranges.iter().map(|(a, b)| format!("{a}-{b}\n")).collect()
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
        // Looked up after listing: a removal is noted before it happens.
        let removed = self.removed(device)?;
        let mut expect = after + 1;
        for s in seqs {
            while let Some((_, last)) = removed.iter().find(|(a, b)| expect < s && (*a..=*b).contains(&expect)) {
                expect = last + 1;
            }
            // Stop at any other gap: a record still on its way (a slow
            // share, a synced folder) shows up next round.
            if expect < s || out.len() >= limit {
                break;
            }
            match read_opt(&dir.join(format!("{s:020}")))? {
                Some(bytes) => out.push((s, bytes)),
                None if self.removed(device)?.iter().any(|(a, b)| (*a..=*b).contains(&s)) => {}
                None => break,
            }
            expect = expect.max(s + 1);
        }
        Ok(out)
    }

    fn remove_records(&self, device: Uuid, seqs: &[u64]) -> Result<bool> {
        let dir = self.logs().join(device.to_string());
        let Some(top) = seqs.iter().max() else { return Ok(true) };
        if self.heads()?.get(&device).is_none_or(|last| top >= last) {
            return Err(Error::Target("the last record can't be removed".into()));
        }
        let text = ranges(self.removed(device)?, seqs);
        write_atomic(&dir.join("removed"), text.as_bytes(), false)?;
        for s in seqs {
            match std::fs::remove_file(dir.join(format!("{s:020}"))) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        Ok(true)
    }

    fn append(&self, device: Uuid, seq: u64, bytes: &[u8]) -> Result<()> {
        let path = self.logs().join(device.to_string()).join(format!("{seq:020}"));
        write_atomic(&path, bytes, true)
    }

    fn has_blob(&self, name: &str) -> Result<bool> {
        let path = self.blob_path(name)?;
        // Used just now. Some network folders can't note that.
        if let Ok(f) = std::fs::File::options().append(true).open(&path) {
            let _ = f.set_modified(SystemTime::now());
        }
        Ok(path.exists())
    }

    fn put_blob(&self, name: &str, bytes: &[u8]) -> Result<()> {
        match write_atomic(&self.blob_path(name)?, bytes, true) {
            Err(Error::Exists) => self.has_blob(name).map(|_| ()),
            r => r,
        }
    }

    fn get_blob(&self, name: &str) -> Result<Option<Vec<u8>>> {
        read_opt(&self.blob_path(name)?)
    }

    fn blobs(&self) -> Result<Option<Vec<String>>> {
        let mut out = Vec::new();
        let dirs = match std::fs::read_dir(self.dir_of(self.epoch()).join("blobs")) {
            Ok(d) => d,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Some(out)),
            Err(e) => return Err(e.into()),
        };
        for d in dirs {
            let d = d?;
            if d.file_type()?.is_dir() {
                for f in std::fs::read_dir(d.path())? {
                    // Not the temporary files, or what a sync program adds.
                    out.extend(f?.file_name().to_str().filter(|n| self.blob_path(n).is_ok()).map(str::to_string));
                }
            }
        }
        Ok(Some(out))
    }

    fn remove_blobs(&self, names: &[String]) -> Result<usize> {
        let mut n = 0;
        for name in names {
            let path = self.blob_path(name)?;
            let used = match std::fs::metadata(&path).and_then(|m| m.modified()) {
                Ok(t) => t,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.into()),
            };
            // A device that syncs here over WebDAV notes a use in a file.
            let noted = std::fs::metadata(self.dir_of(self.epoch()).join("used").join(name)).and_then(|m| m.modified()).ok();
            let used = noted.map_or(used, |n| n.max(used));
            // One from the future was used just now by a device whose clock is off.
            if used.elapsed().is_ok_and(|t| t.as_millis() as u64 >= crate::FRESH) {
                std::fs::remove_file(&path)?;
                n += 1;
            }
        }
        Ok(n)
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
        for d in ["log", "blobs", "used"] {
            let _ = std::fs::remove_dir_all(old.join(d));
        }
        let _ = std::fs::remove_file(self.root.join("reminders"));
        Ok(true)
    }

    fn put_plan(&self, bytes: &[u8]) -> Result<bool> {
        write_atomic(&self.root.join("reminders"), bytes, false).map(|()| true)
    }
}
