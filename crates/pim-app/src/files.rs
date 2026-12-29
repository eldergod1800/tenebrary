//! Files attached to notes: adding, opening and saving them.
//!
//! Attachments are stored encrypted. Another program can only open a plain
//! file, so opening one writes a readable copy into the same private folder
//! as the decrypted pictures, which is wiped on lock and exit.

use std::path::{Path, PathBuf};

use pim_core::export::safe_file_name;
use pim_core::model::BlobRef;
use pim_core::store::write_private;
use pim_core::Error;
use serde_json::json;

use crate::{ensure_private_dir, App, Res};

/// Largest file or picture that can be added. The sync server takes up to
/// 64 MiB at once, and one it refuses would hold up everything after it.
pub const MAX_FILE: u64 = 50 << 20;

/// Kinds a double click may run instead of show. They can be saved, but are
/// never handed to the system to open.
const PROGRAMS: &[&str] = &[
    "aab", "apk", "apkm", "apks", "app", "appimage", "bash", "bat", "bin", "cmd", "com", "command", "csh", "deb", "desktop", "dmg", "docm", "dotm", "exe", "fish", "flatpak", "flatpakref", "flatpakrepo",
    "hta", "htm", "html", "jar", "jnlp", "js", "jse", "ksh", "lnk", "mht", "mhtml", "mjs", "msi", "msix", "pif", "pkg", "pl", "potm", "ppam", "ppsm", "pptm", "ps1", "py", "rb", "reg", "rpm", "run", "scr",
    "service", "sh", "shtml", "snap", "url", "vbe", "vbs", "webloc", "wsf", "xapk", "xht", "xhtml", "xlam", "xlsm", "xltm", "zsh",
];

/// Looks at the name as given, and at what it becomes on disk: that drops
/// dots at the end and cuts long names, so another ending can come up.
fn is_program(name: &str) -> bool {
    let listed = |n: &str| n.trim_end_matches(|c: char| c == '.' || c.is_whitespace()).rsplit_once('.').is_some_and(|(_, e)| PROGRAMS.contains(&e.trim().to_lowercase().as_str()));
    listed(name) || listed(&disk_name(name))
}

/// Programs that say so in their first bytes, whatever they are called. Some
/// systems go by those when the ending says nothing.
fn starts_like_a_program(bytes: &[u8]) -> bool {
    [&b"#!"[..], b"\x7fELF", b"MZ", b"[Desktop Entry]"].iter().any(|s| bytes.starts_with(s))
}

/// A name that is safe on disk and keeps its ending, which decides the
/// program that opens it.
fn disk_name(name: &str) -> String {
    match name.trim().rsplit_once('.') {
        Some((stem, ext)) if !stem.trim().is_empty() && (1..=10).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()) => {
            let stem: String = stem.chars().take(80 - 1 - ext.len()).collect();
            format!("{}.{ext}", safe_file_name(&stem))
        }
        _ => safe_file_name(name),
    }
}

/// Reads a file to add, unless it is too big or not a file.
pub(crate) fn read_to_add(path: &Path) -> Res<Vec<u8>> {
    let failed = |e: std::io::Error| format!("Could not read {}: {e}", path.display());
    let meta = std::fs::metadata(path).map_err(failed)?;
    if !meta.is_file() {
        return Err("Only files can be added, not folders.".into());
    }
    if meta.len() > MAX_FILE {
        return Err(format!("That file is too big ({} MB). The limit is {} MB.", meta.len().div_ceil(1 << 20), MAX_FILE >> 20));
    }
    pim_core::disk::read(path).map_err(failed)
}

impl App {
    /// Stores a file encrypted. `name`: what to call it, or "" for the name
    /// it has on disk. Returns JSON {blob, name, size}; the front end puts
    /// it in the item's body.
    pub fn add_file(&mut self, path: &str, name: &str) -> Res<String> {
        let path = PathBuf::from(path.strip_prefix("file://").unwrap_or(path));
        let bytes = read_to_add(&path)?;
        let own = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        self.add_file_bytes(&bytes, if name.trim().is_empty() { &own } else { name })
    }

    /// The same for a file that was read already.
    pub fn add_file_bytes(&mut self, bytes: &[u8], name: &str) -> Res<String> {
        if bytes.len() as u64 > MAX_FILE {
            return Err(format!("That file is too big. The limit is {} MB.", MAX_FILE >> 20));
        }
        // one line: the name is shown as a line of the note
        let name: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        let name = if name.trim().is_empty() { "File" } else { name.trim() };
        let blob = self.change(|v| v.put_blob(bytes))?;
        Ok(json!({ "blob": blob.0, "name": name, "size": bytes.len() }).to_string())
    }

