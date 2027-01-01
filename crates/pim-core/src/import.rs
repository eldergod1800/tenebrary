//! Importers. Each reads an export from another app (a `.zip`, or a folder)
//! and adds its items to the vault.
//!
//! - **Anchor** (`anchor-export-*.zip`, Settings → Export in Anchor):
//!   `manifest.json` + `attachments/`. Notes become **memos** with their
//!   color, pin, archive state, tags and pictures. Bodies are Quill Delta.
//! - **Notesnook / Markdown / HTML** (`.zip` or folder): every `.md`,
//!   `.markdown`, `.html`, `.htm` and `.txt` file becomes a **note**. YAML
//!   front matter (title, dates, tags, pinned, favorite) is used when present;
//!   pictures referenced by relative path are brought in; folders are kept.
//!   TextBundles (`*.textbundle/`) are read too, including pim's own Markdown
//!   export.
//! - **pim backup** (pim's own `.zip` backup): lossless restore.
//! - **Google Keep** (takeout.google.com, the `.zip` or the unpacked folder):
//!   one `.json` per note. Notes become **memos** with their color, pin,
//!   archive state, labels (as tags), checklists, formatting and pictures.
//! - **OpenTodo** (Settings → Data → "Download export (JSON)", or the ZIP
//!   with files): projects become lists, tasks become **to-dos** with their
//!   subtasks, dates, repeats, priorities, labels (as tags), reminders and
//!   notes. Habits become pim habits (their done/skipped days and amount
//!   tallies become check-ins). Comments and attachments are left for later.
//!
//! Importing the same export again skips what was already imported (tracked
//! per source in the vault), so an interrupted or repeated import is safe.
//! Nothing is ever extracted to disk; entries are read into memory with size
//! limits.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use crate::export::sniff;
use crate::habits::HabitFields;
use crate::html::{self, HtmlOptions};
use crate::model::{BlobRef, Block, Fields, Hlc, Inline, Item, Marks, RichDoc, Section, Span};
use crate::store::Vault;
use crate::{Error, Result};

/// Largest single file read from an export (pictures, attachments, notes).
const MAX_ENTRY: u64 = 256 * 1024 * 1024;
/// Everything read from one zip: this much, or [`MAX_RATIO`] times the
/// zip's own size if that is more. Real exports stay far below; a zip made
/// to fill the disk doesn't.
const MAX_UNPACKED: u64 = 2 << 30;
const MAX_RATIO: u64 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Anchor,
    Notesnook,
    Markdown,
    Backup,
    OpenTodo,
    Keep,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Kind> {
        match s {
            "anchor" => Some(Kind::Anchor),
            "notesnook" => Some(Kind::Notesnook),
            "markdown" | "html" | "files" => Some(Kind::Markdown),
            "backup" | "pim" => Some(Kind::Backup),
            "opentodo" => Some(Kind::OpenTodo),
            "keep" => Some(Kind::Keep),
            _ => None,
        }
    }

    fn source(self) -> &'static str {
        match self {
            Kind::Anchor => "anchor",
            Kind::Notesnook => "notesnook",
            Kind::Markdown => "markdown",
            Kind::Backup => "pim-backup",
            Kind::OpenTodo => "opentodo",
            Kind::Keep => "google-keep",
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Items added.
    pub imported: usize,
    /// Of `imported`, how many are habits (OpenTodo).
    pub habits: usize,
    /// Already imported earlier (left alone).
    pub skipped: usize,
    /// In the other app's trash; not imported.
    pub trashed: usize,
    pub attachments: usize,
    /// Pictures/attachments referenced but not found in the export.
    pub missing: usize,
    /// Things pim can't represent yet (e.g. reminders), one line each.
    pub notes: Vec<String>,
}

pub fn import(vault: &mut Vault, kind: Kind, path: &Path) -> Result<Summary> {
    import_with_password(vault, kind, path, None)
}

/// [`import`] for a file that may be encrypted (age, with a password, as
/// pim's encrypted export writes). Without a password an encrypted file
/// fails with [`Error::NeedsPassword`].
pub fn import_with_password(vault: &mut Vault, kind: Kind, path: &Path, password: Option<&str>) -> Result<Summary> {
    if kind == Kind::OpenTodo {
        return opentodo(vault, &read_json_export(path, password)?);
    }
    let mut src = Source::open(path, password)?;
    match kind {
        Kind::Anchor => anchor(vault, &mut src),
        Kind::Notesnook | Kind::Markdown => files(vault, &mut src, kind),
        Kind::Backup => backup(vault, &mut src),
        Kind::Keep => keep(vault, &mut src),
        Kind::OpenTodo => unreachable!("handled above"),
    }
}

// ───────────────────────────── source: zip or folder ─────────────────────────────

trait ReadSeek: std::io::Read + std::io::Seek {}
impl<T: std::io::Read + std::io::Seek> ReadSeek for T {}

enum Source {
    /// With how many bytes may still be unpacked.
    Zip(zip::ZipArchive<Box<dyn ReadSeek>>, u64),
    Dir(PathBuf),
}

fn unpack_limit(zip_size: u64) -> u64 {
    zip_size.saturating_mul(MAX_RATIO).max(MAX_UNPACKED)
}

impl Source {
    fn open(path: &Path, password: Option<&str>) -> Result<Source> {
        if path.is_dir() {
            return Ok(Source::Dir(path.to_path_buf()));
        }
        let mut f = std::fs::File::open(path)?;
        let mut head = [0u8; 21];
        let got = std::io::Read::read(&mut f, &mut head)?;
        std::io::Seek::rewind(&mut f)?;
        let mut reader: Box<dyn ReadSeek> = if got == head.len() && head == crate::export::AGE_MAGIC {
            let Some(pw) = password else { return Err(Error::NeedsPassword) };
            let mut data = Vec::new();
            std::io::Read::read_to_end(&mut f, &mut data)?;
            Box::new(std::io::Cursor::new(crate::export::age_decrypt(&data, pw)?))
        } else {
            Box::new(f)
        };
        let size = std::io::Seek::seek(&mut reader, std::io::SeekFrom::End(0))?;
        std::io::Seek::rewind(&mut reader)?;
        zip::ZipArchive::new(reader)
            .map(|z| Source::Zip(z, unpack_limit(size)))
            .map_err(|_| Error::BadFile("That isn't a file Tenebrary can import, or it's damaged (no ZIP inside).".into()))
    }

    /// Every file, as a `/`-separated path relative to the root.
    fn list(&mut self) -> Vec<String> {
        match self {
            Source::Zip(z, _) => (0..z.len())
                .filter_map(|i| {
                    let f = z.by_index_raw(i).ok()?;
                    if f.is_dir() {
                        return None;
                    }
                    // enclosed_name() rejects absolute paths and `..`
                    let p = f.enclosed_name()?;
                    Some(p.to_string_lossy().replace('\\', "/"))
                })
                .collect(),
            Source::Dir(root) => {
                let mut out = Vec::new();
                let mut stack = vec![root.clone()];
                while let Some(d) = stack.pop() {
                    let Ok(rd) = std::fs::read_dir(&d) else { continue };
                    for e in rd.flatten() {
                        let p = e.path();
                        let Ok(ft) = e.file_type() else { continue };
                        if ft.is_symlink() {
                            continue; // never follow links out of the chosen folder
                        }
                        if ft.is_dir() {
                            stack.push(p);
                        } else if let Ok(rel) = p.strip_prefix(root.as_path()) {
                            out.push(rel.to_string_lossy().replace('\\', "/"));
                        }
                    }
                }
                out.sort();
                out
            }
        }
    }

    fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        match self {
            Source::Zip(z, left) => {
                let f = z.by_name(path).ok()?;
                let max = MAX_ENTRY.min(*left);
                if f.size() > max {
                    return None;
                }
                // The size is only what the zip claims: start small.
                let mut data = Vec::with_capacity(f.size().min(1 << 20) as usize);
                f.take(max + 1).read_to_end(&mut data).ok()?;
                if data.len() as u64 > max {
                    return None;
                }
                *left -= data.len() as u64;
                Some(data)
            }
            Source::Dir(root) => {
                let rel = Path::new(path);
                if rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
                    return None;
                }
                let p = root.join(rel);
                let meta = std::fs::symlink_metadata(&p).ok()?;
                if !meta.is_file() || meta.len() > MAX_ENTRY {
                    return None;
                }
                std::fs::read(p).ok()
            }
        }
    }

    /// Last-modified time of a file, in milliseconds (0 if unknown).
    fn modified_ms(&mut self, path: &str) -> u64 {
        match self {
            Source::Zip(z, _) => z
                .by_name(path)
                .ok()
                .and_then(|f| f.last_modified())
                // 1980-01-01 is the zip format's "no date" default.
                .filter(|d| !(d.year() <= 1980 && d.month() == 1 && d.day() == 1))
                .map(|d| {
                    civil_to_ms(d.year() as i64, d.month() as i64, d.day() as i64)
                        + (d.hour() as u64 * 3600 + d.minute() as u64 * 60 + d.second() as u64) * 1000
                })
                .unwrap_or(0),
            Source::Dir(root) => std::fs::metadata(root.join(path))
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0),
        }
    }
}

// ───────────────────────────── Anchor ─────────────────────────────

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AnchorManifest {
    format: String,
    #[serde(default)]
    tags: Vec<AnchorTag>,
    #[serde(default)]
    notes: Vec<AnchorNote>,
}

#[derive(Deserialize)]
struct AnchorTag {
    id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AnchorNote {
    id: String,
    #[serde(default)]
    origin: Option<String>,
    #[serde(default)]
    title: String,
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    is_archived: bool,
    #[serde(default)]
    is_pinned: bool,
    #[serde(default)]
    background: Option<String>,
    #[serde(default)]
    tag_ids: Vec<String>,
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default)]
    updated_at: Option<String>,
    #[serde(default)]
    attachments: Vec<AnchorAttachment>,
    #[serde(default)]
    reminder: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AnchorAttachment {
    #[serde(rename = "type")]
    kind: String,
    original_filename: String,
    #[serde(default)]
    position: i64,
    archive_path: String,
}

fn anchor(vault: &mut Vault, src: &mut Source) -> Result<Summary> {
    let data = src
        .read("manifest.json")
        .ok_or_else(|| Error::BadFile("This isn't an Anchor export (no manifest.json inside).".to_string()))?;
    let m: AnchorManifest = serde_json::from_slice(&data)?;
    if m.format != "anchor-export" {
        return Err(Error::BadFile(format!("Unexpected Anchor export format \"{}\".", m.format)));
    }
    let tag_names: HashMap<&str, &str> = m.tags.iter().map(|t| (t.id.as_str(), t.name.as_str())).collect();
    let mut sum = Summary::default();
    let mut reminders = 0;
    for n in &m.notes {
        if n.state.as_deref() == Some("trashed") {
            sum.trashed += 1;
            continue;
        }
        if vault.imported_item("anchor", &n.id)?.is_some() {
            sum.skipped += 1;
            continue;
        }
        let mut item = Item::new(Section::Memo, n.title.trim());
        item.body = match n.content.as_deref() {
            Some(c) => delta_to_doc(c),
            None => RichDoc::default(),
        };
        let mut atts: Vec<&AnchorAttachment> = n.attachments.iter().collect();
        atts.sort_by_key(|a| a.position);
        for a in atts {
            match src.read(&a.archive_path) {
                Some(bytes) => {
                    let blob = vault.put_blob(&bytes)?;
                    sum.attachments += 1;
                    item.body.blocks.push(if a.kind == "image" {
                        Block::Image { blob, alt: a.original_filename.clone(), width: None }
                    } else {
                        Block::File { blob, name: a.original_filename.clone() }
                    });
                }
                None => sum.missing += 1,
            }
        }
        item.fields = Fields::Memo {
            color: n.background.as_deref().and_then(anchor_color).map(str::to_string),
            pinned: n.is_pinned,
            archived: n.is_archived,
        };
        item.tags = n.tag_ids.iter().filter_map(|id| tag_names.get(id.as_str())).map(|s| s.to_string()).collect();
        if n.origin.as_deref() == Some("shared") {
            item.tags.push("shared".into());
        }
        if n.reminder.is_some() {
            reminders += 1;
        }
        set_times(&mut item, n.created_at.as_deref().and_then(parse_iso), n.updated_at.as_deref().and_then(parse_iso));
        if vault.put_imported(&mut item, "anchor", &n.id)? {
            sum.imported += 1;
        } else {
            sum.skipped += 1;
        }
    }
    if reminders > 0 {
        sum.notes.push(format!(
            "{reminders} reminder{} not imported (reminders come with To-dos).",
            if reminders == 1 { " was" } else { "s were" }
        ));
    }
    Ok(sum)
}

