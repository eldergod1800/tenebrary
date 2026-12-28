//! The few file operations a vault needs. Everywhere but in a browser they
//! are `std::fs`. A browser tab has no files: there everything stays in the
//! tab's memory and is gone when it closes.

#[cfg(not(target_family = "wasm"))]
mod imp {
    use std::io::Result;
    use std::path::{Path, PathBuf};

    pub use std::fs::{create_dir_all, read, remove_dir_all, remove_file, rename};

    pub fn exists(p: &Path) -> bool {
        p.exists()
    }

    pub fn len(p: &Path) -> Result<u64> {
        std::fs::metadata(p).map(|m| m.len())
    }

    /// What is directly inside a folder.
    pub fn list(p: &Path) -> Result<Vec<PathBuf>> {
        std::fs::read_dir(p)?.map(|e| e.map(|e| e.path())).collect()
    }
}

#[cfg(target_family = "wasm")]
mod imp {
    use std::cell::RefCell;
    use std::collections::{BTreeMap, BTreeSet};
    use std::io::{Error, ErrorKind, Result};
    use std::path::{Path, PathBuf};

    thread_local! {
        static FILES: RefCell<BTreeMap<PathBuf, Vec<u8>>> = const { RefCell::new(BTreeMap::new()) };
    }

    fn missing() -> Error {
        ErrorKind::NotFound.into()
    }

    /// Folders exist only as part of a file's path.
    pub fn create_dir_all(_: impl AsRef<Path>) -> Result<()> {
        Ok(())
    }

    pub fn read(p: impl AsRef<Path>) -> Result<Vec<u8>> {
        FILES.with_borrow(|f| f.get(p.as_ref()).cloned()).ok_or_else(missing)
    }

    pub fn write(p: &Path, data: &[u8]) -> Result<()> {
        FILES.with_borrow_mut(|f| f.insert(p.into(), data.into()));
        Ok(())
    }

    pub fn remove_file(p: impl AsRef<Path>) -> Result<()> {
        FILES.with_borrow_mut(|f| f.remove(p.as_ref())).map(|_| ()).ok_or_else(missing)
    }

    pub fn remove_dir_all(p: impl AsRef<Path>) -> Result<()> {
        FILES.with_borrow_mut(|f| f.retain(|k, _| !k.starts_with(p.as_ref())));
        Ok(())
    }

    pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> Result<()> {
        FILES.with_borrow_mut(|f| {
            let data = f.remove(from.as_ref()).ok_or_else(missing)?;
            f.insert(to.as_ref().into(), data);
            Ok(())
        })
    }

    pub fn exists(p: &Path) -> bool {
        FILES.with_borrow(|f| f.keys().any(|k| k.starts_with(p)))
    }

    pub fn len(p: &Path) -> Result<u64> {
        FILES.with_borrow(|f| f.get(p).map(|d| d.len() as u64)).ok_or_else(missing)
    }

    pub fn list(p: &Path) -> Result<Vec<PathBuf>> {
        let inside: BTreeSet<PathBuf> = FILES.with_borrow(|f| {
            f.keys().filter_map(|k| k.strip_prefix(p).ok()?.components().next().map(|c| p.join(c))).collect()
        });
        if inside.is_empty() { Err(missing()) } else { Ok(inside.into_iter().collect()) }
    }
}

pub use imp::*;
