//! Web clips: a page or selection sent by the browser extension becomes a
//! note. Everything in a clip comes from a web page, so nothing in it is
//! trusted: the size and nesting are limited, only text formatting survives,
//! links lead to the web only (never to `pim://` items, attachments or
//! files), and pictures must be real raster pictures sent with the clip.
//! Nothing is ever downloaded here.

use std::collections::HashMap;

use crate::error::{Error, Result};
use crate::export::sniff;
use crate::html::{self, HtmlOptions};
use crate::model::{Block, Fields, Inline, Item, Marks, RichDoc, Section, Span};
use crate::store::Vault;

pub const MAX_HTML: usize = 4 * 1024 * 1024;
/// The HTML reader recurses, so deeper pages are refused.
pub const MAX_DEPTH: usize = 100;
pub const MAX_BLOCKS: usize = 20_000;
pub const MAX_IMAGES: usize = 100;

/// A clip as the extension sent it.
#[derive(Default)]
pub struct Clip {
    /// Made by the extension, so sending a clip twice saves it once.
    pub id: String,
    pub title: String,
    pub url: String,
    pub html: String,
    /// The user's own words, put above the clip.
    pub comment: String,
    pub folder: String,
    pub tags: Vec<String>,
    /// "Dec 24, 2026"
    pub date: String,
    /// `src` in the HTML → the picture's bytes.
    pub images: Vec<(String, Vec<u8>)>,
}

/// A checked clip, ready to be stored.
pub struct Ready {
    id: String,
    item: Item,
    /// Placeholder in `Block::Image` → bytes.
    images: HashMap<String, Vec<u8>>,
}

impl Ready {
    pub fn title(&self) -> &str {
        &self.item.title
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// Bytes this holds, for limiting how much waits in memory.
    pub fn size(&self) -> usize {
        self.images.values().map(Vec::len).sum::<usize>() + 1024 * self.item.body.blocks.len()
    }
}

/// One line of at most `max` characters, without control characters.
fn line(s: &str, max: usize) -> String {
    let clean: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

/// A link a clip may contain.
fn web_link(url: &str) -> bool {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    ["http://", "https://", "mailto:"].iter().any(|p| lower.starts_with(p)) && url.len() <= 4096 && !url.chars().any(|c| c.is_control() || c == ' ')
}

fn clean_inline(content: &mut Inline) {
    for s in content.iter_mut() {
        s.marks = Marks {
            bold: s.marks.bold,
            italic: s.marks.italic,
            underline: s.marks.underline,
            strike: s.marks.strike,
            code: s.marks.code,
            link: s.marks.link.take().filter(|l| web_link(l)),
            // the page's colors and fonts would be unreadable in another theme
            ..Marks::default()
        };
    }
}

/// Refuses markup that is nested too deeply, in one pass and before the real
/// parser sees it (that one takes quadratic time on such input). Strict: the
/// extension closes every element and escapes "<" everywhere else, so
/// comments, declarations and "<" inside a tag are refused as well.
fn check_markup(html: &str) -> Result<()> {
    const VOID: [&str; 4] = ["br", "hr", "img", "input"];
    let bad = |m: &str| Err(Error::BadFile(m.to_string()));
    let mut depth = 0usize;
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        let Some(end) = rest.find('>') else { return bad("The clip is damaged.") };
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        if tag.contains('<') || tag.starts_with(['!', '?']) {
            return bad("The clip is damaged.");
        }
        if tag.starts_with('/') {
            depth = depth.saturating_sub(1);
        } else {
            let name = tag.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("").to_ascii_lowercase();
            if !VOID.contains(&name.as_str()) {
                depth += 1;
            }
            if depth > MAX_DEPTH {
                return bad("This page is too deeply nested to clip. Select a part of it instead.");
            }
        }
    }
    Ok(())
}

/// Checks a clip and turns it into a note. Slow for big pages; needs no vault.
pub fn prepare(clip: Clip) -> Result<Ready> {
    let bad = |m: &str| Error::BadFile(m.to_string());
    if clip.id.len() < 16 || clip.id.len() > 64 || !clip.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err(bad("The clip has no valid id."));
    }
    if clip.html.len() > MAX_HTML || clip.images.len() > MAX_IMAGES {
        return Err(bad("This page is too big to clip. Select a part of it instead."));
    }
    check_markup(&clip.html)?;
    // what the parser made of it, elements it added included
    if html::depth(&clip.html) > 2 * MAX_DEPTH {
        return Err(bad("This page is too deeply nested to clip. Select a part of it instead."));
    }

