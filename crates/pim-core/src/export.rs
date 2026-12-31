//! Export a section (or the whole vault) to one file.
//!
//! - **Markdown** (`.zip` of TextBundles): one `<title>.textbundle/` folder per
//!   item with `text.markdown`, `info.json` and `assets/`. Opens in Bear,
//!   Obsidian, iA Writer, Notesnook import, or any text editor.
//! - **HTML** (`.html`): one self-contained page, images embedded, links
//!   between exported items jump within the page. For reading and printing.
//! - **Backup** (`.zip`): `pim-export.json` with every field of every item in
//!   pim's own format plus `attachments/<hash>`. Lossless; pim can import it.
//!
//! Exports are NOT encrypted (that is their purpose); files are written 0600.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;

use base64::Engine;
use serde::Serialize;
use uuid::Uuid;
use zip::write::SimpleFileOptions;

use crate::html::{self, HtmlOptions};
use crate::links::Link;
use crate::markdown::{self, Resolver};
use crate::model::{Block, Fields, Item, Section, FILE_SCHEME};
use crate::store::Vault;
use crate::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Markdown,
    Html,
    Backup,
}

impl Format {
    pub fn parse(s: &str) -> Option<Format> {
        match s {
            "markdown" | "textbundle" => Some(Format::Markdown),
            "html" => Some(Format::Html),
            "backup" | "json" => Some(Format::Backup),
            _ => None,
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Html => "html",
            Format::Markdown | Format::Backup => "zip",
        }
    }
}

/// Suggested file name, e.g. `Tenebrary Notes 2026-12-20.zip`, `Tenebrary backup 2026-12-20.zip`.
pub fn default_file_name(section: Option<Section>, format: Format) -> String {
    let what = match (section, format) {
        (None, Format::Backup) => "backup".to_string(),
        (None, _) => "everything".to_string(),
        (Some(s), Format::Backup) => format!("{} backup", s.display_name()),
        (Some(s), _) => s.display_name().to_string(),
    };
    format!("Tenebrary {what} {}.{}", jiff::ZonedDateTime::now().date(), format.extension())
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub items: usize,
    pub attachments: usize,
    /// Attachments that could not be read (not downloaded yet, or damaged).
    /// They are left out; the export still completes.
    pub missing: usize,
}