// ───────────────────────────── Google Keep ─────────────────────────────

/// A note as Google Takeout writes it. Everything may be missing; what makes
/// it a Keep note is checked in [`keep`].
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct KeepNote {
    title: String,
    text_content: Option<String>,
    text_content_html: Option<String>,
    list_content: Option<Vec<KeepLine>>,
    color: Option<String>,
    is_pinned: bool,
    is_archived: bool,
    is_trashed: bool,
    labels: Vec<KeepLabel>,
    annotations: Vec<KeepLink>,
    attachments: Vec<KeepFile>,
    created_timestamp_usec: Option<u64>,
    user_edited_timestamp_usec: Option<u64>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct KeepLine {
    text: String,
    is_checked: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct KeepLabel {
    name: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct KeepLink {
    title: String,
    url: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct KeepFile {
    file_path: String,
}

fn keep_color(c: &str) -> Option<&'static str> {
    Some(match c {
        "RED" => "red",
        "ORANGE" => "orange",
        "YELLOW" => "yellow",
        "GREEN" => "green",
        "TEAL" => "teal",
        "BLUE" => "blue",
        "CERULEAN" => "darkblue",
        "PURPLE" => "purple",
        "PINK" => "pink",
        "BROWN" => "brown",
        "GRAY" => "gray",
        _ => return None,
    })
}

/// A note's text with its bold, italics and headings, if the export has them
/// and they say the same as the plain text. Colors and fonts stay out.
fn keep_formatted(html: &str, plain: &str) -> Option<Vec<Block>> {
    let letters = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    if html.len() > crate::clip::MAX_HTML || html::depth(html) > crate::clip::MAX_DEPTH {
        return None;
    }
    let mut doc = html::from_html(html, &HtmlOptions::default(), None);
    for b in &mut doc.blocks {
        let (Block::Paragraph { content } | Block::Heading { content, .. } | Block::Bullet { content, .. } | Block::Numbered { content, .. } | Block::Quote { content }) = b
        else {
            return None;
        };
        for s in content {
            s.marks = Marks { bold: s.marks.bold, italic: s.marks.italic, underline: s.marks.underline && s.marks.link.is_none(), strike: s.marks.strike, link: s.marks.link.take().filter(|l| web_url(l)), ..Marks::default() };
        }
    }
    (letters(&doc.plain_text()) == letters(plain)).then_some(doc.blocks)
}

fn web_url(u: &str) -> bool {
    (u.starts_with("https://") || u.starts_with("http://")) && !u.contains(|c: char| c.is_whitespace() || c.is_control())
}

/// The export's file for an attachment. Keep writes `.jpeg` in the note and
/// names the file `.jpg`, so the ending may differ.
fn keep_file<'a>(files: &'a BTreeSet<String>, dir: &str, name: &str) -> Option<&'a str> {
    if name.is_empty() {
        return None;
    }
    let path = format!("{dir}{name}");
    if let Some(f) = files.get(&path) {
        return Some(f);
    }
    let stem = &path[..path.rfind('.').filter(|i| *i > dir.len())? + 1];
    files.range(stem.to_string()..).take_while(|f| f.starts_with(stem)).find(|f| !f[stem.len()..].contains(['.', '/']) && !f.ends_with(".json") && !f.ends_with(".html")).map(String::as_str)
}

fn keep(vault: &mut Vault, src: &mut Source) -> Result<Summary> {
    let files: BTreeSet<String> = src.list().into_iter().collect();
    let mut notes: Vec<(String, KeepNote)> = Vec::new();
    for path in files.iter().filter(|f| f.to_lowercase().ends_with(".json")) {
        // Takeout can hold other products' files too.
        let Some(v) = src.read(path).and_then(|d| serde_json::from_slice::<Value>(&d).ok()) else { continue };
        if v.get("isTrashed").is_none() || v.get("userEditedTimestampUsec").is_none() {
            continue;
        }
        if let Ok(n) = serde_json::from_value(v) {
            notes.push((path.clone(), n));
        }
    }
    if notes.is_empty() {
        return Err(Error::BadFile("No Google Keep notes in there. At takeout.google.com choose Keep, and .zip as the file type.".to_string()));
    }
    // The time a note was made is the closest it has to an id: file names
    // follow the title, which changes. Notes made in one go share it.
    let mut made: HashMap<u64, usize> = HashMap::new();
    for (_, n) in &notes {
        *made.entry(n.created_timestamp_usec.unwrap_or(0)).or_default() += 1;
    }
    let mut sum = Summary::default();
    for (path, n) in &notes {
        if n.is_trashed {
            sum.trashed += 1;
            continue;
        }
        let (dir, file) = path.split_at(path.rfind('/').map_or(0, |i| i + 1));
        let id = match n.created_timestamp_usec {
            Some(t) if t > 0 && made[&t] == 1 => t.to_string(),
            t => format!("{}/{file}", t.unwrap_or(0)),
        };
        if vault.imported_item(Kind::Keep.source(), &id)?.is_some() {
            sum.skipped += 1;
            continue;
        }
        let mut item = Item::new(Section::Memo, n.title.trim());
        let text = n.text_content.as_deref().unwrap_or("").trim_end();
        let blocks = &mut item.body.blocks;
        if !text.is_empty() {
            *blocks = n.text_content_html.as_deref().and_then(|h| keep_formatted(h, text)).unwrap_or_else(|| {
                text.lines().map(|l| Block::Paragraph { content: vec![Span::plain(l)] }).collect()
            });
        }
        for l in n.list_content.iter().flatten() {
            blocks.push(Block::Check { indent: 0, checked: l.is_checked, content: vec![Span::plain(l.text.trim())] });
        }
        for l in n.annotations.iter().filter(|l| web_url(&l.url) && !text.contains(&l.url)) {
            let name = if l.title.trim().is_empty() { l.url.as_str() } else { l.title.trim() };
            blocks.push(Block::Paragraph { content: vec![Span { text: name.to_string(), marks: Marks { link: Some(l.url.clone()), ..Marks::default() } }] });
        }
        for a in &n.attachments {
            let Some((name, bytes)) = keep_file(&files, dir, &a.file_path).and_then(|f| Some((f[dir.len()..].to_string(), src.read(f)?))) else {
                sum.missing += 1;
                continue;
            };
            let blob = vault.put_blob(&bytes)?;
            sum.attachments += 1;
            blocks.push(if matches!(sniff(&bytes).0, "png" | "jpg" | "gif" | "webp") {
                Block::Image { blob, alt: name, width: None }
            } else {
                Block::File { blob, name }
            });
        }
        if item.title.is_empty() && blocks.is_empty() {
            continue; // an empty note, as Keep leaves behind
        }
        item.fields = Fields::Memo { color: n.color.as_deref().and_then(keep_color).map(str::to_string), pinned: n.is_pinned, archived: n.is_archived };
        item.tags = n.labels.iter().map(|l| l.name.trim().to_string()).filter(|l| !l.is_empty()).collect();
        let ms = |t: Option<u64>| t.filter(|t| *t > 0).map(|t| t / 1000);
        set_times(&mut item, ms(n.created_timestamp_usec).or(ms(n.user_edited_timestamp_usec)), ms(n.user_edited_timestamp_usec));
        if vault.put_imported(&mut item, Kind::Keep.source(), &id)? {
            sum.imported += 1;
        } else {
            sum.skipped += 1;
        }
    }
    Ok(sum)
}

// ───────────────────────────── OpenTodo ─────────────────────────────

/// The JSON of a one-file export: the file itself, or the `.json` inside a
/// ZIP (OpenTodo's "export with files"); an age-encrypted file is
/// decrypted first.
fn read_json_export(path: &Path, password: Option<&str>) -> Result<Vec<u8>> {
    let meta = std::fs::metadata(path)?;
    if !meta.is_file() {
        return Err(Error::BadFile("Choose the export file, not a folder.".to_string()));
    }
    if meta.len() > MAX_ENTRY {
        return Err(Error::BadFile("That file is too large to import.".to_string()));
    }
    let mut data = std::fs::read(path)?;
    if data.starts_with(crate::export::AGE_MAGIC) {
        let Some(pw) = password else { return Err(Error::NeedsPassword) };
        data = crate::export::age_decrypt(&data, pw)?;
    }
    let body = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&data);
    if body.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{') {
        return Ok(body.to_vec());
    }
    let limit = unpack_limit(data.len() as u64);
    let mut src = Source::Zip(
        zip::ZipArchive::new(Box::new(std::io::Cursor::new(data)) as Box<dyn ReadSeek>)
            .map_err(|_| Error::BadFile("This isn't an OpenTodo export (not JSON, not a ZIP).".to_string()))?,
        limit,
    );
    let mut names: Vec<String> = src.list().into_iter().filter(|n| n.to_lowercase().ends_with(".json")).collect();
    names.sort_by_key(|n| n.matches('/').count());
    names
        .first()
        .and_then(|n| src.read(n))
        .ok_or_else(|| Error::BadFile("No export (.json) inside this ZIP.".to_string()))
}

#[derive(Deserialize)]
struct OtExport {
    #[serde(default)]
    projects: Vec<OtProject>,
    tasks: Vec<OtTask>,
    #[serde(default)]
    labels: Vec<OtLabel>,
    #[serde(default)]
    reminders: Vec<OtReminder>,
    #[serde(default)]
    comments: Vec<Value>,
    #[serde(default)]
    attachments: Vec<Value>,
    /// Amount check-ins of count habits. Not documented in OpenTodo's API
    /// spec, so read loosely (see `ot_tallies`).
    #[serde(default)]
    habit_tallies: Vec<Value>,
}

#[derive(Deserialize)]
struct OtProject {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    parent_id: Option<String>,
    #[serde(default)]
    archived: Option<bool>,
    #[serde(default)]
    deleted_at: Option<f64>,
}

#[derive(Deserialize)]
struct OtTask {
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    priority: Option<i64>,
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    parent_id: Option<String>,
    #[serde(default)]
    due: Option<OtDue>,
    #[serde(default)]
    deadline: Option<String>,
    #[serde(default)]
    recurrence: Option<String>,
    #[serde(default)]
    labels: Vec<String>,
    #[serde(default)]
    completed_at: Option<f64>,
    #[serde(default)]
    deleted_at: Option<f64>,
    #[serde(default)]
    created_at: Option<f64>,
    #[serde(default)]
    habit: bool,
    #[serde(default)]
    series_id: Option<String>,
    #[serde(default)]
    occurrence_date: Option<String>,
    #[serde(default)]
    skipped: bool,
    #[serde(default)]
    position: Option<f64>,
    // Habit fields (OpenTodo 1.22 openapi.json, Task schema).
    #[serde(default)]
    habit_amount: Option<f64>,
    #[serde(default)]
    habit_unit: Option<String>,
    #[serde(default)]
    habit_step: Option<f64>,
    #[serde(default)]
    habit_target: Option<f64>,
    #[serde(default)]
    habit_period: Option<String>,
    #[serde(default)]
    habit_color: Option<String>,
    #[serde(default)]
    habit_graduated_at: Option<f64>,
    #[serde(default)]
    habit_tiny: Option<String>,
    #[serde(default)]
    habit_anchor: Option<String>,
}

#[derive(Deserialize)]
struct OtDue {
    date: String,
    #[serde(default)]
    time: Option<String>,
}

