//! The data model shared by every app.
//!
//! Phase 0 keeps the rich body as a block list serialized to JSON. Phase 1
//! moves the body into an Automerge rich-text document (see docs/DESIGN.md §3.1);
//! the block types here define what that document can hold.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The separate sections.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Section {
    Note,
    Memo,
    Task,
    Habit,
    Journal,
    /// Important dates.
    Date,
}

impl Section {
    pub const ALL: [Section; 6] =
        [Section::Note, Section::Memo, Section::Task, Section::Habit, Section::Journal, Section::Date];

    pub fn as_str(self) -> &'static str {
        match self {
            Section::Note => "note",
            Section::Memo => "memo",
            Section::Task => "task",
            Section::Habit => "habit",
            Section::Journal => "journal",
            Section::Date => "date",
        }
    }

    /// Plural name for menus and export titles.
    pub fn display_name(self) -> &'static str {
        match self {
            Section::Note => "Notes",
            Section::Memo => "Memos",
            Section::Task => "To-dos",
            Section::Habit => "Habits",
            Section::Journal => "Journal",
            Section::Date => "Important dates",
        }
    }

    pub fn parse(s: &str) -> Option<Section> {
        Section::ALL.into_iter().find(|x| x.as_str() == s)
    }
}

/// Hybrid logical clock: wall-clock milliseconds plus a counter, so ordering
/// stays correct when two edits share a millisecond or a device clock is behind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
pub struct Hlc {
    pub millis: u64,
    pub counter: u32,
}

impl Hlc {
    /// The next timestamp after `self`, given the current wall clock.
    pub fn tick(self, now_millis: u64) -> Hlc {
        if now_millis > self.millis {
            Hlc { millis: now_millis, counter: 0 }
        } else {
            Hlc { millis: self.millis, counter: self.counter + 1 }
        }
    }

    /// Merges a timestamp seen from another device (receive rule).
    pub fn observe(self, remote: Hlc, now_millis: u64) -> Hlc {
        let max = self.max(remote);
        if now_millis > max.millis {
            Hlc { millis: now_millis, counter: 0 }
        } else {
            Hlc { millis: max.millis, counter: max.counter + 1 }
        }
    }

    pub fn now_millis() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

/// Inline formatting applied to a run of text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Marks {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub underline: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub strike: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub code: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// Font size in points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Span {
    pub text: String,
    #[serde(default, skip_serializing_if = "is_default_marks")]
    pub marks: Marks,
}

fn is_default_marks(m: &Marks) -> bool {
    *m == Marks::default()
}

impl Span {
    pub fn plain(text: impl Into<String>) -> Span {
        Span { text: text.into(), marks: Marks::default() }
    }
}

pub type Inline = Vec<Span>;