/// Reads an attachment; a missing or damaged one is counted, not fatal.
fn read_blob(vault: &Vault, blob: &crate::model::BlobRef, missing: &mut usize) -> Result<Option<Vec<u8>>> {
    match vault.get_blob(blob) {
        Ok(d) => Ok(Some(d)),
        Err(Error::NotFound | Error::Decrypt) => {
            *missing += 1;
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// Exports `section` (or every section when `None`) to `dest`.
/// Items in the trash are left out.
pub fn export(vault: &Vault, section: Option<Section>, format: Format, dest: &Path) -> Result<Summary> {
    let (bytes, summary) = build(vault, section, format)?;
    write_private_atomic(dest, &bytes)?;
    Ok(summary)
}

/// Shortest password accepted for an encrypted export.
pub const MIN_EXPORT_PASSWORD: usize = 12;

/// Like [`export`], but the file is encrypted with `password` in the age
/// format (scrypt + ChaCha20-Poly1305; <https://age-encryption.org>). Any
/// age tool opens it (`age -d file.zip.age > file.zip`), and pim's import
/// reads it directly. File names inside are hidden too.
pub fn export_encrypted(vault: &Vault, section: Option<Section>, format: Format, dest: &Path, password: &str) -> Result<Summary> {
    let n = password.chars().count();
    if n < MIN_EXPORT_PASSWORD {
        return Err(Error::PasswordTooShort(MIN_EXPORT_PASSWORD));
    }
    if n > crate::password::MAX_CHARS {
        return Err(Error::PasswordTooLong(crate::password::MAX_CHARS));
    }
    let (bytes, summary) = build(vault, section, format)?;
    write_private_atomic(dest, &age_encrypt(&bytes, password)?)?;
    Ok(summary)
}

/// The first bytes of every age file.
pub const AGE_MAGIC: &[u8] = b"age-encryption.org/v1";

/// How hard the password of an encrypted export is to guess: scrypt with
/// N = 2^18 (256 MiB), the standard of the age tool. Left alone, the library
/// times this computer, and a fast one writes files (2^20: 1 GiB) that a
/// phone may be unable to open.
const EXPORT_WORK: u8 = 18;
/// The most work accepted when opening one (2^20: 1 GiB, 2^22: 4 GiB).
const MAX_WORK: u8 = if cfg!(target_os = "android") { 20 } else { 22 };

pub fn age_encrypt(data: &[u8], password: &str) -> Result<Vec<u8>> {
    encrypt_with_work(data, password, EXPORT_WORK)
}

fn encrypt_with_work(data: &[u8], password: &str, work: u8) -> Result<Vec<u8>> {
    use std::io::Write;
    // same Unicode form on every device (see password::normalize)
    let mut to = age::scrypt::Recipient::new(age::secrecy::SecretString::from(crate::password::normalize(password).to_string()));
    to.set_work_factor(work);
    let enc = age::Encryptor::with_recipients(std::iter::once(&to as &dyn age::Recipient)).map_err(|e| Error::Io(std::io::Error::other(e)))?;
    let mut out = Vec::with_capacity(data.len() + 256);
    let mut w = enc.wrap_output(&mut out)?;
    w.write_all(data)?;
    w.finish()?;
    Ok(out)
}

pub fn age_decrypt(data: &[u8], password: &str) -> Result<Vec<u8>> {
    use std::io::Read;
    let dec = age::Decryptor::new_buffered(data).map_err(|e| Error::BadFile(format!("Not a readable encrypted file ({e}).")))?;
    if !dec.is_scrypt() {
        return Err(Error::BadFile("This file is encrypted to a key, not a password.".into()));
    }
    let mut id = age::scrypt::Identity::new(age::secrecy::SecretString::from(crate::password::normalize(password).to_string()));
    id.set_max_work_factor(MAX_WORK);
    let mut r = dec.decrypt(std::iter::once(&id as &dyn age::Identity)).map_err(|e| match e {
        age::DecryptError::ExcessiveWork { .. } => {
            Error::BadFile("Opening this file takes more memory than this device allows. Import it on a computer, or make a new backup there with a current version of Tenebrary.".into())
        }
        _ => Error::Decrypt,
    })?;
    let mut out = Vec::new();
    // The password already opened the header, so it's the right one.
    r.read_to_end(&mut out).map_err(|_| Error::BadFile("The password is right, but the file is damaged or incomplete. Try another copy of it.".into()))?;
    Ok(out)
}

fn build(vault: &Vault, section: Option<Section>, format: Format) -> Result<(Vec<u8>, Summary)> {
    let sections: Vec<Section> = match section {
        Some(s) => vec![s],
        None => Section::ALL.to_vec(),
    };
    let mut items = Vec::new();
    for s in sections {
        let mut list = vault.list(s, false)?;
        list.sort_by_key(|i| i.created);
        items.extend(list);
    }
    let bytes_and_summary = match format {
        Format::Markdown => textbundles(vault, &items)?,
        Format::Html => html_page(vault, &items, section)?,
        Format::Backup => backup(vault, &items)?,
    };
    Ok(bytes_and_summary)
}

// ───────────────────────────── Markdown ─────────────────────────────

fn textbundles(vault: &Vault, items: &[Item]) -> Result<(Vec<u8>, Summary)> {
    let names = unique_names(items);
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip_options();
    let mut attachments = 0;
    let mut missing = 0;
    for item in items {
        let dir = format!("{}.textbundle", names[&item.id]);
        // Read attachments first so each asset name carries its real extension.
        let mut assets: Vec<(String, String, Vec<u8>)> = Vec::new(); // (hash, name, data)
        let mut used = HashSet::new();
        let files = item.body.files();
        let pictures = item.body.blocks.iter().filter_map(|b| match b {
            Block::Image { blob, .. } => Some((blob, None)),
            _ => None,
        });
        for (blob, given) in pictures.chain(files.iter().map(|(b, n)| (b, Some(n.as_str())))) {
            if assets.iter().any(|(h, _, _)| *h == blob.0) {
                continue;
            }
            let Some(data) = read_blob(vault, blob, &mut missing)? else { continue };
            let base = match given {
                Some(n) => safe_file_name(n),
                None => format!("{}.{}", &blob.0[..blob.0.len().min(16)], sniff(&data).0),
            };
            let mut name = base.clone();
            let mut n = 2;
            while !used.insert(name.to_lowercase()) {
                name = with_suffix(&base, n);
                n += 1;
            }
            assets.push((blob.0.clone(), name, data));
        }
        let mut r = BundleResolver {
            names: &names,
            assets: assets.iter().map(|(h, n, _)| (h.clone(), n.clone())).collect(),
        };
        let mut text = String::new();
        if !item.title.trim().is_empty() {
            text.push_str(&format!("# {}\n\n", item.title.trim()));
        }
        text.push_str(&markdown::to_markdown(&item.body, &mut r));
        zip.start_file(format!("{dir}/text.markdown"), opts).map_err(zip_err)?;
        zip.write_all(text.as_bytes())?;
        zip.start_file(format!("{dir}/info.json"), opts).map_err(zip_err)?;
        zip.write_all(&serde_json::to_vec_pretty(&bundle_info(item))?)?;
        for (_, file, data) in &assets {
            zip.start_file(format!("{dir}/assets/{file}"), opts).map_err(zip_err)?;
            zip.write_all(data)?;
            attachments += 1;
        }
    }
    let bytes = zip.finish().map_err(zip_err)?.into_inner();
    Ok((bytes, Summary { items: items.len(), attachments, missing }))
}

struct BundleResolver<'a> {
    names: &'a HashMap<Uuid, String>,
    /// (hash, file name in assets/), prepared before writing the text.
    assets: Vec<(String, String)>,
}

impl Resolver for BundleResolver<'_> {
    fn blob(&mut self, hash: &str, _file_name: Option<&str>) -> Option<String> {
        self.assets.iter().find(|(h, _)| h == hash).map(|(_, f)| format!("assets/{}", url_path(f)))
    }

    fn link(&mut self, href: &str) -> String {
        if let Some(file) = href.strip_prefix(FILE_SCHEME).and_then(|h| self.blob(h, None)) {
            return file;
        }
        match href.parse::<Link>() {
            Ok(l) => match self.names.get(&l.id) {
                Some(name) => format!("../{}.textbundle/text.markdown", url_path(name)),
                None => href.to_string(),
            },
            Err(_) => href.to_string(),
        }
    }
}

fn bundle_info(item: &Item) -> serde_json::Value {
    serde_json::json!({
        "version": 2,
        "type": "net.daringfireball.markdown",
        "transient": false,
        "creatorIdentifier": "org.pim",
        "org.pim": item_meta(item),
    })
}

// ───────────────────────────── HTML ─────────────────────────────

const IMG_MARK: &str = "pim-export-img:";

fn html_page(vault: &Vault, items: &[Item], section: Option<Section>) -> Result<(Vec<u8>, Summary)> {
    let ids: HashSet<Uuid> = items.iter().map(|i| i.id).collect();
    let mut body = String::new();
    let mut embedded: HashMap<String, String> = HashMap::new();
    let mut attachments = 0;
    let mut missing = 0;

    if items.len() > 1 {
        body.push_str("<nav><ul>\n");
        for it in items {
            body.push_str(&format!(
                "<li><a href=\"#item-{}\">{}</a></li>\n",
                it.id,
                esc(&display_title(it))
            ));
        }
        body.push_str("</ul></nav>\n");
    }
    for it in items {
        let mut inner = html::to_html(&it.body, &HtmlOptions { image_prefix: IMG_MARK, ..Default::default() });
        // Images → data: URIs.
        for b in &it.body.blocks {
            if let Block::Image { blob, .. } = b {
                if !embedded.contains_key(&blob.0) {
                    let uri = match read_blob(vault, blob, &mut missing)? {
                        Some(data) => {
                            attachments += 1;
                            data_uri(&data)
                        }
                        None => String::new(), // shows the alt text
                    };
                    embedded.insert(blob.0.clone(), uri);
                }
                inner = inner.replace(&format!("{IMG_MARK}{}", blob.0), &embedded[&blob.0]);
            }
        }
        for (blob, name) in &it.body.files() {
            let href = format!("href=\"{FILE_SCHEME}{}\"", blob.0);
            if inner.contains(&href) {
                let replacement = match read_blob(vault, blob, &mut missing)? {
                    Some(data) => {
                        attachments += 1;
                        // An SVG can hold scripts: only ever a download.
                        let uri = data_uri(&data).replacen("data:image/svg+xml;", "data:application/octet-stream;", 1);
                        format!("href=\"{uri}\" download=\"{}\"", esc(name))
                    }
                    None => "title=\"attachment missing\"".to_string(),
                };
                inner = inner.replace(&href, &replacement);
            }
        }
        // Links to exported items → in-page anchors.
        for target in it.body.link_targets() {
            if let Ok(l) = target.parse::<Link>() {
                if ids.contains(&l.id) {
                    inner = inner.replace(&format!("href=\"{target}\""), &format!("href=\"#item-{}\"", l.id));
                }
            }
        }
        let mut meta = vec![it.section.as_str().to_string(), fmt_millis(it.updated.millis)];
        meta.extend(flags(it));
        let style = match &it.fields {
            Fields::Memo { color: Some(c), .. } if !c.is_empty() => format!(" data-color=\"{}\"", esc(c)),
            _ => String::new(),
        };
        body.push_str(&format!(
            "<article id=\"item-{}\"{style}>\n<h2>{}</h2>\n<p class=\"meta\">{}</p>\n{}</article>\n",
            it.id,
            esc(&display_title(it)),
            esc(&meta.join(" · ")),
            inner
        ));
    }
    let title = match section {
        Some(s) => format!("{} — Tenebrary export", s.display_name()),
        None => "Tenebrary export".to_string(),
    };
    let page = html::to_html_page(&title, &format!("<style>{EXTRA_CSS}</style>\n{body}"));
    Ok((page.into_bytes(), Summary { items: items.len(), attachments, missing }))
}

fn data_uri(data: &[u8]) -> String {
    format!("data:{};base64,{}", sniff(data).1, base64::engine::general_purpose::STANDARD.encode(data))
}

const EXTRA_CSS: &str = "article{border-top:1px solid #ccc;margin-top:2rem;padding-top:.5rem}\
.meta{color:#777;font-size:.85rem;margin-top:-.8rem}\
article[data-color]{padding:.5rem 1rem;border-radius:.6rem;border:1px solid #ccc}\
article[data-color=red]{background:#fbe4e4}article[data-color=orange]{background:#fdebd3}\
article[data-color=yellow]{background:#fdf6c9}article[data-color=green]{background:#e3f4dc}\
article[data-color=teal]{background:#d9f1ed}article[data-color=blue]{background:#dceaf7}article[data-color=darkblue]{background:#d4ddf6}\
article[data-color=purple]{background:#ebe1f5}article[data-color=pink]{background:#f9e0ec}\
article[data-color=brown]{background:#efe3d7}article[data-color=gray]{background:#ececec}\
@media print{nav{display:none}article{break-inside:avoid-page}}";

// ───────────────────────────── Backup ─────────────────────────────

#[derive(Serialize)]
struct BackupFile<'a> {
    format: &'static str,
    version: u32,
    exported_ms: u64,
    items: &'a [Item],
}