#[derive(Deserialize)]
struct OtLabel {
    id: String,
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct OtReminder {
    task_id: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    offset_minutes: Option<i64>,
    #[serde(default)]
    deleted_at: Option<f64>,
}

fn plural_note(n: usize, one: &str, many: &str, rest: &str) -> String {
    format!("{n} {} {rest}", if n == 1 { one } else { many })
}

fn opentodo(vault: &mut Vault, data: &[u8]) -> Result<Summary> {
    use crate::tasks::{parse_rule, Due, Status, TaskFields};
    let ex: OtExport = serde_json::from_slice(data)
        .map_err(|e| Error::BadFile(format!("This isn't an OpenTodo export ({e}).")))?;
    let mut sum = Summary::default();

    // Projects → list names; nested projects read "Parent/Child". A
    // top-level project called Inbox is pim's Inbox.
    let projects: HashMap<&str, &OtProject> = ex.projects.iter().map(|p| (p.id.as_str(), p)).collect();
    let list_name = |id: &Option<String>| -> String {
        let mut parts = Vec::new();
        let mut cur = id.as_deref();
        while let Some(p) = cur.and_then(|c| projects.get(c)) {
            parts.push(p.name.trim().replace('/', "∕"));
            cur = p.parent_id.as_deref();
            if parts.len() > 16 {
                break;
            }
        }
        parts.reverse();
        let name = parts.join("/");
        if name.eq_ignore_ascii_case("inbox") { String::new() } else { name }
    };
    let labels: HashMap<&str, &str> = ex.labels.iter().map(|l| (l.id.as_str(), l.name.as_str())).collect();
    let mut reminders: HashMap<&str, Vec<i64>> = HashMap::new();
    let mut other_reminders = 0;
    for r in ex.reminders.iter().filter(|r| r.deleted_at.is_none()) {
        match (r.kind.as_str(), r.offset_minutes) {
            ("relative", Some(m)) => reminders.entry(r.task_id.as_str()).or_default().push(m.abs()),
            _ => other_reminders += 1,
        }
    }

    // Occurrence records (done or skipped dates of a repeating series)
    // become the series' completion history; they're not tasks of their own.
    let is_record = |t: &OtTask| t.series_id.as_deref().is_some_and(|s| s != t.id) && t.occurrence_date.is_some();
    let habit_ids: std::collections::HashSet<&str> = ex.tasks.iter().filter(|t| t.habit && !is_record(t)).map(|t| t.id.as_str()).collect();
    let mut history: HashMap<&str, Vec<u64>> = HashMap::new();
    // Habit series: date → (done, skipped).
    let mut habit_days: HashMap<&str, BTreeMap<String, (bool, bool)>> = HashMap::new();
    let mut records = 0;
    for t in ex.tasks.iter().filter(|t| is_record(t) && t.deleted_at.is_none()) {
        if let (Some(sid), Some(day)) = (t.series_id.as_deref(), t.occurrence_date.as_deref()) {
            if habit_ids.contains(sid) {
                let day = day.get(..10).unwrap_or(day).to_string();
                habit_days.entry(sid).or_default().insert(day, (t.completed_at.is_some() && !t.skipped, t.skipped));
                continue;
            }
        }
        records += 1;
        if let (Some(sid), Some(done), false) = (t.series_id.as_deref(), t.completed_at, t.skipped) {
            history.entry(sid).or_default().push(done as u64);
        }
    }

    // Parents before their subtasks.
    let by_id: HashMap<&str, &OtTask> = ex.tasks.iter().map(|t| (t.id.as_str(), t)).collect();
    let depth = |t: &OtTask| {
        let (mut d, mut cur) = (0, t.parent_id.as_deref());
        while let Some(p) = cur.and_then(|c| by_id.get(c)) {
            d += 1;
            cur = p.parent_id.as_deref();
            if d > 64 {
                break;
            }
        }
        d
    };
    let mut order: Vec<&OtTask> = ex.tasks.iter().filter(|t| !is_record(t)).collect();
    order.sort_by_key(|t| depth(t));

    let mut unread_rules = 0;
    let tallies = ot_tallies(&ex.habit_tallies);
    let tags_of = |t: &OtTask| -> Vec<String> {
        t.labels
            .iter()
            .filter_map(|l| match labels.get(l.as_str()) {
                Some(name) => Some(name.trim().to_string()),
                // a label id we don't know: skip it; a plain name: keep it
                None if l.len() == 36 && l.matches('-').count() == 4 => None,
                None => Some(l.trim().to_string()),
            })
            .filter(|l| !l.is_empty())
            .collect()
    };
    let today = jiff::ZonedDateTime::now().date();
    for t in order {
        if t.deleted_at.is_some() {
            sum.trashed += 1;
            continue;
        }
        if vault.imported_item("opentodo", &t.id)?.is_some() {
            sum.skipped += 1;
            continue;
        }
        if t.habit {
            let (hf, unread) = ot_habit(t, habit_days.get(t.id.as_str()), tallies.get(t.id.as_str()));
            unread_rules += unread as usize;
            let mut item = Item::new(Section::Habit, t.title.trim());
            let mut md = String::new();
            if let Some(tiny) = t.habit_tiny.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                md.push_str(&format!("**Tiny version:** {tiny}\n\n"));
            }
            if let Some(anchor) = t.habit_anchor.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                md.push_str(&format!("**After:** {anchor}\n\n"));
            }
            if unread {
                md.push_str(&format!("**Repeated in OpenTodo:** {}\n\n", t.recurrence.as_deref().unwrap_or("").trim()));
            }
            md.push_str(t.description.trim());
            if !md.trim().is_empty() {
                item.body = html::from_html(&markdown_to_html(&md), &HtmlOptions::default(), None);
            }
            item.tags = tags_of(t);
            item.fields = Fields::Habit(hf);
            let created = t.created_at.map(|c| c as u64);
            set_times(&mut item, created, created);
            if vault.put_imported(&mut item, "opentodo", &t.id)? {
                sum.imported += 1;
                sum.habits += 1;
            } else {
                sum.skipped += 1;
            }
            continue;
        }
        let mut f = TaskFields {
            list: list_name(&t.project_id),
            priority: match t.priority {
                Some(1) => 3,
                Some(2) => 2,
                Some(3) => 1,
                _ => 0,
            },
            order: t.position.unwrap_or(0.0),
            ..Default::default()
        };
        if let Some(pid) = t.parent_id.as_deref() {
            f.parent = vault.imported_item("opentodo", pid)?;
            if let Some(parent) = by_id.get(pid) {
                f.list = list_name(&parent.project_id);
            }
        }
        let valid_date = |d: &str| d.parse::<jiff::civil::Date>().is_ok();
        let valid_time = |s: &str| s.len() == 5 && s.parse::<jiff::civil::Time>().is_ok();
        f.due = match (&t.due, t.deadline.as_deref()) {
            (Some(d), _) if valid_date(&d.date) => {
                Some(Due { date: d.date.clone(), time: d.time.clone().filter(|x| valid_time(x)) })
            }
            (_, Some(dl)) if valid_date(dl) => Some(Due { date: dl.to_string(), time: None }),
            _ => None,
        };
        let mut notes_md = String::new();
        if let (Some(d), Some(dl)) = (&t.due, t.deadline.as_deref()) {
            if d.date != dl {
                notes_md.push_str(&format!("**Deadline:** {dl}\n\n"));
            }
        }
        if let Some(rule) = t.recurrence.as_deref().filter(|r| !r.trim().is_empty()) {
            match parse_rule(rule) {
                Some(r) => {
                    if f.due.is_none() {
                        f.due = Some(Due::on(today));
                    }
                    f.repeat = Some(r);
                }
                None => {
                    unread_rules += 1;
                    notes_md.push_str(&format!("**Repeated in OpenTodo:** {}\n\n", rule.trim()));
                }
            }
        }
        if let Some(h) = history.get(t.id.as_str()) {
            f.history = h.clone();
            f.history.sort_unstable();
        }
        if let Some(done) = t.completed_at {
            f.status = Status::Done;
            f.done_ms = Some(done as u64);
        }
        if f.due.is_some() {
            if let Some(r) = reminders.get(t.id.as_str()) {
                f.reminders = r.clone();
                f.reminders.sort_unstable();
                f.reminders.dedup();
            }
        }
        let mut item = Item::new(Section::Task, t.title.trim());
        notes_md.push_str(t.description.trim());
        if !notes_md.trim().is_empty() {
            item.body = html::from_html(&markdown_to_html(&notes_md), &HtmlOptions::default(), None);
        }
        item.tags = tags_of(t);
        item.fields = Fields::Task(f);
        let created = t.created_at.map(|c| c as u64);
        set_times(&mut item, created, t.completed_at.map(|c| c as u64).or(created));
        if vault.put_imported(&mut item, "opentodo", &t.id)? {
            sum.imported += 1;
        } else {
            sum.skipped += 1;
        }
    }
    // Projects with no tasks still become lists, so the list tree matches
    // OpenTodo's (lists holding tasks show up on their own).
    let have: std::collections::HashSet<String> = vault.task_lists()?.into_iter().map(|(n, _)| n).collect();
    let mut empty: Vec<String> = ex
        .projects
        .iter()
        .filter(|p| p.deleted_at.is_none() && p.archived != Some(true))
        .map(|p| list_name(&Some(p.id.clone())))
        .filter(|n| !n.is_empty() && !have.contains(n))
        .collect();
    empty.sort();
    empty.dedup();
    for name in empty {
        vault.add_task_list(&name)?;
    }
    if unread_rules > 0 {
        sum.notes.push(plural_note(
            unread_rules,
            "repeat rule Tenebrary can't read yet is",
            "repeat rules Tenebrary can't read yet are",
            "kept as text in the task's notes.",
        ));
    }
    if other_reminders > 0 {
        sum.notes.push(plural_note(
            other_reminders,
            "reminder at a fixed time or place was",
            "reminders at a fixed time or place were",
            "left out.",
        ));
    }
    if records > 0 {
        sum.notes.push(plural_note(records, "past occurrence was", "past occurrences were", "kept as repeat history."));
    }
    let (c, a) = (ex.comments.len(), ex.attachments.len());
    if c + a > 0 {
        sum.notes.push(format!(
            "{} and {} not imported.",
            plural_note(c, "comment", "comments", "").trim_end(),
            plural_note(a, "attachment", "attachments", "").trim_end()
        ));
    }
    Ok(sum)
}

/// Anchor background → pim memo color. Patterns have no pim equivalent.
fn anchor_color(bg: &str) -> Option<&'static str> {
    Some(match bg {
        "color_red" => "red",
        "color_orange" => "orange",
        "color_yellow" => "yellow",
        "color_green" => "green",
        "color_teal" => "teal",
        "color_blue" => "blue",
        "color_dark_blue" => "darkblue",
        "color_purple" => "purple",
        "color_pink" => "pink",
        "color_brown" => "brown",
        _ => return None,
    })
}

/// Quill Delta JSON (Anchor's note body) → document. Plain text that isn't
/// JSON is taken as-is, one paragraph per line.
pub fn delta_to_doc(content: &str) -> RichDoc {
    let ops = match serde_json::from_str::<Value>(content) {
        Ok(Value::Object(o)) => o.get("ops").and_then(Value::as_array).cloned().unwrap_or_default(),
        Ok(Value::Array(a)) => a,
        _ => {
            return RichDoc {
                blocks: content.lines().map(|l| Block::Paragraph { content: vec![Span::plain(l)] }).collect(),
            }
        }
    };
    // Split into lines: the attributes on each "\n" describe its line.
    let mut lines: Vec<(Inline, serde_json::Map<String, Value>)> = Vec::new();
    let mut cur: Inline = Vec::new();
    for op in &ops {
        let attrs = op.get("attributes").and_then(Value::as_object).cloned().unwrap_or_default();
        let Some(text) = op.get("insert").and_then(Value::as_str) else { continue }; // embeds
        let mut parts = text.split('\n').peekable();
        while let Some(part) = parts.next() {
            if !part.is_empty() {
                cur.push(Span { text: part.to_string(), marks: delta_marks(&attrs) });
            }
            if parts.peek().is_some() {
                lines.push((merge_spans(std::mem::take(&mut cur)), attrs.clone()));
            }
        }
    }
    if !cur.is_empty() {
        lines.push((merge_spans(cur), Default::default()));
    }

    let mut blocks = Vec::new();
    for (content, attrs) in lines {
        let indent = attrs.get("indent").and_then(Value::as_u64).unwrap_or(0).min(8) as u8;
        if attrs.get("code-block").is_some_and(|v| !v.is_null() && v != &Value::Bool(false)) {
            let text: String = content.iter().map(|s| s.text.as_str()).collect();
            match blocks.last_mut() {
                Some(Block::Code { text: t, .. }) => {
                    t.push('\n');
                    t.push_str(&text);
                }
                _ => blocks.push(Block::Code { language: None, text }),
            }
            continue;
        }
        let block = if let Some(h) = attrs.get("header").and_then(Value::as_u64) {
            Block::Heading { level: h.clamp(1, 6) as u8, content }
        } else {
            match attrs.get("list").and_then(Value::as_str) {
                Some("bullet") => Block::Bullet { indent, content },
                Some("ordered") => Block::Numbered { indent, content },
                Some("checked") => Block::Check { indent, checked: true, content },
                Some("unchecked") => Block::Check { indent, checked: false, content },
                _ if attrs.get("blockquote").is_some_and(|v| v == &Value::Bool(true)) => Block::Quote { content },
                _ => Block::Paragraph { content },
            }
        };
        blocks.push(block);
    }
    while matches!(blocks.last(), Some(Block::Paragraph { content }) if content.is_empty()) {
        blocks.pop();
    }
    RichDoc { blocks }
}