/// Content-addressed attachment: BLAKE3 of the plaintext, hex.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BlobRef(pub String);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Paragraph { content: Inline },
    Heading { level: u8, content: Inline },
    Bullet { indent: u8, content: Inline },
    Numbered { indent: u8, content: Inline },
    Check { indent: u8, checked: bool, content: Inline },
    Quote { content: Inline },
    Callout { kind: String, content: Inline },
    Code { language: Option<String>, text: String },
    Divider,
    Table { header_row: bool, col_widths: Vec<Option<u32>>, rows: Vec<Vec<Inline>> },
    Image { blob: BlobRef, alt: String, width: Option<u32> },
    File { blob: BlobRef, name: String },
    /// Data + a chart spec; the core renders it to SVG.
    Chart { spec: serde_json::Value },
    Diagram { source: String },
    Math { tex: String },
    /// A card linking to another item, possibly in another section.
    Embed { link: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct RichDoc {
    pub blocks: Vec<Block>,
}

/// Link target of an attached file inside item HTML: this, then its hash.
pub const FILE_SCHEME: &str = "pim-blob:";
/// Shown before a file's name in the desktop editor; never part of the name.
pub const FILE_MARK: &str = "📎 ";

impl RichDoc {
    /// Plain text of the whole document (for search, previews, link scanning).
    pub fn plain_text(&self) -> String {
        fn inline(out: &mut String, i: &Inline) {
            for s in i {
                out.push_str(&s.text);
            }
        }
        let mut out = String::new();
        for b in &self.blocks {
            match b {
                Block::Paragraph { content }
                | Block::Heading { content, .. }
                | Block::Bullet { content, .. }
                | Block::Numbered { content, .. }
                | Block::Check { content, .. }
                | Block::Quote { content }
                | Block::Callout { content, .. } => inline(&mut out, content),
                Block::Code { text, .. } => out.push_str(text),
                Block::Table { rows, .. } => {
                    for row in rows {
                        for cell in row {
                            inline(&mut out, cell);
                            out.push('\t');
                        }
                        out.push('\n');
                    }
                }
                Block::Image { alt, .. } => out.push_str(alt),
                Block::File { name, .. } => out.push_str(name),
                Block::Diagram { source } => out.push_str(source),
                Block::Math { tex } => out.push_str(tex),
                Block::Embed { link } => out.push_str(link),
                Block::Divider | Block::Chart { .. } => {}
            }
            out.push('\n');
        }
        out
    }

    /// Attached files with their names: file blocks, and file links that
    /// ended up inside a list item, a heading or a table cell.
    pub fn files(&self) -> Vec<(BlobRef, String)> {
        let mut out: Vec<(BlobRef, String)> = Vec::new();
        fn inline(out: &mut Vec<(BlobRef, String)>, i: &Inline) {
            let mut before: Option<&str> = None;
            for s in i {
                let hash = s.marks.link.as_deref().and_then(|l| l.strip_prefix(FILE_SCHEME));
                match (hash, out.last_mut()) {
                    // one name, written in two styles
                    (Some(h), Some((_, name))) if before == Some(h) => name.push_str(&s.text),
                    (Some(h), _) => out.push((BlobRef(h.to_string()), s.text.clone())),
                    _ => {}
                }
                before = hash;
            }
        }
        for b in &self.blocks {
            match b {
                Block::File { blob, name } => out.push((blob.clone(), name.clone())),
                Block::Paragraph { content }
                | Block::Heading { content, .. }
                | Block::Bullet { content, .. }
                | Block::Numbered { content, .. }
                | Block::Check { content, .. }
                | Block::Quote { content }
                | Block::Callout { content, .. } => inline(&mut out, content),
                Block::Table { rows, .. } => rows.iter().flatten().for_each(|c| inline(&mut out, c)),
                _ => {}
            }
        }
        for (_, name) in &mut out {
            *name = name.trim_start_matches(FILE_MARK).trim().to_string();
        }
        out
    }

    /// Every link target in the document: mark links and embed blocks.
    pub fn link_targets(&self) -> Vec<&str> {
        fn inline<'a>(out: &mut Vec<&'a str>, i: &'a Inline) {
            out.extend(i.iter().filter_map(|s| s.marks.link.as_deref()));
        }
        let mut out = Vec::new();
        let mut embeds = Vec::new();
        for b in &self.blocks {
            match b {
                Block::Paragraph { content }
                | Block::Heading { content, .. }
                | Block::Bullet { content, .. }
                | Block::Numbered { content, .. }
                | Block::Check { content, .. }
                | Block::Quote { content }
                | Block::Callout { content, .. } => inline(&mut out, content),
                Block::Table { rows, .. } => rows.iter().flatten().for_each(|c| inline(&mut out, c)),
                Block::Embed { link } => embeds.push(link.as_str()),
                _ => {}
            }
        }
        out.extend(embeds);
        out
    }
}