pub const BACKUP_FORMAT: &str = "pim-export";

fn backup(vault: &Vault, items: &[Item]) -> Result<(Vec<u8>, Summary)> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip_options();
    let file = BackupFile { format: BACKUP_FORMAT, version: 1, exported_ms: crate::model::Hlc::now_millis(), items };
    zip.start_file("pim-export.json", opts).map_err(zip_err)?;
    zip.write_all(&serde_json::to_vec_pretty(&file)?)?;
    let mut seen = HashSet::new();
    let (mut attachments, mut missing) = (0, 0);
    for it in items {
        for b in &it.body.blocks {
            if let Block::Image { blob, .. } | Block::File { blob, .. } = b {
                if seen.insert(blob.0.clone()) {
                    if let Some(data) = read_blob(vault, blob, &mut missing)? {
                        zip.start_file(format!("attachments/{}", blob.0), opts).map_err(zip_err)?;
                        zip.write_all(&data)?;
                        attachments += 1;
                    }
                }
            }
        }
    }
    let bytes = zip.finish().map_err(zip_err)?.into_inner();
    Ok((bytes, Summary { items: items.len(), attachments, missing }))
}

// ───────────────────────────── helpers ─────────────────────────────

fn zip_options() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o600)
}

fn zip_err(e: zip::result::ZipError) -> Error {
    Error::Io(std::io::Error::other(e))
}