fn delta_marks(a: &serde_json::Map<String, Value>) -> Marks {
    let on = |k: &str| a.get(k).is_some_and(|v| v == &Value::Bool(true));
    let s = |k: &str| a.get(k).and_then(Value::as_str).map(str::to_string);
    let highlight = match a.get("highlight").or_else(|| a.get("background")) {
        Some(Value::String(c)) => Some(match c.as_str() {
            "green" => "#c8f7c5".to_string(),
            "blue" => "#c6e2ff".to_string(),
            "pink" => "#ffd1e6".to_string(),
            "purple" => "#e2d1ff".to_string(),
            c if c.starts_with('#') => c.to_string(),
            _ => "#fff59d".to_string(),
        }),
        Some(Value::Bool(true)) => Some("#fff59d".to_string()),
        _ => None,
    };
    Marks {
        bold: on("bold"),
        italic: on("italic"),
        underline: on("underline"),
        strike: on("strike"),
        code: on("code"),
        link: s("link"),
        color: s("color"),
        highlight,
        font: None,
        size: None,
    }
}

fn merge_spans(spans: Inline) -> Inline {
    let mut out: Inline = Vec::new();
    for s in spans {
        match out.last_mut() {
            Some(l) if l.marks == s.marks => l.text.push_str(&s.text),
            _ => out.push(s),
        }
    }
    out
}

// ───────────────────────────── Notesnook / Markdown / HTML ─────────────────────────────

fn files(vault: &mut Vault, src: &mut Source, kind: Kind) -> Result<Summary> {
    let source = kind.source();
    let mut sum = Summary::default();
    let all = src.list();
    for path in &all {
        let lower = path.to_lowercase();
        let in_bundle = lower.contains(".textbundle/") || lower.contains(".textpack/");
        let is_note = if in_bundle {
            lower.ends_with("/text.markdown") || lower.ends_with("/text.md") || lower.ends_with("/text.txt")
        } else {
            [".md", ".markdown", ".html", ".htm", ".txt"].iter().any(|e| lower.ends_with(e))
        };
        // Skip OS junk and anything inside hidden folders (.obsidian, __MACOSX, …).
        if !is_note || path.split('/').any(|p| p.starts_with('.') || p == "__MACOSX") {
            continue;
        }
        if vault.imported_item(source, path)?.is_some() {
            sum.skipped += 1;
            continue;
        }
        let Some(bytes) = src.read(path) else { continue };
        let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");

        // Where this note lives: the bundle folder for TextBundles.
        let (base_dir, file_stem, folder) = if in_bundle {
            let bundle = &path[..path.rfind('/').unwrap_or(0)];
            let parent = bundle.rfind('/').map(|i| &bundle[..i]).unwrap_or("");
            let stem = bundle.rsplit('/').next().unwrap_or(bundle);
            let stem = stem.rsplit_once('.').map(|(s, _)| s).unwrap_or(stem);
            (bundle.to_string(), stem.to_string(), parent.to_string())
        } else {
            let dir = path.rfind('/').map(|i| &path[..i]).unwrap_or("");
            let name = path.rsplit('/').next().unwrap_or(path);
            let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
            (dir.to_string(), stem.to_string(), dir.to_string())
        };

        let (mut front, body) = split_front_matter(&text);
        // pim's own TextBundles carry the original metadata in info.json.
        let mut pim_fields: Option<Fields> = None;
        if in_bundle {
            if let Some(info) = src.read(&format!("{base_dir}/info.json")) {
                if let Ok(v) = serde_json::from_slice::<Value>(&info) {
                    if let Some(meta) = v.get("org.pim") {
                        let s = |k: &str| meta.get(k).and_then(Value::as_str).map(str::to_string);
                        let ms = |k: &str| meta.get(k).and_then(Value::as_u64);
                        if let Some(t) = s("title") {
                            front.insert("title".into(), t);
                        }
                        if let Some(c) = ms("created_ms") {
                            front.insert("created_ms".into(), c.to_string());
                        }
                        if let Some(u) = ms("updated_ms") {
                            front.insert("updated_ms".into(), u.to_string());
                        }
                        if let Some(tags) = meta.get("tags").and_then(Value::as_array) {
                            let list: Vec<&str> = tags.iter().filter_map(Value::as_str).collect();
                            front.insert("tags".into(), list.join("\n"));
                        }
                        pim_fields = meta.get("fields").and_then(|f| serde_json::from_value(f.clone()).ok());
                    }
                }
            }
        }
        let is_html = lower.ends_with(".html") || lower.ends_with(".htm");
        let html_body = if is_html {
            body.to_string()
        } else if lower.ends_with(".txt") {
            body.lines().map(|l| format!("<p>{}</p>", esc(l))).collect::<String>()
        } else {
            markdown_to_html(body)
        };

        // Pictures on the web stay as links (nothing is downloaded).
        let html_body = remote_images_to_links(&html_body);
        // Bring in pictures that the note references by relative path.
        let mut images: HashMap<String, String> = HashMap::new();
        for src_attr in img_sources(&html_body) {
            if images.contains_key(&src_attr) {
                continue;
            }
            let found = resolve_relative(&base_dir, &src_attr)
                .and_then(|p| src.read(&p))
                .or_else(|| by_file_name(&all, &src_attr).and_then(|p| src.read(&p)));
            match found {
                Some(data) if sniff(&data).1.starts_with("image/") => {
                    let blob = vault.put_blob(&data)?;
                    images.insert(src_attr, blob.0);
                    sum.attachments += 1;
                }
                _ => sum.missing += 1,
            }
        }
        let opts = HtmlOptions { image_sources: Some(&images), ..Default::default() };
        let mut doc = html::from_html(&html_body, &opts, None);
        // Linked non-image files (PDFs, …) next to the note become attachments.
        attach_linked_files(vault, src, &all, &base_dir, &mut doc, &mut sum)?;

        // Title: front matter, else a leading # heading, else the HTML <title>, else the file name.
        let mut title = front.get("title").cloned().unwrap_or_default();
        if title.is_empty() {
            if let Some(Block::Heading { level: 1, content }) = doc.blocks.first() {
                title = content.iter().map(|s| s.text.as_str()).collect::<String>().trim().to_string();
                doc.blocks.remove(0);
            } else if is_html {
                title = html_title(&html_body).unwrap_or_default();
            }
        } else if let Some(Block::Heading { content, .. }) = doc.blocks.first() {
            // Many exporters repeat the title as the first heading.
            if content.iter().map(|s| s.text.as_str()).collect::<String>().trim() == title.trim() {
                doc.blocks.remove(0);
            }
        }
        if title.is_empty() {
            title = file_stem.clone();
        }

        let mut item = Item::new(Section::Note, title.trim());
        item.body = doc;
        let mut tags: BTreeSet<String> = front_list(&front, "tags").into_iter().collect();
        if let Some(nb) = front.get("notebook").filter(|s| !s.is_empty()) {
            tags.insert(nb.clone());
        }
        for nb in front_list(&front, "notebooks") {
            tags.insert(nb);
        }
        item.tags = tags.into_iter().collect();
        item.fields = match pim_fields {
            Some(Fields::Note { folder: kept, notebook, pinned, favorite }) => Fields::Note {
                // pim's own export: keep the saved folder; else where it sat in the export
                folder: if kept.is_empty() { crate::folders::clean(&folder) } else { kept },
                notebook,
                pinned,
                favorite,
            },
            _ => Fields::Note {
                folder: crate::folders::clean(&folder),
                notebook: None,
                pinned: front_bool(&front, "pinned"),
                favorite: front_bool(&front, "favorite") || front_bool(&front, "favourite"),
            },
        };
        let ms_key = |k: &str| front.get(k).and_then(|v| v.parse::<u64>().ok());
        let created = ms_key("created_ms").or_else(|| {
            ["created_at", "created", "date", "dateCreated"].iter().find_map(|k| front.get(*k)).and_then(|s| parse_date(s))
        });
        let updated = ms_key("updated_ms")
            .or_else(|| {
                ["updated_at", "updated", "modified", "dateEdited", "lastmod"]
                    .iter()
                    .find_map(|k| front.get(*k))
                    .and_then(|s| parse_date(s))
            })
            .or_else(|| Some(src.modified_ms(path)).filter(|m| *m > 0));
        set_times(&mut item, created.or(updated), updated.or(created));
        if vault.put_imported(&mut item, source, path)? {
            sum.imported += 1;
        } else {
            sum.skipped += 1;
        }
    }
    if sum.imported + sum.skipped == 0 {
        return Err(Error::BadFile(
            "No notes found (looked for .md, .markdown, .html, .htm and .txt files).".to_string(),
        ));
    }
    Ok(sum)
}

/// Paragraphs that are only a link to a local, non-image file become File
/// blocks with the file's bytes.
fn attach_linked_files(
    vault: &mut Vault,
    src: &mut Source,
    all: &[String],
    base: &str,
    doc: &mut RichDoc,
    sum: &mut Summary,
) -> Result<()> {
    for b in doc.blocks.iter_mut() {
        let Block::Paragraph { content } = b else { continue };
        let solid: Vec<&Span> = content.iter().filter(|s| !s.text.trim().is_empty()).collect();
        let [only] = solid.as_slice() else { continue };
        let Some(href) = only.marks.link.as_deref() else { continue };
        if href.contains("://") || href.starts_with('#') || href.starts_with("mailto:") {
            continue;
        }
        let Some(mut path) = resolve_relative(base, href) else { continue };
        let lower = path.to_lowercase();
        if [".md", ".markdown", ".html", ".htm", ".txt"].iter().any(|e| lower.ends_with(e)) {
            continue; // a link to another note, not an attachment
        }
        let data = match src.read(&path) {
            Some(d) => Some(d),
            None => match by_file_name(all, href) {
                Some(p) => {
                    path = p;
                    src.read(&path)
                }
                None => None,
            },
        };
        if let Some(data) = data {
            let name = path.rsplit('/').next().unwrap_or(&path).to_string();
            let blob = vault.put_blob(&data)?;
            sum.attachments += 1;
            *b = Block::File { blob, name };
        }
    }
    Ok(())
}

/// Some exporters (Notesnook) write attachment paths that don't match the
/// note's folder depth. When a relative path doesn't resolve, find the one
/// file in the export with that name.
fn by_file_name(all: &[String], reference: &str) -> Option<String> {
    let r = percent_decode(reference.split(['#', '?']).next()?.trim().trim_matches(['<', '>']));
    let name = r.rsplit('/').next()?;
    if name.is_empty() || name == "." || name == ".." || r.contains("://") {
        return None;
    }
    let mut hits = all.iter().filter(|p| p.rsplit('/').next() == Some(name));
    let first = hits.next()?;
    if hits.next().is_some() {
        return None; // ambiguous: don't guess
    }
    Some(first.clone())
}

