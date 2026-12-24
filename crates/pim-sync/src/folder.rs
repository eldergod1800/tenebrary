//! A plain folder as sync target (a mounted share, a USB stick, or tests).

use std::path::{Path, PathBuf};

use uuid::Uuid;

use crate::{Error, Result, Target};

pub struct FolderTarget {
    root: PathBuf,
}

impl FolderTarget {
    pub fn new(root: impl Into<PathBuf>) -> Result<FolderTarget> {
        let root = root.into();
        std::fs::create_dir_all(root.join("log"))?;
        std::fs::create_dir_all(root.join("blobs"))?;
        Ok(FolderTarget { root })
    }

    fn blob_path(&self, name: &str) -> Result<PathBuf> {
        if name.len() < 3 || !name.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(Error::Target(format!("bad blob name {name:?}")));
        }
        Ok(self.root.join("blobs").join(&name[..2]).join(name))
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
        for e in std::fs::read_dir(self.root.join("log"))? {
            if let Some(id) = e?.file_name().to_str().and_then(|n| Uuid::parse_str(n).ok()) {
                out.push(id);
            }
        }
        out.sort();
        Ok(out)
    }

    fn read_log(&self, device: Uuid, after: u64, limit: usize) -> Result<Vec<(u64, Vec<u8>)>> {
        let dir = self.root.join("log").join(device.to_string());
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
        let path = self.root.join("log").join(device.to_string()).join(format!("{seq:020}"));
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

    fn put_plan(&self, bytes: &[u8]) -> Result<bool> {
        write_atomic(&self.root.join("reminders"), bytes, false).map(|()| true)
    }
}