fn item_meta(item: &Item) -> serde_json::Value {
    serde_json::json!({
        "id": item.id,
        "section": item.section.as_str(),
        "title": item.title,
        "created_ms": item.created.millis,
        "updated_ms": item.updated.millis,
        "tags": item.tags,
        "fields": item.fields,
    })
}

fn display_title(it: &Item) -> String {
    // Journal entries lead with their day, so an export sorts by date.
    if let Fields::Journal(j) = &it.fields {
        let created = jiff::Timestamp::from_millisecond(it.created.millis as i64)
            .map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).date())
            .unwrap_or_default();
        let day = j.day(created).to_string();
        let t = it.title.trim();
        return if t.is_empty() { day } else { format!("{day} {t}") };
    }
    let t = it.title.trim();
    // An important date is nothing without its day.
    if let Fields::Date(d) = &it.fields {
        let day = if d.no_year { d.date.get(5..).unwrap_or("") } else { &d.date };
        return format!("{day} {t}").trim().to_string();
    }
    if !t.is_empty() {
        return t.to_string();
    }
    let first = it.body.plain_text();
    let first = first.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("Untitled");
    first.chars().take(60).collect()
}

fn flags(it: &Item) -> Vec<String> {
    let mut f = Vec::new();
    match &it.fields {
        Fields::Note { pinned, favorite, .. } => {
            if *pinned {
                f.push("pinned".into());
            }
            if *favorite {
                f.push("favorite".into());
            }
        }
        Fields::Memo { pinned, archived, .. } => {
            if *pinned {
                f.push("pinned".into());
            }
            if *archived {
                f.push("archived".into());
            }
        }
        _ => {}
    }
    f.extend(it.tags.iter().map(|t| format!("#{t}")));
    f
}