    let mut images = HashMap::new();
    let mut sources = HashMap::new();
    for (i, (src, data)) in clip.images.into_iter().enumerate() {
        if matches!(sniff(&data).0, "png" | "jpg" | "gif" | "webp") {
            let key = format!("clip-image-{i}");
            sources.insert(src, key.clone());
            images.insert(key, data);
        }
    }
    let opts = HtmlOptions { image_sources: Some(&sources), ..Default::default() };
    let mut blocks = Vec::new();
    for mut b in html::from_html(&clip.html, &opts, None).blocks {
        match &mut b {
            Block::Paragraph { content }
            | Block::Heading { content, .. }
            | Block::Bullet { content, .. }
            | Block::Numbered { content, .. }
            | Block::Check { content, .. }
            | Block::Quote { content }
            | Block::Callout { content, .. } => {
                clean_inline(content);
                if content.iter().all(|s| s.text.trim().is_empty()) {
                    continue;
                }
            }
            Block::Table { rows, .. } => rows.iter_mut().flatten().for_each(clean_inline),
            Block::Image { width, .. } => *width = width.map(|w| w.clamp(16, 640)),
            Block::Code { .. } | Block::Divider => {}
            // an attachment or a link into the vault: a page can't make one
            Block::File { name, .. } => b = Block::Paragraph { content: vec![Span::plain(std::mem::take(name))] },
            Block::Embed { .. } | Block::Chart { .. } | Block::Diagram { .. } | Block::Math { .. } => continue,
        }
        blocks.push(b);
    }
    if blocks.len() > MAX_BLOCKS {
        return Err(bad("This page is too big to clip. Select a part of it instead."));
    }

    let url = clip.url.trim();
    let link = web_link(url) && !url.to_ascii_lowercase().starts_with("mailto:");
    let host = if link { url.split('/').nth(2).unwrap_or("").rsplit('@').next().unwrap_or("").to_string() } else { String::new() };
    let mut title = line(&clip.title, 300);
    if title.is_empty() {
        title = if host.is_empty() { "Web clip".into() } else { host.clone() };
    }
    // Readers often repeat the page's title as the first heading.
    if let Some(Block::Heading { content, .. }) = blocks.first() {
        if line(&content.iter().map(|s| s.text.as_str()).collect::<String>(), 300) == title {
            blocks.remove(0);
        }
    }

    let mut top = Vec::new();
    if link {
        let mut content = vec![
            Span::plain("Clipped from "),
            Span { text: line(&host, 200), marks: Marks { link: Some(url.to_string()), ..Marks::default() } },
        ];
        if !clip.date.is_empty() {
            content.push(Span::plain(format!(" on {}", line(&clip.date, 40))));
        }
        top.push(Block::Paragraph { content });
    }
    let comment: String = clip.comment.chars().take(20_000).collect();
    for l in comment.lines().map(|l| line(l, 20_000)).filter(|l| !l.is_empty()) {
        top.push(Block::Paragraph { content: vec![Span::plain(l)] });
    }
    if !blocks.is_empty() && !top.is_empty() {
        top.push(Block::Divider);
    }
    top.extend(blocks);
    if top.is_empty() {
        return Err(bad("There was nothing to clip."));
    }
    // Pictures the text doesn't show aren't kept.
    images.retain(|k, _| top.iter().any(|b| matches!(b, Block::Image { blob, .. } if blob.0 == *k)));

    let mut item = Item::new(Section::Note, title);
    item.body = RichDoc { blocks: top };
    let mut tags: Vec<String> = clip.tags.iter().take(20).map(|t| line(t.trim_start_matches('#'), 50)).filter(|t| !t.is_empty()).collect();
    tags.sort();
    tags.dedup();
    item.tags = tags;
    let folder = crate::folders::clean(&line(&clip.folder, 200));
    item.fields = Fields::Note { folder, notebook: None, pinned: false, favorite: false };
    Ok(Ready { id: clip.id, item, images })
}