/// Section-specific fields. Phase 0 defines Note and Memo; the rest are
/// filled in by their phases (see docs/DESIGN.md §3.2).
// Task fields are the largest variant (a few hundred bytes with the repeat
// rule); items are loaded a page at a time, so boxing buys nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "section", rename_all = "lowercase")]
pub enum Fields {
    Note {
        /// Folder path, "/"-separated ("Linux/NixOS"); "" = no folder.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        folder: String,
        #[serde(default)]
        notebook: Option<Uuid>,
        #[serde(default)]
        pinned: bool,
        #[serde(default)]
        favorite: bool,
    },
    Memo {
        #[serde(default)]
        color: Option<String>,
        #[serde(default)]
        pinned: bool,
        #[serde(default)]
        archived: bool,
    },
    Task(crate::tasks::TaskFields),
    Habit(crate::habits::HabitFields),
    Journal(crate::journal::JournalFields),
    Date(crate::dates::DateFields),
}

impl Fields {
    pub fn default_for(section: Section) -> Fields {
        match section {
            Section::Note => Fields::Note { folder: String::new(), notebook: None, pinned: false, favorite: false },
            Section::Memo => Fields::Memo { color: None, pinned: false, archived: false },
            Section::Task => Fields::Task(Default::default()),
            Section::Habit => Fields::Habit(Default::default()),
            Section::Journal => Fields::Journal(Default::default()),
            Section::Date => Fields::Date(Default::default()),
        }
    }

    pub fn section(&self) -> Section {
        match self {
            Fields::Note { .. } => Section::Note,
            Fields::Memo { .. } => Section::Memo,
            Fields::Task(_) => Section::Task,
            Fields::Habit(_) => Section::Habit,
            Fields::Journal(_) => Section::Journal,
            Fields::Date(_) => Section::Date,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: Uuid,
    pub section: Section,
    pub title: String,
    pub body: RichDoc,
    pub fields: Fields,
    pub tags: Vec<String>,
    pub created: Hlc,
    pub updated: Hlc,
    pub deleted: bool,
}

impl Item {
    pub fn new(section: Section, title: impl Into<String>) -> Item {
        let now = Hlc::default().tick(Hlc::now_millis());
        Item {
            id: Uuid::now_v7(),
            section,
            title: title.into(),
            body: RichDoc::default(),
            fields: Fields::default_for(section),
            tags: Vec::new(),
            created: now,
            updated: now,
            deleted: false,
        }
    }

    /// The `pim://` link to this item.
    pub fn link(&self) -> String {
        crate::links::Link { section: self.section, id: self.id }.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hlc_monotonic() {
        let a = Hlc { millis: 100, counter: 0 };
        assert_eq!(a.tick(50), Hlc { millis: 100, counter: 1 }); // clock went backwards
        assert_eq!(a.tick(200), Hlc { millis: 200, counter: 0 });
        let remote = Hlc { millis: 300, counter: 4 };
        assert_eq!(a.observe(remote, 250), Hlc { millis: 300, counter: 5 });
        assert!(a.tick(50) > a);
    }

    #[test]
    fn section_roundtrip() {
        for s in Section::ALL {
            assert_eq!(Section::parse(s.as_str()), Some(s));
        }
        assert_eq!(Section::parse("nope"), None);
    }

    #[test]
    fn item_json_roundtrip_and_plain_text() {
        let mut it = Item::new(Section::Note, "Trip");
        it.body.blocks = vec![
            Block::Heading { level: 1, content: vec![Span::plain("Plan")] },
            Block::Paragraph {
                content: vec![
                    Span::plain("see "),
                    Span {
                        text: "packing list".into(),
                        marks: Marks { link: Some("pim://memo/0193".into()), bold: true, ..Default::default() },
                    },
                ],
            },
            Block::Table {
                header_row: true,
                col_widths: vec![None, Some(120)],
                rows: vec![vec![vec![Span::plain("a")], vec![Span::plain("b")]]],
            },
            Block::Embed { link: "pim://task/0194".into() },
        ];
        let j = serde_json::to_string(&it).unwrap();
        let back: Item = serde_json::from_str(&j).unwrap();
        assert_eq!(back, it);
        assert!(it.body.plain_text().contains("see packing list"));
        assert_eq!(it.body.link_targets(), vec!["pim://memo/0193", "pim://task/0194"]);
        assert_eq!(it.fields.section(), Section::Note);
    }
}