/// One file/folder name per item, unique within the export.
fn unique_names(items: &[Item]) -> HashMap<Uuid, String> {
    let mut used = HashSet::new();
    let mut out = HashMap::new();
    for it in items {
        let base = safe_file_name(&display_title(it));
        let mut name = base.clone();
        let mut n = 2;
        while !used.insert(name.to_lowercase()) {
            name = format!("{base} ({n})");
            n += 1;
        }
        out.insert(it.id, name);
    }
    out
}

/// A file name that is valid on Linux, Windows, macOS and Android.
pub fn safe_file_name(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c })
        .collect();
    let mut t: String = cleaned.trim().trim_matches('.').trim().chars().take(80).collect();
    t = t.trim_end().to_string();
    let upper = t.to_uppercase();
    let stem = upper.split('.').next().unwrap_or("");
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem)
        || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4);
    if t.is_empty() || reserved {
        t = format!("Untitled{}", if reserved { format!(" {t}") } else { String::new() });
    }
    t
}

fn with_suffix(name: &str, n: usize) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} ({n}).{ext}"),
        _ => format!("{name} ({n})"),
    }
}

/// Percent-encodes what Markdown link targets and URLs can't hold.
fn url_path(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~!$&'*+,;=@".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// (file extension, MIME type) from the first bytes.
pub fn sniff(data: &[u8]) -> (&'static str, &'static str) {
    let starts = |p: &[u8]| data.starts_with(p);
    if starts(b"\x89PNG\r\n\x1a\n") {
        ("png", "image/png")
    } else if starts(b"\xff\xd8\xff") {
        ("jpg", "image/jpeg")
    } else if starts(b"GIF87a") || starts(b"GIF89a") {
        ("gif", "image/gif")
    } else if data.len() > 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        ("webp", "image/webp")
    } else if starts(b"%PDF") {
        ("pdf", "application/pdf")
    } else if data.len() > 12 && &data[4..8] == b"ftyp" && (&data[8..12] == b"avif" || &data[8..12] == b"avis") {
        ("avif", "image/avif")
    } else if starts(b"BM") {
        ("bmp", "image/bmp")
    } else if String::from_utf8_lossy(&data[..data.len().min(512)]).to_lowercase().contains("<svg") {
        ("svg", "image/svg+xml")
    } else {
        ("bin", "application/octet-stream")
    }
}