    /// JSON {here, size, program} of an attachment. `here`: on this device.
    pub fn file_info(&self, blob: &str, name: &str) -> String {
        let size = self.vault.as_ref().and_then(|v| v.blob_size(&BlobRef(blob.to_string())));
        json!({ "here": size.is_some(), "size": size, "program": is_program(name) }).to_string()
    }

    pub fn read_file(&self, blob: &str) -> Res<Vec<u8>> {
        self.v()?.get_blob(&BlobRef(blob.to_string())).map_err(|e| match e {
            Error::NotFound => "This file isn't on this device yet. Sync, then try again.".to_string(),
            Error::Decrypt => "This file is damaged and can't be opened.".to_string(),
            e => e.to_string(),
        })
    }

    /// Writes a readable copy for another program to open; returns its path.
    /// Read-only: changes made to it would be lost, so programs say so.
    pub fn open_file(&self, blob: &str, name: &str) -> Res<String> {
        if is_program(name) || starts_like_a_program(&self.read_file(blob)?) {
            return Err("Tenebrary doesn't open programs, scripts or web pages. Save a copy if you trust it.".into());
        }
        self.file_copy(blob, name)
    }

    /// Like [`App::open_file`], for any kind of file.
    pub fn file_copy(&self, blob: &str, name: &str) -> Res<String> {
        let bytes = self.read_file(blob)?;
        let cache = self.image_cache().ok_or("The vault is locked.")?;
        let dir = cache.join("files").join(blob);
        let private = |e: std::io::Error| format!("Could not make a private copy: {e}");
        ensure_private_dir(&cache).map_err(private)?;
        ensure_private_dir(&dir).map_err(private)?;
        let path = dir.join(disk_name(name));
        write_private(&path, &bytes).map_err(crate::err)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o400)).map_err(private)?;
        }
        Ok(path.display().to_string())
    }

    /// Saves a readable copy where the user chose.
    pub fn save_file(&self, blob: &str, dest: &str) -> Res<()> {
        let dest = PathBuf::from(dest.strip_prefix("file://").unwrap_or(dest));
        write_private(&dest, &self.read_file(blob)?).map_err(|e| format!("Could not save {}: {e}", dest.display()))
    }

    /// The name to suggest when saving.
    pub fn file_save_name(&self, name: &str) -> String {
        disk_name(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pim_core::crypto::KdfParams;
    use pim_core::model::Block;
    use pim_core::Vault;
    use serde_json::Value;

    fn app() -> (PathBuf, App) {
        let base = std::env::temp_dir().join(format!("pim-files-{}", uuid::Uuid::now_v7()));
        let mut a = App::new(base.join("vault"), base.join("ram"));
        a.set_vault(Vault::create_with_kdf(base.join("vault"), "test-password", KdfParams::insecure_for_tests()).unwrap());
        (base, a)
    }

    fn json(s: &str) -> Value {
        serde_json::from_str(s).unwrap()
    }

    #[test]
    fn attach_open_save_and_lock() {
        let (base, mut a) = app();
        let src = base.join("R1 manual.pdf");
        std::fs::write(&src, b"%PDF-1.4 text").unwrap();
        let f = json(&a.add_file(&src.display().to_string(), "").unwrap());
        assert_eq!((f["name"].as_str(), f["size"].as_u64()), (Some("R1 manual.pdf"), Some(13)));
        let blob = f["blob"].as_str().unwrap();
        let id = a.create_item("note", "Recorder").unwrap();
        a.save_item(&id, "Recorder", &format!("<p>Before</p><p><a href=\"pim-blob:{blob}\">📎 R1 manual.pdf</a> typed after it</p>"), "").unwrap();

        // a block of its own; the text beside it stays
        let item = a.vault.as_ref().unwrap().get(id.parse().unwrap()).unwrap();
        assert!(matches!(&item.body.blocks[1], Block::File { name, .. } if name == "R1 manual.pdf"), "{:?}", item.body.blocks);
        assert_eq!(item.body.blocks.len(), 3);
        assert_eq!(Vault::blobs_of(&item).len(), 1);
        // loading and saving again changes nothing
        let html = json(&a.load_item(&id))["html"].as_str().unwrap().to_string();
        assert!(html.contains("📎 R1 manual.pdf"));
        assert!(!a.save_item(&id, "Recorder", &html, "").unwrap());

        let info = json(&a.file_info(blob, "R1 manual.pdf"));
        assert_eq!((info["here"].as_bool(), info["size"].as_u64(), info["program"].as_bool()), (Some(true), Some(13), Some(false)));
        let copy = PathBuf::from(a.open_file(blob, "R1 manual.pdf").unwrap());
        assert_eq!(copy.file_name().unwrap(), "R1 manual.pdf");
        assert_eq!(std::fs::read(&copy).unwrap(), b"%PDF-1.4 text");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&copy), mode(copy.parent().unwrap()), mode(copy.parent().unwrap().parent().unwrap())), (0o400, 0o700, 0o700));
        }
        assert_eq!(a.open_file(blob, "R1 manual.pdf").unwrap(), copy.display().to_string(), "opens a second time");
        let out = base.join("saved.pdf");
        a.save_file(blob, &out.display().to_string()).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"%PDF-1.4 text");

        a.lock();
        assert!(!copy.exists() && out.exists());
        assert!(a.open_file(blob, "x.pdf").is_err() && a.save_file(blob, "/nonexistent/x").is_err());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn what_is_refused() {
        let (base, mut a) = app();
        let big = base.join("big.bin");
        std::fs::File::create(&big).unwrap().set_len(MAX_FILE + 1).unwrap();
        assert!(a.add_file(&big.display().to_string(), "").unwrap_err().contains("too big (51 MB)"));
        assert!(a.add_image(&big.display().to_string()).unwrap_err().contains("too big"));
        assert!(a.add_file(&base.display().to_string(), "").unwrap_err().contains("not folders"));
        let src = base.join("x");
        std::fs::write(&src, b"#!/bin/sh").unwrap();
        let f = json(&a.add_file(&src.display().to_string(), "run\nme.SH").unwrap());
        let blob = f["blob"].as_str().unwrap();
        assert_eq!(f["name"], "run me.SH");
        assert!(a.open_file(blob, "run me.SH").unwrap_err().contains("programs"));
        assert!(a.file_copy(blob, "run me.SH").is_ok());
        // what the name turns into on disk counts, too
        let long = format!("{}.desktop.notaprogram", "x".repeat(72));
        for name in ["a.desktop.", "a.sh. .", "page.HTML", "a.exe..", long.as_str()] {
            assert!(is_program(name), "{name} → {}", disk_name(name));
        }
        assert!(!is_program("R1 manual.pdf") && !is_program("notes about sh") && !is_program("photo.jpg."));
        assert!(a.open_file(blob, "letter").unwrap_err().contains("programs"), "a script without an ending");
        let missing = "0".repeat(64);
        assert!(a.open_file(&missing, "x.pdf").unwrap_err().contains("isn't on this device"));
        assert!(a.open_file("../../etc/passwd", "x.pdf").is_err());
        assert_eq!(json(&a.file_info(&missing, "x.pdf"))["here"], false);
        // a name can't leave the folder, and keeps its ending
        let p = PathBuf::from(a.file_copy(blob, "../../up.pdf").unwrap());
        assert!(p.starts_with(a.image_cache().unwrap()) && p.extension().unwrap() == "pdf", "{p:?}");
        assert_eq!(disk_name(&format!("{}.pdf", "x".repeat(200))).len(), 80);
        assert_eq!(disk_name(".."), "Untitled");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn phone_adds_keeps_and_removes_files() {
        let (base, mut a) = app();
        let src = base.join("in");
        std::fs::write(&src, b"scan").unwrap();
        let f = json(&a.add_file(&src.display().to_string(), "Scan.pdf").unwrap());
        let id = a.create_item("note", "Papers").unwrap();
        let edits = json!([
            { "i": -1, "kind": "paragraph", "text": "See:" },
            { "i": -1, "kind": "file", "text": "Scan.pdf", "blob": f["blob"] },
            { "i": -1, "kind": "file", "text": "gone.pdf", "blob": "0".repeat(64) },
        ]);
        assert!(a.save_note_blocks(&id, "Papers", &edits.to_string()).unwrap());
        let b = json(&a.note_blocks(&id))["blocks"].clone();
        assert_eq!(b.as_array().unwrap().len(), 2, "a file the vault doesn't have isn't added");
        assert_eq!((b[1]["kind"].as_str(), b[1]["text"].as_str(), b[1]["blob"].as_str()), (Some("file"), Some("Scan.pdf"), f["blob"].as_str()));
        let same = json!([{ "i": 0, "kind": "paragraph", "text": "See:" }, { "i": 1, "kind": "file", "text": "Scan.pdf" }]);
        assert!(!a.save_note_blocks(&id, "Papers", &same.to_string()).unwrap());
        assert!(a.save_note_blocks(&id, "Papers", &json!([{ "i": 0, "kind": "paragraph", "text": "See:" }]).to_string()).unwrap());
        assert_eq!(json(&a.note_blocks(&id))["blocks"].as_array().unwrap().len(), 1);
        std::fs::remove_dir_all(base).unwrap();
    }
}