/// `<img src="https://…">` → a link to the picture, so web images aren't lost
/// and nothing is fetched from the internet during import.
fn remote_images_to_links(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(i) = rest.find("<img ") {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(end) = tail.find('>') else {
            out.push_str(tail);
            return out;
        };
        let tag = &tail[..=end];
        let attr = |name: &str| -> Option<String> {
            let k = format!("{name}=\"");
            let a = tag.find(&k)? + k.len();
            let b = tag[a..].find('"')? + a;
            Some(tag[a..b].to_string())
        };
        match attr("src") {
            Some(src) if src.starts_with("http://") || src.starts_with("https://") => {
                let alt = attr("alt").filter(|a| !a.trim().is_empty()).unwrap_or_else(|| "picture".to_string());
                out.push_str(&format!("<a href=\"{src}\">[{alt}]</a>"));
            }
            _ => out.push_str(tag),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

fn markdown_to_html(md: &str) -> String {
    use pulldown_cmark::{html, Options, Parser};
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    opts.insert(Options::ENABLE_FOOTNOTES);
    let mut out = String::new();
    html::push_html(&mut out, Parser::new_ext(&highlight_syntax(md), opts));
    out
}

/// `==text==` (Obsidian/Bear/Anchor highlight) → `<mark>text</mark>`, outside
/// code spans and fenced blocks.
fn highlight_syntax(md: &str) -> String {
    let mut out = String::with_capacity(md.len());
    let mut in_fence = false;
    for line in md.split_inclusive('\n') {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_fence = !in_fence;
        }
        if in_fence || !line.contains("==") {
            out.push_str(line);
            continue;
        }
        let mut in_code = false;
        let mut open = false;
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c == '`' {
                in_code = !in_code;
            }
            if !in_code && c == '=' && chars.get(i + 1) == Some(&'=') {
                let next = chars.get(i + 2).copied();
                let prev = if i > 0 { Some(chars[i - 1]) } else { None };
                if !open && next.is_some_and(|n| !n.is_whitespace() && n != '=') {
                    out.push_str("<mark>");
                    open = true;
                    i += 2;
                    continue;
                }
                if open && prev.is_some_and(|p| !p.is_whitespace()) {
                    out.push_str("</mark>");
                    open = false;
                    i += 2;
                    continue;
                }
            }
            out.push(c);
            i += 1;
        }
    }
    out
}

fn img_sources(html: &str) -> Vec<String> {
    let doc = scraper::Html::parse_fragment(html);
    let sel = scraper::Selector::parse("img[src]").expect("valid selector");
    doc.select(&sel).filter_map(|e| e.value().attr("src").map(str::to_string)).collect()
}

fn html_title(html: &str) -> Option<String> {
    let doc = scraper::Html::parse_document(html);
    let sel = scraper::Selector::parse("title").expect("valid selector");
    doc.select(&sel).next().map(|t| t.text().collect::<String>().trim().to_string()).filter(|t| !t.is_empty())
}

/// `src`/`href` relative to the note's folder → path inside the export.
/// Rejects anything that would leave the export (`..` past the root, absolute
/// paths, URLs) and percent-decodes.
fn resolve_relative(base: &str, reference: &str) -> Option<String> {
    let r = reference.split(['#', '?']).next()?.trim();
    let r = r.trim_start_matches('<').trim_end_matches('>');
    if r.is_empty() || r.contains("://") || r.starts_with('/') || r.starts_with("data:") {
        return None;
    }
    let r = percent_decode(r);
    let mut parts: Vec<&str> = if base.is_empty() { Vec::new() } else { base.split('/').collect() };
    for seg in r.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    Some(parts.join("/"))
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Splits `---\nkey: value\n---\n` front matter from the body. Understands
/// the simple YAML exporters write: `key: value`, `key: [a, b]`, and
/// `key:` followed by `  - item` lines. Lists are stored newline-joined.
fn split_front_matter(text: &str) -> (HashMap<String, String>, &str) {
    let mut map = HashMap::new();
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = t.strip_prefix("---\n") else { return (map, t) };
    let Some(end) = rest.find("\n---\n").map(|i| (i, i + 5)).or_else(|| {
        rest.strip_suffix("\n---").map(|r| (r.len(), rest.len()))
    }) else {
        return (map, t);
    };
    let (yaml, body) = (&rest[..end.0], &rest[end.1..]);
    let mut current_list: Option<String> = None;
    for line in yaml.lines() {
        if let Some(item) = line.trim_start().strip_prefix("- ") {
            if let Some(k) = &current_list {
                let e: &mut String = map.entry(k.clone()).or_default();
                if !e.is_empty() {
                    e.push('\n');
                }
                e.push_str(unquote(item.trim()));
            }
            continue;
        }
        let Some((k, v)) = line.split_once(':') else { continue };
        if line.starts_with([' ', '\t']) {
            continue;
        }
        let (k, v) = (k.trim().to_string(), v.trim());
        if v.is_empty() {
            current_list = Some(k);
            continue;
        }
        current_list = None;
        let value = if let Some(inner) = v.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
            inner.split(',').map(|x| unquote(x.trim()).to_string()).filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n")
        } else {
            unquote(v).to_string()
        };
        map.insert(k, value);
    }
    (map, body)
}

fn unquote(s: &str) -> &str {
    s.strip_prefix('"')
        .and_then(|x| x.strip_suffix('"'))
        .or_else(|| s.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))
        .unwrap_or(s)
}