fn fmt_millis(ms: u64) -> String {
    // UTC date, YYYY-MM-DD (civil-from-days; no time-zone database needed).
    let days = (ms / 86_400_000) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn write_private_atomic(dest: &Path, data: &[u8]) -> Result<()> {
    dest.file_name().ok_or_else(|| Error::Io(std::io::Error::other("no file name")))?;
    crate::store::write_private(dest, data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::KdfParams;
    use crate::model::{Marks, RichDoc, Span};
    use std::io::Read;

    // 1×1 PNG
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\0\0\0\rIDATx\x9cc\xf8\xcf\xc0\xf0\x1f\0\x05\0\x01\xff\x89\x99=\x1d\0\0\0\0IEND\xaeB`\x82";

    fn vault(name: &str) -> (std::path::PathBuf, Vault) {
        let dir = std::env::temp_dir().join(format!("pim-export-{name}-{}", Uuid::now_v7()));
        let v = Vault::create_with_kdf(&dir, "test-password", KdfParams::insecure_for_tests()).unwrap();
        (dir, v)
    }

    fn link(text: &str, href: String) -> Span {
        Span { text: text.into(), marks: Marks { link: Some(href), ..Default::default() } }
    }

    /// Two linked notes (one with a picture and a PDF), one colored memo,
    /// one trashed note that must not be exported.
    fn sample(v: &mut Vault) -> (Item, Item) {
        let img = v.put_blob(PNG).unwrap();
        let pdf = v.put_blob(b"%PDF-1.4 fake").unwrap();
        let mut b = Item::new(Section::Note, "Gear list");
        b.body = RichDoc { blocks: vec![Block::Check { indent: 0, checked: true, content: vec![Span::plain("Tent")] }] };
        v.put(&mut b).unwrap();
        let mut a = Item::new(Section::Note, "Trip: plan/v2");
        a.body = RichDoc {
            blocks: vec![
                Block::Paragraph { content: vec![Span::plain("See "), link("gear", b.link().to_string())] },
                Block::Image { blob: img.clone(), alt: "map".into(), width: None },
                Block::File { blob: pdf, name: "permit.pdf".into() },
                Block::Image { blob: img, alt: "same map again".into(), width: None },
            ],
        };
        v.put(&mut a).unwrap();
        let mut m = Item::new(Section::Memo, "Gate code");
        m.fields = Fields::Memo { color: Some("yellow".into()), pinned: true, archived: false };
        m.body = RichDoc { blocks: vec![Block::Paragraph { content: vec![Span::plain("4417#")] }] };
        v.put(&mut m).unwrap();
        let mut gone = Item::new(Section::Note, "Trashed note");
        v.put(&mut gone).unwrap();
        v.delete(gone.id).unwrap();
        (a, b)
    }

    fn unzip(path: &Path) -> HashMap<String, Vec<u8>> {
        let mut z = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        let mut out = HashMap::new();
        for i in 0..z.len() {
            let mut f = z.by_index(i).unwrap();
            let mut data = Vec::new();
            f.read_to_end(&mut data).unwrap();
            out.insert(f.name().unwrap().to_string(), data);
        }
        out
    }

    #[test]
    fn journal_files_lead_with_the_day() {
        let (dir, mut v) = vault("journal");
        let mut a = Item::new(Section::Journal, "Snow day");
        a.fields = Fields::Journal(crate::journal::JournalFields { date: "2026-12-20".into(), ..Default::default() });
        a.body = RichDoc { blocks: vec![Block::Paragraph { content: vec![Span::plain("Shoveled twice.")] }] };
        v.put(&mut a).unwrap();
        let mut b = Item::new(Section::Journal, "");
        b.fields = Fields::Journal(crate::journal::JournalFields { date: "2026-12-21".into(), ..Default::default() });
        b.body = RichDoc { blocks: vec![Block::Paragraph { content: vec![Span::plain("Quiet.")] }] };
        v.put(&mut b).unwrap();
        let dest = dir.join("journal.zip");
        export(&v, Some(Section::Journal), Format::Markdown, &dest).unwrap();
        let mut names: Vec<_> = unzip(&dest).keys().filter(|n| n.ends_with("text.markdown")).cloned().collect();
        names.sort();
        assert_eq!(names, ["2026-12-20 Snow day.textbundle/text.markdown", "2026-12-21.textbundle/text.markdown"]);
    }

    #[test]
    fn markdown_textbundles() {
        let (dir, mut v) = vault("md");
        sample(&mut v);
        let dest = dir.join("notes.zip");
        let s = export(&v, Some(Section::Note), Format::Markdown, &dest).unwrap();
        assert_eq!(s, Summary { items: 2, attachments: 2, missing: 0 }); // image stored once, plus the PDF
        let files = unzip(&dest);
        let mut names: Vec<_> = files.keys().cloned().collect();
        names.sort();
        let img = format!("Trip- plan-v2.textbundle/assets/{}.png", &blake3::hash(PNG).to_hex()[..16]);
        let mut expected = vec![
            "Gear list.textbundle/info.json",
            "Gear list.textbundle/text.markdown",
            "Trip- plan-v2.textbundle/assets/permit.pdf",
            img.as_str(),
            "Trip- plan-v2.textbundle/info.json",
            "Trip- plan-v2.textbundle/text.markdown",
        ];
        expected.sort();
        assert_eq!(names, expected);
        let text = String::from_utf8(files["Trip- plan-v2.textbundle/text.markdown"].clone()).unwrap();
        assert!(text.starts_with("# Trip: plan/v2\n\n"), "{text}");
        assert!(text.contains("See [gear](../Gear%20list.textbundle/text.markdown)"), "{text}");
        assert!(text.contains(&format!("![map](assets/{}.png)", &blake3::hash(PNG).to_hex()[..16])), "{text}");
        assert!(text.contains("[permit.pdf](assets/permit.pdf)"), "{text}");
        assert_eq!(files[&img], PNG);
        let info: serde_json::Value = serde_json::from_slice(&files["Gear list.textbundle/info.json"]).unwrap();
        assert_eq!(info["type"], "net.daringfireball.markdown");
        assert_eq!(info["org.pim"]["section"], "note");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&dest).unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn html_single_page() {
        let (dir, mut v) = vault("html");
        let (a, b) = sample(&mut v);
        let dest = dir.join("all.html");
        let s = export(&v, None, Format::Html, &dest).unwrap();
        assert_eq!(s.items, 3);
        let page = std::fs::read_to_string(&dest).unwrap();
        assert!(page.contains("data:image/png;base64,"));
        assert!(!page.contains(IMG_MARK));
        assert!(!page.contains("pim-blob:"));
        assert!(page.contains("download=\"permit.pdf\""));
        assert!(page.contains(&format!("href=\"#item-{}\"", b.id)));
        assert!(page.contains(&format!("id=\"item-{}\"", a.id)));
        assert!(page.contains("data-color=\"yellow\""));
        assert!(page.contains("Trip: plan/v2"));
        assert!(!page.contains("Trashed note"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn backup_is_lossless() {
        let (dir, mut v) = vault("backup");
        let (a, _) = sample(&mut v);
        let dest = dir.join("backup.zip");
        let s = export(&v, None, Format::Backup, &dest).unwrap();
        assert_eq!(s, Summary { items: 3, attachments: 2, missing: 0 });
        let files = unzip(&dest);
        let json: serde_json::Value = serde_json::from_slice(&files["pim-export.json"]).unwrap();
        assert_eq!(json["format"], BACKUP_FORMAT);
        let items: Vec<Item> = serde_json::from_value(json["items"].clone()).unwrap();
        assert_eq!(items.len(), 3);
        let back = items.iter().find(|i| i.id == a.id).unwrap();
        assert_eq!(back.body, v.get(a.id).unwrap().body);
        assert_eq!(files[&format!("attachments/{}", blake3::hash(PNG).to_hex())], PNG);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_attachment_does_not_stop_export() {
        let (dir, mut v) = vault("missing");
        let mut n = Item::new(Section::Note, "Has a lost picture");
        let lost = crate::model::BlobRef("ab".repeat(32));
        n.body = RichDoc {
            blocks: vec![
                Block::Image { blob: lost.clone(), alt: "lost".into(), width: None },
                Block::File { blob: lost, name: "lost.pdf".into() },
                Block::Paragraph { content: vec![Span::plain("text survives")] },
            ],
        };
        v.put(&mut n).unwrap();
        for f in [Format::Markdown, Format::Html, Format::Backup] {
            let dest = dir.join(format!("out.{}", f.extension()));
            let s = export(&v, Some(Section::Note), f, &dest).unwrap();
            assert_eq!((s.items, s.attachments), (1, 0), "{f:?}");
            assert!(s.missing >= 1, "{f:?}");
        }
        let page = std::fs::read_to_string(dir.join("out.html")).unwrap();
        assert!(page.contains("text survives") && !page.contains("pim-blob:") && !page.contains(IMG_MARK));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn file_names_are_safe() {
        assert_eq!(safe_file_name("a/b\\c:d*e?f\"g<h>i|j"), "a-b-c-d-e-f-g-h-i-j");
        assert_eq!(safe_file_name("  ..hidden.. "), "hidden");
        assert_eq!(safe_file_name(""), "Untitled");
        assert_eq!(safe_file_name("con"), "Untitled con");
        assert_eq!(safe_file_name(&"x".repeat(200)).len(), 80);
        assert_eq!(fmt_millis(1_766_188_800_000), "2025-12-20");
    }

    /// Every device can open a file from any other: the same work
    /// everywhere, and "too much work" isn't called a wrong password.
    #[test]
    fn encrypted_files_open_on_other_devices() {
        let pw = "a long backup password";
        let file = age_encrypt(b"data", pw).unwrap();
        let head = String::from_utf8_lossy(&file[..100]).to_string();
        assert!(head.lines().nth(1).unwrap().ends_with(" 18"), "{head}");
        assert_eq!(age_decrypt(&file, pw).unwrap(), b"data");
        // cut short on the way: not the password's fault
        assert!(matches!(age_decrypt(&file[..file.len() - 1], pw), Err(Error::BadFile(_))));
        // the header alone decides: no need to do the work here
        let heavy = String::from_utf8_lossy(&encrypt_with_work(b"data", pw, 2).unwrap()[..100]).replacen(" 2\n", " 30\n", 1);
        assert!(matches!(age_decrypt(heavy.as_bytes(), pw), Err(Error::BadFile(_))));
    }

    #[test]
    fn encrypted_backup_round_trip() {
        let (dir, mut v) = vault("enc");
        let mut n = crate::model::Item::new(Section::Note, "Secret plans");
        v.put(&mut n).unwrap();
        let out = dir.with_extension("zip.age");
        assert!(matches!(export_encrypted(&v, None, Format::Backup, &out, "short"), Err(Error::PasswordTooShort(12))));
        export_encrypted(&v, None, Format::Backup, &out, "a long backup password").unwrap();
        let raw = std::fs::read(&out).unwrap();
        assert!(raw.starts_with(AGE_MAGIC));
        assert!(!raw.windows(12).any(|w| w == b"Secret plans"), "titles must not show in the file");
        let (dir2, mut v2) = vault("enc2");
        let kind = crate::import::Kind::Backup;
        assert!(matches!(crate::import::import(&mut v2, kind, &out), Err(Error::NeedsPassword)));
        assert!(matches!(crate::import::import_with_password(&mut v2, kind, &out, Some("wrong password!!")), Err(Error::Decrypt)));
        let s = crate::import::import_with_password(&mut v2, kind, &out, Some("a long backup password")).unwrap();
        assert_eq!(s.imported, 1);
        assert_eq!(v2.list(Section::Note, false).unwrap()[0].title, "Secret plans");
        // a plain age tool sees an ordinary zip inside
        let zip = age_decrypt(&raw, "a long backup password").unwrap();
        assert!(zip.starts_with(b"PK"));
        for d in [&dir, &dir2] {
            let _ = std::fs::remove_dir_all(d);
        }
        let _ = std::fs::remove_file(&out);
    }
}