/// Stores a checked clip. False: this clip was already saved.
pub fn save(vault: &mut Vault, ready: Ready) -> Result<bool> {
    const SOURCE: &str = "web-clip";
    let Ready { id, mut item, images } = ready;
    if vault.imported_item(SOURCE, &id)?.is_some() {
        return Ok(false);
    }
    let mut blobs = HashMap::new();
    for (key, data) in &images {
        blobs.insert(key.as_str(), vault.put_blob(data)?);
    }
    item.body.blocks.retain_mut(|b| match b {
        Block::Image { blob, .. } => match blobs.get(blob.0.as_str()) {
            Some(real) => {
                *blob = real.clone();
                true
            }
            None => false,
        },
        _ => true,
    });
    item.updated.millis = 0; // the vault's own clock
    vault.put_imported(&mut item, SOURCE, &id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::KdfParams;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n rest of a picture";

    fn clip(html: &str) -> Clip {
        Clip { id: uuid::Uuid::now_v7().to_string(), title: "A page".into(), url: "https://example.com/a?b=1".into(), html: html.into(), ..Default::default() }
    }

    fn vault() -> (std::path::PathBuf, Vault) {
        let dir = std::env::temp_dir().join(format!("pim-clip-{}", uuid::Uuid::now_v7()));
        let v = Vault::create_with_kdf(&dir, "test-password", KdfParams::insecure_for_tests()).unwrap();
        (dir, v)
    }

    #[test]
    fn page_becomes_a_note_once() {
        let (dir, mut v) = vault();
        let mut c = clip("<h1>A page</h1><p>Hello <strong>bold</strong> <a href=\"https://x.org/\">link</a></p><img src=\"https://x.org/p.png\" alt=\"Map\" width=\"5000\"><ul><li>one</li></ul>");
        c.images = vec![("https://x.org/p.png".into(), PNG.to_vec()), ("https://x.org/unused.png".into(), [PNG, b"2"].concat())];
        c.folder = "Web clips / Nix".into();
        c.tags = vec!["#nix".into(), " linux ".into(), "nix".into()];
        c.comment = "Read this\nlater".into();
        c.date = "Dec 24, 2026".into();
        let id = c.id.clone();
        assert!(save(&mut v, prepare(c).unwrap()).unwrap());

        let notes = v.list(Section::Note, false).unwrap();
        assert_eq!(notes.len(), 1);
        let n = v.get(notes[0].id).unwrap();
        assert_eq!(n.title, "A page");
        assert_eq!(n.tags, ["linux", "nix"]);
        assert!(matches!(&n.fields, Fields::Note { folder, .. } if folder == "Web clips/Nix"), "{:?}", n.fields);
        let text = n.body.plain_text();
        assert!(text.starts_with("Clipped from example.com on Dec 24, 2026\nRead this\nlater\n\nHello bold link\n"), "{text:?}");
        assert_eq!(n.body.link_targets(), ["https://example.com/a?b=1", "https://x.org/"]);
        let blob = n.body.blocks.iter().find_map(|b| match b {
            Block::Image { blob, width, .. } => {
                assert_eq!(*width, Some(640));
                Some(blob.clone())
            }
            _ => None,
        });
        assert_eq!(v.get_blob(&blob.unwrap()).unwrap(), PNG);

        // the answer got lost and the extension sent it again
        let mut again = clip("<p>Hello</p>");
        again.id = id;
        assert!(!save(&mut v, prepare(again).unwrap()).unwrap());
        assert_eq!(v.list(Section::Note, false).unwrap().len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_page_cannot_reach_into_the_vault() {
        let hash = "a".repeat(64);
        let html = format!(
            "<p><a href=\"pim-blob:{hash}\">secret.pdf</a></p><p><a href=\"pim://note/1\">item</a> <a href=\"JavaScript:alert(1)\">js</a> \
             <a href=\"file:///etc/passwd\">file</a> <a href=\"HTTPS://ok.example/\">ok</a></p>\
             <img src=\"image://pim/{hash}\"><img src=\"{hash}\"><img src=\"file:///etc/passwd\"><img src=\"https://t.example/pixel.gif\">\
             <script>alert(1)</script><iframe src=\"https://x\"></iframe><p style=\"color:#fff;font-size:90pt;font-family:Evil\">styled</p>"
        );
        let mut c = clip(&html);
        c.images = vec![("https://t.example/pixel.gif".into(), b"<svg onload=x>".to_vec())];
        let r = prepare(c).unwrap();
        assert!(!r.item.body.blocks.iter().any(|b| matches!(b, Block::Image { .. } | Block::File { .. } | Block::Embed { .. })), "{:?}", r.item.body);
        assert_eq!(r.item.body.link_targets(), ["https://example.com/a?b=1", "HTTPS://ok.example/"]);
        let text = r.item.body.plain_text();
        assert!(text.contains("secret.pdf") && !text.contains("alert"), "{text}");
        let json = serde_json::to_string(&r.item.body).unwrap();
        assert!(!json.contains("Evil") && !json.contains("color"), "{json}");
    }

    #[test]
    fn limits_and_odd_input() {
        assert!(prepare(clip(&"<b>".repeat(5000))).is_err());
        assert!(prepare(clip(&"<ul><li>".repeat(100_000))).is_err());
        assert!(prepare(clip(&"<b title=\"</b>\">".repeat(5000))).is_err());
        assert!(prepare(clip("<!-- x --><p>x</p>")).is_err());
        // big but flat, and unclosed formatting the parser repeats
        let t = std::time::Instant::now();
        assert!(prepare(clip(&"<p>some words <b>here</b></p>".repeat(19_000))).is_ok());
        let _ = prepare(clip(&format!("{}{}", "<b><i><u><s>".repeat(20), "<p>x</p>".repeat(4000))));
        assert!(t.elapsed().as_secs() < 20, "{:?}", t.elapsed());
        assert!(prepare(clip(&"x".repeat(MAX_HTML + 1))).is_err());
        let mut c = clip("<p>x</p>");
        c.id = "../../../etc/passwd".into();
        assert!(prepare(c).is_err());
        // no page address and nothing in it
        let mut c = clip("<p> </p>");
        c.url = "about:blank".into();
        assert!(prepare(c).is_err());
        // only a link; a title with line breaks; no title
        let mut c = clip("");
        c.title = "a\nb\u{0}\tc".into();
        assert_eq!(prepare(c).unwrap().title(), "a b c");
        let mut c = clip("");
        c.title.clear();
        c.url = "https://user:pw@example.com/x".into();
        assert_eq!(prepare(c).unwrap().title(), "example.com");
    }
}