fn front_list(front: &HashMap<String, String>, key: &str) -> Vec<String> {
    front
        .get(key)
        .map(|v| {
            // one per line (YAML list) or "a, b" in one value (Notesnook)
            v.lines()
                .flat_map(|l| l.split(','))
                .map(|t| unquote(t.trim()).trim().trim_start_matches('#').to_string())
                .filter(|t| !t.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn front_bool(front: &HashMap<String, String>, key: &str) -> bool {
    front.get(key).is_some_and(|v| v.eq_ignore_ascii_case("true") || v == "yes" || v == "1")
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

// ───────────────────────────── pim backup ─────────────────────────────

#[derive(Deserialize)]
struct BackupFile {
    format: String,
    items: Vec<Item>,
}

fn backup(vault: &mut Vault, src: &mut Source) -> Result<Summary> {
    let data = src
        .read("pim-export.json")
        .ok_or_else(|| Error::BadFile("This isn't a Tenebrary backup (no pim-export.json inside).".to_string()))?;
    let file: BackupFile = serde_json::from_slice(&data)?;
    if file.format != crate::export::BACKUP_FORMAT {
        return Err(Error::BadFile(format!("Unexpected Tenebrary backup format \"{}\".", file.format)));
    }
    let mut sum = Summary::default();
    let mut in_trash = 0;
    for mut item in file.items {
        let original = item.id.to_string();
        // already here (same vault, or restored before)
        let here = vault.imported_item("pim-backup", &original)?.unwrap_or(item.id);
        if let Ok(old) = vault.get(here) {
            sum.skipped += 1;
            in_trash += usize::from(old.deleted);
            continue;
        }
        for b in &item.body.blocks {
            if let Block::Image { blob, .. } | Block::File { blob, .. } = b {
                if vault.get_blob(blob).is_ok() {
                    continue;
                }
                match src.read(&format!("attachments/{}", blob.0)) {
                    Some(bytes) => {
                        // put_blob checks nothing about the name; verify the hash here.
                        let stored: BlobRef = vault.put_blob(&bytes)?;
                        if stored != *blob {
                            sum.missing += 1;
                        } else {
                            sum.attachments += 1;
                        }
                    }
                    None => sum.missing += 1,
                }
            }
        }
        item.deleted = false;
        if vault.put_imported(&mut item, "pim-backup", &original)? {
            sum.imported += 1;
        }
    }
    if in_trash > 0 {
        sum.notes.push(format!("{in_trash} of them {} in the trash: restore {} there.", if in_trash == 1 { "is" } else { "are" }, if in_trash == 1 { "it" } else { "them" }));
    }
    Ok(sum)
}

// ───────────────────────────── time ─────────────────────────────

/// OpenTodo habit tallies → series id → date → summed amount. The row
/// shape isn't documented, so accept the likely names for each field.
fn ot_tallies(rows: &[Value]) -> HashMap<String, BTreeMap<String, f64>> {
    let pick_str = |v: &Value, keys: &[&str]| keys.iter().find_map(|k| v.get(*k).and_then(Value::as_str).map(str::to_string));
    let mut out: HashMap<String, BTreeMap<String, f64>> = HashMap::new();
    for r in rows {
        if r.get("deleted_at").is_some_and(|d| !d.is_null()) {
            continue;
        }
        let (Some(id), Some(day)) = (
            pick_str(r, &["series_id", "task_id", "habit_id"]),
            pick_str(r, &["date", "day", "occurrence_date"]),
        ) else {
            continue;
        };
        let amount = ["amount", "value", "count"].iter().find_map(|k| r.get(*k).and_then(Value::as_f64)).unwrap_or(0.0);
        let day = day.get(..10).unwrap_or(&day).to_string();
        *out.entry(id).or_default().entry(day).or_default() += amount;
    }
    out
}

/// An OpenTodo habit series → pim habit fields; true if its repeat rule
/// couldn't be read (it then runs daily and the rule goes in the notes).
fn ot_habit(t: &OtTask, days: Option<&BTreeMap<String, (bool, bool)>>, tallies: Option<&BTreeMap<String, f64>>) -> (HabitFields, bool) {
    use crate::habits::{Goal, Schedule};
    let mut h = HabitFields::default();
    let amount = t.habit_amount.unwrap_or(0.0);
    if amount > 0.0 {
        let unit = t.habit_unit.as_deref().unwrap_or("").trim().to_string();
        h.goal = if unit.to_lowercase().starts_with("min") { Goal::Minutes } else { Goal::Count };
        h.unit = if h.goal == Goal::Minutes { String::new() } else { unit };
        h.target = amount;
        h.step = t.habit_step.filter(|s| *s > 0.0).unwrap_or(1.0);
    }
    let times = t.habit_target.unwrap_or(0.0).clamp(0.0, 31.0) as u32;
    let rule = t.recurrence.as_deref().map(str::trim).filter(|r| !r.is_empty());
    let mut unread = false;
    h.schedule = match (times, t.habit_period.as_deref().unwrap_or("").trim()) {
        (1.., "week") => Schedule::PerWeek { times },
        (1.., "month") => Schedule::PerMonth { times },
        _ => match rule.map(Schedule::from_rule) {
            Some(Some(s)) => s,
            Some(None) => {
                unread = true;
                Schedule::Daily
            }
            None => Schedule::Daily,
        },
    };
    h.archived = t.habit_graduated_at.is_some();
    h.color = t.habit_color.as_deref().map(str::trim).filter(|c| !c.is_empty()).map(str::to_string);
    h.order = t.position.unwrap_or(0.0);
    let target = h.day_target();
    for (day, (done, skipped)) in days.into_iter().flatten() {
        let e = h.log.entry(day.clone()).or_default();
        if *done {
            e.value = target;
        }
        e.skipped = *skipped && !*done;
    }
    for (day, amount) in tallies.into_iter().flatten() {
        if *amount > 0.0 {
            let e = h.log.entry(day.clone()).or_default();
            e.value = *amount;
            e.skipped = false;
        }
    }
    h.log.retain(|_, e| e.value > 0.0 || e.skipped);
    let created = t
        .created_at
        .and_then(|c| jiff::Timestamp::from_millisecond(c as i64).ok())
        .map(|ts| ts.to_zoned_datetime(jiff::tz::TimeZone::system()).date());
    let first_log = h.log.keys().next().and_then(|k| k.parse::<jiff::civil::Date>().ok());
    h.start = match (created, first_log) {
        (Some(c), Some(f)) => Some(c.min(f)),
        (c, f) => c.or(f),
    }
    .map(|d| d.to_string());
    (h, unread)
}

fn set_times(item: &mut Item, created: Option<u64>, updated: Option<u64>) {
    if let Some(c) = created {
        item.created = Hlc { millis: c, counter: 0 };
    }
    if let Some(u) = updated.or(created) {
        item.updated = Hlc { millis: u.max(item.created.millis), counter: 0 };
    }
}

/// ISO-8601, or the local-time form Notesnook writes in front matter:
/// `10-07-2021 08:00 PM` (month first; day first when the first number is
/// over 12), interpreted in this computer's time zone.
pub fn parse_date(s: &str) -> Option<u64> {
    parse_iso(s).or_else(|| parse_local_mdy(s))
}

fn parse_local_mdy(s: &str) -> Option<u64> {
    let s = s.trim();
    let (date, rest) = s.split_once(' ').unwrap_or((s, ""));
    let nums: Vec<u32> = date.split(['-', '/', '.']).map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let [a, b, y] = nums[..] else { return None };
    let (m, d) = if a > 12 { (b, a) } else { (a, b) };
    let day = jiff::civil::Date::new(i16::try_from(y).ok()?, i8::try_from(m).ok()?, i8::try_from(d).ok()?).ok()?;
    let rest = rest.trim().to_ascii_uppercase();
    let time = if rest.is_empty() {
        jiff::civil::Time::midnight()
    } else {
        let (hm, ampm) = match rest.rsplit_once(' ') {
            Some((hm, ap @ ("AM" | "PM"))) => (hm, Some(ap)),
            _ => (rest.as_str(), None),
        };
        let mut parts = hm.split(':').map(|x| x.parse::<u32>().ok());
        let (mut h, mi) = (parts.next()??, parts.next()??);
        let sec = parts.next().flatten().unwrap_or(0);
        match ampm {
            Some("AM") if h == 12 => h = 0,
            Some("PM") if h < 12 => h += 12,
            _ => {}
        }
        jiff::civil::Time::new(i8::try_from(h).ok()?, i8::try_from(mi).ok()?, i8::try_from(sec).ok()?, 0).ok()?
    };
    // DST gaps/overlaps resolve the usual way (earlier offset, gap shifted).
    let zoned = day.to_datetime(time).to_zoned_datetime(jiff::tz::TimeZone::system()).ok()?;
    u64::try_from(zoned.timestamp().as_millisecond()).ok()
}

/// ISO-8601 / RFC 3339 date or date-time → Unix milliseconds (UTC).
/// Accepts `2026-11-01`, `2026-11-01T12:34:56Z`, `2026-11-01 12:34:56.789+02:00`.
pub fn parse_iso(s: &str) -> Option<u64> {
    let s = s.trim();
    let num = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    if s.as_bytes().get(4) != Some(&b'-') || !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    let mut ms = civil_to_ms(y, mo, d);
    if s.len() >= 16 && matches!(s.as_bytes()[10], b'T' | b't' | b' ') {
        let (h, mi) = (num(11, 13)?, num(14, 16)?);
        let sec = num(17, 19).unwrap_or(0);
        ms += ((h * 3600 + mi * 60 + sec) * 1000) as u64;
        let mut rest = s.get(19..).unwrap_or("");
        if let Some(frac) = rest.strip_prefix('.') {
            let digits: String = frac.chars().take_while(char::is_ascii_digit).collect();
            let frac_ms = format!("{digits:0<3}")[..3].parse::<u64>().unwrap_or(0);
            ms += frac_ms;
            rest = &frac[digits.len()..];
        }
        if let Some(sign @ ('+' | '-')) = rest.chars().next() {
            let off = rest[1..].replace(':', "");
            let oh = off.get(0..2).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
            let om = off.get(2..4).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
            let delta = (oh * 3600 + om * 60) * 1000;
            ms = if sign == '+' { ms.checked_sub(delta as u64)? } else { ms + delta as u64 };
        }
    }
    Some(ms)
}

/// Days-from-civil (proleptic Gregorian) → Unix ms at midnight UTC.
fn civil_to_ms(y: i64, m: i64, d: i64) -> u64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    (days.max(0) as u64) * 86_400_000
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::KdfParams;
    use crate::export::{self, Format};
    use std::io::Write;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\0\0\0\rIDATx\x9cc\xf8\xcf\xc0\xf0\x1f\0\x05\0\x01\xff\x89\x99=\x1d\0\0\0\0IEND\xaeB`\x82";

    fn vault(name: &str) -> (PathBuf, Vault) {
        let dir = std::env::temp_dir().join(format!("pim-import-{name}-{}", uuid::Uuid::now_v7()));
        let v = Vault::create_with_kdf(dir.join("vault"), "test-password", KdfParams::insecure_for_tests()).unwrap();
        (dir, v)
    }

    fn make_zip(path: &Path, files: &[(&str, &[u8])]) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, data) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();
    }

    fn text(i: &Inline) -> String {
        i.iter().map(|s| s.text.as_str()).collect()
    }

    #[test]
    fn keep_takeout() {
        let (dir, mut v) = vault("keep");
        let note = |x: Value| {
            let mut n = serde_json::json!({ "color": "DEFAULT", "isTrashed": false, "isPinned": false, "isArchived": false, "title": "",
                "userEditedTimestampUsec": 1_700_000_500_000_000u64, "createdTimestampUsec": 1_700_000_000_000_000u64 });
            n.as_object_mut().unwrap().extend(x.as_object().unwrap().clone());
            n.to_string().into_bytes()
        };
        let trip = note(serde_json::json!({
            "title": "Trip ", "color": "CERULEAN", "isPinned": true, "labels": [{ "name": "Travel" }, { "name": "2027" }],
            "textContent": "Bring the tent\n\nsee https://example.com/a",
            "textContentHtml": "<p dir=\"ltr\" style=\"line-height:1.38;\"><span style=\"font-size:7.2pt;color:#000000;font-weight:400;\">Bring the </span><span style=\"font-weight:700;color:#ff0000\">tent</span></p><br /><p dir=\"ltr\"><span>see https://example.com/a</span></p>",
            "annotations": [{ "source": "WEBLINK", "title": "A", "url": "https://example.com/a" }, { "title": "Map", "url": "https://example.com/map" }, { "title": "bad", "url": "pim://memo/1" }],
            "attachments": [{ "filePath": "photo.1.jpeg", "mimetype": "image/jpeg" }, { "filePath": "voice.3gp", "mimetype": "audio/3gp" }, { "filePath": "gone.png" }, { "filePath": "../../secret.txt" }]
        }));
        let list = note(serde_json::json!({ "title": "Groceries", "isArchived": true, "createdTimestampUsec": 1_600_000_000_000_000u64,
            "listContent": [{ "text": "Milk", "isChecked": true }, { "text": "Eggs", "isChecked": false }] }));
        let odd = note(serde_json::json!({ "textContent": "<b>not markup</b>", "textContentHtml": "<p>something else</p>", "createdTimestampUsec": 5_000_000u64 }));
        let twin = |t: &str| note(serde_json::json!({ "title": t, "createdTimestampUsec": 9_000_000u64 }));
        let old = br#"{"isTrashed":false,"title":"Old export","textContent":"x","userEditedTimestampUsec":1500000000000000}"#;
        let files: Vec<(&str, Vec<u8>)> = vec![
            ("Takeout/Keep/Trip.json", trip),
            ("Takeout/Keep/Trip.html", b"<html></html>".to_vec()),
            ("Takeout/Keep/photo.1.jpg", PNG.to_vec()),
            ("Takeout/Keep/voice.3gp", b"sound".to_vec()),
            ("Takeout/Keep/Groceries.json", list),
            ("Takeout/Keep/odd.json", odd),
            ("Takeout/Keep/one.json", twin("one")),
            ("Takeout/Keep/two.json", twin("two")),
            ("Takeout/Keep/old.json", old.to_vec()),
            ("Takeout/Keep/trash.json", note(serde_json::json!({ "title": "gone", "isTrashed": true, "createdTimestampUsec": 7u64 }))),
            ("Takeout/Keep/empty.json", note(serde_json::json!({ "createdTimestampUsec": 8u64 }))),
            ("Takeout/Keep/Labels.txt", b"Travel".to_vec()),
            ("Takeout/Other/settings.json", b"{\"a\":1}".to_vec()),
            ("Takeout/Keep/broken.json", b"{".to_vec()),
        ];
        let zip = dir.join("takeout.zip");
        make_zip(&zip, &files.iter().map(|(n, d)| (*n, d.as_slice())).collect::<Vec<_>>());
        let s = import(&mut v, Kind::Keep, &zip).unwrap();
        assert_eq!((s.imported, s.trashed, s.attachments, s.missing, s.skipped), (6, 1, 2, 2, 0));
        let all = v.list(Section::Memo, true).unwrap();
        let get = |t: &str| all.iter().find(|i| i.title == t).unwrap();
        let t = get("Trip");
        assert!(matches!(&t.fields, Fields::Memo { color: Some(c), pinned: true, archived: false } if c == "darkblue"));
        assert_eq!(t.tags, ["Travel", "2027"]);
        assert_eq!((t.created.millis, t.updated.millis), (1_700_000_000_000, 1_700_000_500_000));
        let bold: Vec<&Span> = t.body.blocks.iter().filter_map(|b| match b { Block::Paragraph { content } => Some(content), _ => None }).flatten().filter(|s| s.marks.bold).collect();
        assert!(bold.len() == 1 && bold[0].text == "tent" && bold[0].marks.color.is_none());
        assert_eq!(t.body.link_targets(), ["https://example.com/map"]);
        assert!(t.body.blocks.iter().any(|b| matches!(b, Block::Image { alt, .. } if alt == "photo.1.jpg")));
        assert!(t.body.blocks.iter().any(|b| matches!(b, Block::File { name, .. } if name == "voice.3gp")));
        let g = get("Groceries");
        assert!(matches!(g.fields, Fields::Memo { archived: true, .. }));
        assert!(matches!(&g.body.blocks[..], [Block::Check { checked: true, content, .. }, Block::Check { checked: false, .. }] if text(content) == "Milk"));
        assert!(get("").body.plain_text().contains("<b>not markup</b>"));
        assert_eq!(get("Old export").created.millis, 1_500_000_000_000);
        // Again, and from the unpacked folder.
        let s = import(&mut v, Kind::Keep, &zip).unwrap();
        assert_eq!((s.imported, s.skipped), (0, 6));
        for (n, d) in &files {
            let p = dir.join("out").join(n);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, d).unwrap();
        }
        let s = import(&mut v, Kind::Keep, &dir.join("out")).unwrap();
        assert_eq!((s.imported, s.skipped), (0, 6));
        let other = dir.join("other.zip");
        make_zip(&other, &[("a.json", b"{}")]);
        assert!(import(&mut v, Kind::Keep, &other).unwrap_err().to_string().contains("takeout.google.com"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    // Field names and value shapes as written by Anchor's export-manifest.util.js.
    fn anchor_manifest() -> String {
        serde_json::json!({
            "format": "anchor-export", "version": 1, "exportedAt": "2026-12-20T10:00:00.000Z",
            "server": {"version": "0.18.0"}, "user": {"id": "u1", "email": "x@example.com"},
            "counts": {"notes": 4, "tags": 2, "attachments": 2},
            "tags": [{"id": "t1", "name": "groceries", "color": null}, {"id": "t2", "name": "home", "color": "#f00"}],
            "notes": [
                {
                    "id": "n1", "origin": "owned", "title": "Shopping",
                    "content": serde_json::json!({"ops": [
                        {"insert": "Weekly list"}, {"insert": "\n", "attributes": {"header": 2}},
                        {"insert": "Milk"}, {"insert": "\n", "attributes": {"list": "unchecked"}},
                        {"insert": "Eggs"}, {"insert": "\n", "attributes": {"list": "checked"}},
                        {"insert": "Large"}, {"insert": "\n", "attributes": {"list": "unchecked", "indent": 1}},
                        {"insert": "plain "}, {"insert": "bold", "attributes": {"bold": true}},
                        {"insert": " "}, {"insert": "hl", "attributes": {"highlight": "green"}},
                        {"insert": " "}, {"insert": "site", "attributes": {"link": "https://example.com"}},
                        {"insert": "\n"},
                        {"insert": "let x = 1;"}, {"insert": "\n", "attributes": {"code-block": true}},
                        {"insert": "x += 1;"}, {"insert": "\n", "attributes": {"code-block": true}},
                        {"insert": "wise words"}, {"insert": "\n", "attributes": {"blockquote": true}}
                    ]}).to_string(),
                    "state": "active", "isArchived": false, "isPinned": true, "background": "color_yellow",
                    "tagIds": ["t1", "t2"], "createdAt": "2026-11-01T08:30:00.000Z", "updatedAt": "2026-11-02T09:00:00.000Z",
                    "attachments": [
                        {"id": "a2", "type": "audio", "originalFilename": "memo.m4a", "mimeType": "audio/mp4",
                         "fileSize": 5, "position": 1, "archivePath": "attachments/n1/a2.m4a"},
                        {"id": "a1", "type": "image", "originalFilename": "receipt.png", "mimeType": "image/png",
                         "fileSize": 70, "position": 0, "archivePath": "attachments/n1/a1.png"}
                    ],
                    "reminder": {"remindAt": "2026-11-05T09:00:00.000Z", "recurrence": null}
                },
                {"id": "n2", "origin": "owned", "title": "Old idea", "content": null, "state": "active",
                 "isArchived": true, "isPinned": false, "background": "pattern_dots", "tagIds": [],
                 "createdAt": "2025-01-01T00:00:00.000Z", "updatedAt": "2025-01-01T00:00:00.000Z", "attachments": []},
                {"id": "n3", "origin": "owned", "title": "Deleted", "content": null, "state": "trashed",
                 "isArchived": false, "isPinned": false, "background": null, "tagIds": [],
                 "createdAt": "2025-01-01T00:00:00.000Z", "updatedAt": "2025-01-01T00:00:00.000Z", "attachments": []},
                {"id": "n4", "origin": "shared", "title": "From a friend", "content": "just text\nsecond line",
                 "state": "active", "isArchived": false, "isPinned": false, "background": "color_dark_blue", "tagIds": [],
                 "createdAt": "2026-06-01T00:00:00.000Z", "updatedAt": "2026-06-01T00:00:00.000Z",
                 "attachments": [{"id": "a3", "type": "image", "originalFilename": "gone.png", "mimeType": "image/png",
                                  "fileSize": 1, "position": 0, "archivePath": "attachments/n4/a3.png"}]}
            ],
            "warnings": []
        })
        .to_string()
    }

    #[test]
    fn a_zip_unpacks_only_so_much() {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for n in ["a", "b"] {
            w.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut w, &[0; 1000]).unwrap();
        }
        let z = zip::ZipArchive::new(Box::new(w.finish().unwrap()) as Box<dyn ReadSeek>).unwrap();
        let mut src = Source::Zip(z, 1500);
        assert_eq!(src.read("a").map(|d| d.len()), Some(1000));
        assert!(src.read("b").is_none());
        assert_eq!((unpack_limit(10), unpack_limit(1 << 30)), (MAX_UNPACKED, 100 << 30));
    }

    #[test]
    fn anchor_export() {
        let (dir, mut v) = vault("anchor");
        let zip = dir.join("anchor-export-2026-12-20.zip");
        let manifest = anchor_manifest();
        make_zip(&zip, &[("manifest.json", manifest.as_bytes()), ("attachments/n1/a1.png", PNG), ("attachments/n1/a2.m4a", b"audio")]);

        let s = import(&mut v, Kind::Anchor, &zip).unwrap();
        assert_eq!((s.imported, s.skipped, s.trashed, s.attachments, s.missing), (3, 0, 1, 2, 1), "{s:?}");
        assert_eq!(s.notes.len(), 1, "reminder note: {s:?}");

        let memos = v.list(Section::Memo, false).unwrap();
        let shop = memos.iter().find(|m| m.title == "Shopping").unwrap();
        assert_eq!(shop.fields, Fields::Memo { color: Some("yellow".into()), pinned: true, archived: false });
        assert_eq!(shop.tags, vec!["groceries", "home"]);
        assert_eq!(shop.created.millis, parse_iso("2026-11-01T08:30:00Z").unwrap());
        assert_eq!(shop.updated.millis, parse_iso("2026-11-02T09:00:00Z").unwrap());
        let b = &shop.body.blocks;
        assert!(matches!(&b[0], Block::Heading { level: 2, content } if text(content) == "Weekly list"));
        assert!(matches!(&b[1], Block::Check { indent: 0, checked: false, content } if text(content) == "Milk"));
        assert!(matches!(&b[2], Block::Check { checked: true, .. }));
        assert!(matches!(&b[3], Block::Check { indent: 1, checked: false, .. }));
        let Block::Paragraph { content } = &b[4] else { panic!("{:?}", b[4]) };
        assert!(content.iter().any(|s| s.text == "bold" && s.marks.bold));
        assert!(content.iter().any(|s| s.text == "hl" && s.marks.highlight.as_deref() == Some("#c8f7c5")));
        assert!(content.iter().any(|s| s.text == "site" && s.marks.link.as_deref() == Some("https://example.com")));
        assert!(matches!(&b[5], Block::Code { text, .. } if text == "let x = 1;\nx += 1;"));
        assert!(matches!(&b[6], Block::Quote { content } if text(content) == "wise words"));
        // attachments in position order: image first, then the audio file
        assert!(matches!(&b[7], Block::Image { alt, .. } if alt == "receipt.png"));
        assert!(matches!(&b[8], Block::File { name, .. } if name == "memo.m4a"));
        if let Block::Image { blob, .. } = &b[7] {
            assert_eq!(v.get_blob(blob).unwrap(), PNG);
        }

        let old = memos.iter().find(|m| m.title == "Old idea").unwrap();
        assert_eq!(old.fields, Fields::Memo { color: None, pinned: false, archived: true });
        let shared = memos.iter().find(|m| m.title == "From a friend").unwrap();
        assert_eq!(shared.tags, vec!["shared"]);
        assert!(matches!(&shared.fields, Fields::Memo { color: Some(c), .. } if c == "darkblue"));
        assert_eq!(shared.body.blocks.len(), 2); // plain-text content, missing picture left out

        // Importing again adds nothing.
        let again = import(&mut v, Kind::Anchor, &zip).unwrap();
        assert_eq!((again.imported, again.skipped), (0, 3));
        assert_eq!(v.list(Section::Memo, false).unwrap().len(), 3);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn markdown_and_notesnook_files() {
        let (dir, mut v) = vault("md");
        let zip = dir.join("notesnook-export.zip");
        let plan = "---\ntitle: \"Project plan\"\ncreated_at: 2026-10-01T12:00:00+02:00\nupdated_at: 2026-10-03T08:00:00Z\npinned: true\nfavorite: false\ntags:\n  - work\n  - \"q4\"\n---\n\n# Project plan\n\nSome ==important== text and **bold**.\n\n- [ ] open task\n- [x] done task\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n```rust\nfn main() {}\n```\n\n![diagram](attachments/pic%20one.png)\n\n![evil](../../etc/passwd)\n\n[spec.pdf](attachments/spec.pdf)\n";
        let tiptap = r#"<!doctype html><html><head><title>Checklist page</title></head><body>
<ul data-type="taskList"><li data-type="taskItem" data-checked="true"><label><input type="checkbox" checked></label><div><p>Wash car</p></div></li>
<li data-type="taskItem" data-checked="false"><label><input type="checkbox"></label><div><p>Buy wax</p></div></li></ul>
<p>Note with <mark>marker</mark>.</p></body></html>"#;
        make_zip(
            &zip,
            &[
                ("Work/Project plan.md", plan.as_bytes()),
                ("Work/attachments/pic one.png", PNG),
                ("Work/attachments/spec.pdf", b"%PDF-1.4 spec"),
                ("Home/Car.html", tiptap.as_bytes()),
                ("Loose thoughts.txt", b"line one\nline two"),
                (".obsidian/workspace.md", b"# not a note"),
                ("__MACOSX/Work/._Project plan.md", b"junk"),
            ],
        );
        let s = import(&mut v, Kind::Notesnook, &zip).unwrap();
        assert_eq!((s.imported, s.attachments, s.missing), (3, 2, 1), "{s:?}");

        let notes = v.list(Section::Note, false).unwrap();
        let plan = notes.iter().find(|n| n.title == "Project plan").unwrap();
        assert_eq!(plan.tags, vec!["q4", "work"]);
        assert_eq!(plan.fields, Fields::Note { folder: "Work".into(), notebook: None, pinned: true, favorite: false });
        assert_eq!(plan.created.millis, parse_iso("2026-10-01T10:00:00Z").unwrap());
        assert_eq!(plan.updated.millis, parse_iso("2026-10-03T08:00:00Z").unwrap());
        let b = &plan.body.blocks;
        assert!(!matches!(&b[0], Block::Heading { .. }), "duplicate title heading removed: {b:?}");
        let Block::Paragraph { content } = &b[0] else { panic!("{b:?}") };
        assert!(content.iter().any(|s| s.text == "important" && s.marks.highlight.is_some()));
        assert!(b.iter().any(|x| matches!(x, Block::Check { checked: false, content, .. } if text(content) == "open task")));
        assert!(b.iter().any(|x| matches!(x, Block::Check { checked: true, content, .. } if text(content) == "done task")));
        assert!(b.iter().any(|x| matches!(x, Block::Table { header_row: true, .. })));
        assert!(b.iter().any(|x| matches!(x, Block::Code { language: Some(l), text } if l == "rust" && text == "fn main() {}")));
        assert!(b.iter().any(|x| matches!(x, Block::Image { alt, .. } if alt == "diagram")));
        assert!(b.iter().any(|x| matches!(x, Block::File { name, .. } if name == "spec.pdf")));
        assert!(!b.iter().any(|x| matches!(x, Block::Image { alt, .. } if alt == "evil")));

        let car = notes.iter().find(|n| n.title == "Checklist page").unwrap();
        assert!(car.tags.is_empty());
        assert!(matches!(&car.fields, Fields::Note { folder, .. } if folder == "Home"));
        assert!(matches!(&car.body.blocks[0], Block::Check { checked: true, content, .. } if text(content) == "Wash car"));
        assert!(matches!(&car.body.blocks[1], Block::Check { checked: false, content, .. } if text(content) == "Buy wax"));

        let loose = notes.iter().find(|n| n.title == "Loose thoughts").unwrap();
        assert_eq!(loose.body.blocks.len(), 2);

        assert_eq!(import(&mut v, Kind::Notesnook, &zip).unwrap().skipped, 3);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn folder_import_ignores_symlinks_and_escapes() {
        let (dir, mut v) = vault("folder");
        let root = dir.join("notes");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/a.md"), "# A\n\n![x](../../secret.png)\n").unwrap();
        std::fs::write(dir.join("secret.png"), PNG).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("secret.png"), root.join("link.png")).unwrap();
        std::fs::write(root.join("b.md"), "![y](link.png)\n").unwrap();
        let s = import(&mut v, Kind::Markdown, &root).unwrap();
        assert_eq!((s.imported, s.attachments, s.missing), (2, 0, 2), "{s:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn sample_vault_items(v: &mut Vault) -> Item {
        let img = v.put_blob(PNG).unwrap();
        let mut target = Item::new(Section::Note, "Target");
        v.put(&mut target).unwrap();
        let mut n = Item::new(Section::Note, "Rich");
        n.tags = vec!["t".into()];
        n.fields = Fields::Note { folder: "Trips/2026".into(), notebook: None, pinned: true, favorite: true };
        n.body = RichDoc {
            blocks: vec![
                Block::Heading { level: 2, content: vec![Span::plain("Head")] },
                Block::Paragraph {
                    content: vec![
                        Span::plain("see "),
                        Span { text: "target".into(), marks: Marks { link: Some(target.link().to_string()), ..Default::default() } },
                    ],
                },
                Block::Check { indent: 0, checked: true, content: vec![Span::plain("done")] },
                Block::Image { blob: img, alt: "pic".into(), width: None },
            ],
        };
        v.put(&mut n).unwrap();
        n
    }

    #[test]
    fn pim_markdown_export_reimports() {
        let (dir, mut a) = vault("rt-md");
        sample_vault_items(&mut a);
        let zip = dir.join("notes.zip");
        export::export(&a, Some(Section::Note), Format::Markdown, &zip).unwrap();
        let mut b = Vault::create_with_kdf(dir.join("b"), "test-password", KdfParams::insecure_for_tests()).unwrap();
        let s = import(&mut b, Kind::Markdown, &zip).unwrap();
        assert_eq!((s.imported, s.attachments, s.missing), (2, 1, 0), "{s:?}");
        let rich = b.list(Section::Note, false).unwrap().into_iter().find(|n| n.title == "Rich").unwrap();
        let orig = a.list(Section::Note, false).unwrap().into_iter().find(|n| n.title == "Rich").unwrap();
        assert_eq!((rich.created.millis, rich.updated.millis), (orig.created.millis, orig.updated.millis));
        assert_eq!(rich.tags, vec!["t"]);
        assert_eq!(rich.fields, orig.fields);
        assert!(matches!(&rich.body.blocks[0], Block::Heading { level: 2, .. }), "{:?}", rich.body.blocks);
        assert!(rich.body.blocks.iter().any(|x| matches!(x, Block::Check { checked: true, .. })));
        assert!(rich.body.blocks.iter().any(|x| matches!(x, Block::Image { .. })));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn pim_backup_restores_losslessly() {
        let (dir, mut a) = vault("rt-backup");
        let n = sample_vault_items(&mut a);
        let zip = dir.join("backup.zip");
        export::export(&a, None, Format::Backup, &zip).unwrap();
        let mut b = Vault::create_with_kdf(dir.join("b"), "test-password", KdfParams::insecure_for_tests()).unwrap();
        let s = import(&mut b, Kind::Backup, &zip).unwrap();
        assert_eq!((s.imported, s.attachments, s.missing), (2, 1, 0), "{s:?}");
        let restored = b.get(n.id).unwrap();
        assert_eq!(restored.body, n.body);
        assert_eq!(restored.tags, n.tags);
        assert_eq!(b.backlinks(n.body.link_targets()[0].rsplit('/').next().unwrap().parse().unwrap()).unwrap().len(), 1);
        // Same backup again, or into the original vault: nothing duplicated.
        assert_eq!(import(&mut b, Kind::Backup, &zip).unwrap().skipped, 2);
        assert_eq!(import(&mut a, Kind::Backup, &zip).unwrap().skipped, 2);
        // Deleted here since: says where to get it back.
        b.delete(n.id).unwrap();
        let s = import(&mut b, Kind::Backup, &zip).unwrap();
        assert_eq!((s.imported, s.skipped), (0, 2));
        assert_eq!(s.notes, ["1 of them is in the trash: restore it there."]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn notesnook_real_world_quirks() {
        let (dir, mut v) = vault("nn");
        let zip = dir.join("notes.zip");
        // Shapes taken from a real Notesnook "Markdown + Frontmatter" export.
        let note = "---\ntitle: \"Trip\"\ncreated_at: 10-07-2021 08:00 PM\nupdated_at: 12-20-2026 09:05 AM\ntags: \"travel, family\"\n---\n\nText.\n\n![](<./../attachments/26cf6946c93255df-26cf6946c93255df>)\n\n![map](<https://example.com/a.png?x=1&y=2>)\n\n![](<:/8be8b35ade3f4f49a28b936f66151243>)\n";
        let untagged = "---\ntitle: \"Plain\"\ncreated_at: 01-02-2020 12:30 AM\nupdated_at: 01-02-2020 12:30 AM\ntags: \"\"\n---\n\nHi\n";
        make_zip(
            &zip,
            &[
                ("Journal/2026/Trip.md", note.as_bytes()),
                ("Misc/Plain.md", untagged.as_bytes()),
                ("attachments/26cf6946c93255df-26cf6946c93255df", PNG),
            ],
        );
        let s = import(&mut v, Kind::Notesnook, &zip).unwrap();
        assert_eq!((s.imported, s.attachments, s.missing), (2, 1, 1), "{s:?}");
        let notes = v.list(Section::Note, false).unwrap();
        let trip = notes.iter().find(|n| n.title == "Trip").unwrap();
        assert_eq!(trip.tags, vec!["family", "travel"]);
        assert!(matches!(&trip.fields, Fields::Note { folder, .. } if folder == "Journal/2026"));
        assert_eq!(trip.created.millis, parse_local_mdy("10-07-2021 08:00 PM").unwrap());
        assert!(trip.updated.millis > trip.created.millis);
        assert!(trip.body.blocks.iter().any(|b| matches!(b, Block::Image { .. })), "{:?}", trip.body.blocks);
        let web = trip.body.blocks.iter().find_map(|b| match b {
            Block::Paragraph { content } => content.iter().find(|s| s.marks.link.as_deref().is_some_and(|l| l.starts_with("https://"))),
            _ => None,
        });
        assert_eq!(web.unwrap().marks.link.as_deref(), Some("https://example.com/a.png?x=1&y=2"));
        let plain = notes.iter().find(|n| n.title == "Plain").unwrap();
        assert!(plain.tags.is_empty());
        assert!(matches!(&plain.fields, Fields::Note { folder, .. } if folder == "Misc"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn local_dates() {
        let t = |y: i16, m: i8, d: i8, h: i8, mi: i8| {
            jiff::civil::date(y, m, d).at(h, mi, 0, 0).to_zoned_datetime(jiff::tz::TimeZone::system()).unwrap().timestamp().as_millisecond() as u64
        };
        assert_eq!(parse_date("10-07-2021 08:00 PM"), Some(t(2021, 10, 7, 20, 0)));
        assert_eq!(parse_date("12-20-2026 12:05 AM"), Some(t(2026, 12, 20, 0, 5)));
        assert_eq!(parse_date("12-20-2026 12:05 PM"), Some(t(2026, 12, 20, 12, 5)));
        assert_eq!(parse_date("25-12-2026 10:00"), Some(t(2026, 12, 25, 10, 0))); // day first when > 12
        assert_eq!(parse_date("2026-12-20T00:00:00Z"), Some(1_797_724_800_000)); // ISO still wins
        assert_eq!(parse_date("13-13-2026"), None);
    }

    #[test]
    fn iso_dates() {
        assert_eq!(parse_iso("1970-01-01"), Some(0));
        assert_eq!(parse_iso("2026-12-20T00:00:00Z"), Some(1_797_724_800_000));
        assert_eq!(parse_iso("2026-12-20T02:00:00+02:00"), Some(1_797_724_800_000));
        assert_eq!(parse_iso("2026-12-20 00:00:00.250"), Some(1_797_724_800_250));
        assert_eq!(parse_iso("not a date"), None);
        assert_eq!(resolve_relative("a/b", "../c%20d.png"), Some("a/c d.png".into()));
        assert_eq!(resolve_relative("a", "../../x"), None);
        assert_eq!(resolve_relative("a", "https://x/y.png"), None);
    }

    // Field names and shapes as OpenTodo 1.22 documents them (openapi.json).
    fn opentodo_export() -> String {
        serde_json::json!({
            "format": "opentodo-export",
            "exportedAt": "2026-12-20T18:00:00Z",
            "projects": [
                { "id": "p-inbox", "name": "Inbox", "parent_id": null },
                { "id": "p-tech", "name": "Tech", "parent_id": null },
                { "id": "p-comp", "name": "Computer", "parent_id": "p-tech" },
                { "id": "p-study", "name": "Study", "parent_id": "p-tech", "archived": false },
                { "id": "p-old", "name": "Old", "parent_id": null, "archived": true },
                { "id": "p-gone", "name": "Gone", "parent_id": null, "deleted_at": 1766000000000.0 }
            ],
            "labels": [ { "id": "11111111-1111-1111-1111-111111111111", "name": "maintenance" } ],
            "tasks": [
                { "id": "t1", "title": "Homelab updates", "project_id": "p-comp", "priority": 2,
                  "due": { "date": "2027-01-02" }, "recurrence": "every 1st saturday",
                  "labels": ["11111111-1111-1111-1111-111111111111", "22222222-2222-2222-2222-222222222222"],
                  "description": "Run **all** hosts.\n\n- server\n- pi", "created_at": 1765000000000u64, "position": 3 },
                { "id": "t1a", "title": "Reboot pi", "parent_id": "t1", "project_id": "p-comp" },
                { "id": "t1b", "title": "Check logs", "parent_id": "t1a", "completed_at": 1766000000000u64 },
                { "id": "t2", "title": "Buy milk", "project_id": "p-inbox", "priority": 4,
                  "due": { "date": "2026-12-21", "time": "17:30" }, "deadline": "2026-12-22" },
                { "id": "t3", "title": "Odd rule", "recurrence": "every 2 weeks on the moon", "due": { "date": "2026-12-21" } },
                { "id": "t4", "title": "Deleted one", "deleted_at": 1766000000000u64 },
                { "id": "t5", "title": "Stretch", "habit": true, "recurrence": "every monday, thursday",
                  "created_at": 1797422400000u64, "habit_tiny": "One stretch", "habit_color": "#22c55e" },
                { "id": "h5a", "title": "Stretch", "series_id": "t5", "occurrence_date": "2026-12-14", "completed_at": 1765720000000u64, "habit": true },
                { "id": "h5b", "title": "Stretch", "series_id": "t5", "occurrence_date": "2026-12-17", "skipped": true, "habit": true },
                { "id": "t7", "title": "Drink water", "habit": true, "recurrence": "every day", "habit_amount": 8, "habit_unit": "glasses",
                  "habit_step": 1, "habit_graduated_at": null },
                { "id": "t8", "title": "Run", "habit": true, "habit_target": 3, "habit_period": "week", "recurrence": "every day",
                  "habit_graduated_at": 1766000000000u64 },
                { "id": "r1", "title": "Homelab updates", "series_id": "t1", "occurrence_date": "2026-12-05",
                  "completed_at": 1764950000000u64 },
                { "id": "t6", "title": "Only a deadline", "deadline": "2027-02-10", "priority": 1 }
            ],
            "reminders": [
                { "id": "m1", "task_id": "t2", "kind": "relative", "offset_minutes": 30 },
                { "id": "m2", "task_id": "t2", "kind": "absolute", "fire_at": 1766000000000u64 }
            ],
            "comments": [ {} ],
            "attachments": [],
            "habit_tallies": [
                { "id": "x1", "task_id": "t7", "date": "2026-12-20", "amount": 5 },
                { "id": "x2", "task_id": "t7", "date": "2026-12-20", "amount": 3 },
                { "id": "x3", "task_id": "t7", "date": "2026-12-21", "amount": 2 },
                { "id": "x4", "task_id": "t7", "date": "2026-12-19", "amount": 9, "deleted_at": 1766000000000u64 }
            ]
        })
        .to_string()
    }

    #[test]
    fn opentodo_import() {
        use crate::tasks::{Status, TaskFields};
        let (dir, mut v) = vault("opentodo");
        let file = dir.join("opentodo-export.json");
        std::fs::write(&file, opentodo_export()).unwrap();
        let s = import(&mut v, Kind::OpenTodo, &file).unwrap();
        assert_eq!((s.imported, s.habits, s.trashed, s.skipped), (9, 3, 1, 0), "{s:?}");
        let joined = s.notes.join(" | ");
        for want in ["1 repeat rule", "1 reminder at a fixed", "1 past occurrence", "1 comment and 0 attachments"] {
            assert!(joined.contains(want), "{want:?} in {joined:?}");
        }

        let task = |id: &str| -> (Item, TaskFields) {
            let uid = v.imported_item("opentodo", id).unwrap().unwrap();
            let it = v.get(uid).unwrap();
            let Fields::Task(f) = it.fields.clone() else { panic!("not a task") };
            (it, f)
        };
        let lists: Vec<String> = v.task_lists().unwrap().into_iter().map(|(n, _)| n).collect();
        assert!(lists.contains(&"Tech/Study".to_string()), "empty project kept as a list: {lists:?}");
        assert!(lists.contains(&"Tech".to_string()), "parent project kept: {lists:?}");
        assert!(!lists.iter().any(|n| n == "Old" || n == "Gone" || n.eq_ignore_ascii_case("inbox")), "{lists:?}");

        let (it, f) = task("t1");
        assert_eq!(f.list, "Tech/Computer");
        assert_eq!(f.priority, 2);
        assert_eq!(f.repeat.as_ref().unwrap().describe(), "every 1st saturday");
        assert_eq!(f.history, [1764950000000]);
        assert_eq!(it.tags, ["maintenance"]);
        assert!(matches!(&it.body.blocks[0], Block::Paragraph { .. }));
        let notes = crate::html::to_html(&it.body, &Default::default());
        assert!(notes.contains("<li") && notes.contains("font-weight:700;\">all<"), "Markdown notes: {notes}");

        let (_, sub) = task("t1a");
        assert_eq!(sub.parent, v.imported_item("opentodo", "t1").unwrap());
        let (_, subsub) = task("t1b");
        assert_eq!(subsub.parent, v.imported_item("opentodo", "t1a").unwrap());
        assert_eq!(subsub.status, Status::Done);
        assert_eq!(subsub.list, "Tech/Computer", "subtasks follow their parent's list");

        let (it2, milk) = task("t2");
        assert_eq!(milk.list, "", "a project called Inbox is pim's Inbox");
        assert_eq!(milk.priority, 0);
        assert_eq!(milk.due.as_ref().unwrap().time.as_deref(), Some("17:30"));
        assert_eq!(milk.reminders, [30]);
        assert!(crate::html::to_html(&it2.body, &Default::default()).contains("2026-12-22"), "deadline kept in the notes");

        let (it3, odd) = task("t3");
        assert!(odd.repeat.is_none());
        assert!(crate::html::to_html(&it3.body, &Default::default()).contains("every 2 weeks on the moon"));

        let (_, dl) = task("t6");
        assert_eq!(dl.due.as_ref().unwrap().date, "2027-02-10");
        assert_eq!(dl.priority, 3);
        assert!(v.imported_item("opentodo", "r1").unwrap().is_none(), "occurrence records aren't tasks");

        // Habits
        use crate::habits::{Goal, Schedule};
        let habit = |id: &str| -> (Item, HabitFields) {
            let it = v.get(v.imported_item("opentodo", id).unwrap().unwrap()).unwrap();
            let Fields::Habit(h) = it.fields.clone() else { panic!("not a habit: {id}") };
            (it, h)
        };
        let (st_item, st) = habit("t5");
        assert_eq!(st_item.section, Section::Habit);
        assert_eq!(st.schedule, Schedule::Weekdays { days: vec![1, 4] });
        assert_eq!(st.goal, Goal::Check);
        assert_eq!(st.color.as_deref(), Some("#22c55e"));
        assert_eq!(st.log.len(), 2);
        assert!(st.log["2026-12-14"].value == 1.0 && st.log["2026-12-17"].skipped);
        assert_eq!(st.start.as_deref(), Some("2026-12-14"), "starts at its first check-in when that's before created");
        assert!(crate::html::to_html(&st_item.body, &Default::default()).contains("One stretch"));
        assert!(v.imported_item("opentodo", "h5a").unwrap().is_none(), "habit records aren't items");
        let (_, water) = habit("t7");
        assert_eq!((water.goal, water.target, water.unit.as_str()), (Goal::Count, 8.0, "glasses"));
        assert_eq!(water.log["2026-12-20"].value, 8.0, "tallies add up");
        assert_eq!(water.log["2026-12-21"].value, 2.0);
        assert!(!water.log.contains_key("2026-12-19"), "deleted tally ignored");
        assert!(!water.archived);
        let (_, run) = habit("t8");
        assert_eq!(run.schedule, Schedule::PerWeek { times: 3 });
        assert!(run.archived, "graduated = archived");

        // again: nothing new; and the ZIP form reads the same
        let again = import(&mut v, Kind::OpenTodo, &file).unwrap();
        assert_eq!((again.imported, again.skipped), (0, 9));
        let zip = dir.join("export.zip");
        make_zip(&zip, &[("export/opentodo-export.json", opentodo_export().as_bytes()), ("files/a.bin", b"x")]);
        assert_eq!(import(&mut v, Kind::OpenTodo, &zip).unwrap().skipped, 9);
        // not an export
        std::fs::write(&file, "{\"hello\": 1}").unwrap();
        assert!(matches!(import(&mut v, Kind::OpenTodo, &file), Err(Error::BadFile(_))));
        let _ = std::fs::remove_dir_all(dir);
    }
}
