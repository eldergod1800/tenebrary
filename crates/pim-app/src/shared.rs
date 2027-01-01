//! Text, links and files shared from another app. What they say is up to
//! that app, so text stays text: only web addresses in it become links.

use pim_core::model::{BlobRef, Block, Fields, Inline, Marks, Span};
use pim_core::{Item, Section};
use serde::Deserialize;

use crate::{App, Res};

const MAX_TEXT: usize = 200_000;
const MAX_TITLE: usize = 300;

#[derive(Deserialize)]
struct SharedFile {
    blob: String,
    name: String,
}

/// A line with the web addresses in it made into links.
fn linked(line: &str) -> Inline {
    let mut out: Inline = Vec::new();
    let mut plain = String::new();
    for word in line.split_inclusive(char::is_whitespace) {
        let start = word.find("https://").or_else(|| word.find("http://"));
        let Some(start) = start else {
            plain.push_str(word);
            continue;
        };
        let (before, rest) = word.split_at(start);
        let mut url = rest.trim_end().trim_end_matches(['.', ',', ';', ':', '!', '?', '"', '\'', '>', '”', '’']);
        // "(see https://…)", but not https://…/Name_(city)
        while url.ends_with(')') && url.matches(')').count() > url.matches('(').count() {
            url = &url[..url.len() - 1];
        }
        let host = url.split("://").nth(1).unwrap_or("");
        if host.is_empty() || url.contains(char::is_control) {
            plain.push_str(word);
            continue;
        }
        plain.push_str(before);
        if !plain.is_empty() {
            out.push(Span::plain(std::mem::take(&mut plain)));
        }
        out.push(Span { text: url.into(), marks: Marks { link: Some(url.into()), ..Marks::default() } });
        plain.push_str(&rest[url.len()..]);
    }
    if !plain.is_empty() {
        out.push(Span::plain(plain));
    }
    out
}

impl App {
    /// Saves what was shared as a new "memo" or "note" and returns its id.
    /// `files`: JSON [{blob, name}] from [`App::add_file`].
    pub fn save_shared(&mut self, section: &str, title: &str, text: &str, files: &str) -> Res<String> {
        let section = match section {
            "memo" => Section::Memo,
            "note" => Section::Note,
            _ => return Err("Unknown section.".into()),
        };
        let files: Vec<SharedFile> = serde_json::from_str(files).map_err(crate::err)?;
        if text.chars().count() > MAX_TEXT {
            return Err("That text is too long to share. Save it as a file and share that.".into());
        }
        let title: String = title.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_TITLE).collect();
        let mut item = Item::new(section, title);
        item.body.blocks = text.trim().lines().map(|l| Block::Paragraph { content: linked(l.trim_end()) }).collect();
        for f in files {
            let blob = BlobRef(f.blob);
            let bytes = self.v()?.get_blob(&blob).map_err(crate::err)?;
            item.body.blocks.push(match pim_core::export::sniff(&bytes).0 {
                "png" | "jpg" | "gif" | "webp" => Block::Image { blob, alt: f.name, width: None },
                _ => Block::File { blob, name: f.name },
            });
        }
        if item.title.is_empty() && item.body.blocks.is_empty() {
            return Err("Nothing to save.".into());
        }
        debug_assert!(matches!(item.fields, Fields::Memo { .. } | Fields::Note { .. }));
        self.change(|v| v.put(&mut item))?;
        Ok(item.id.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pim_core::crypto::KdfParams;
    use pim_core::Vault;

    fn links(line: &str) -> Vec<String> {
        let spans = linked(line);
        assert_eq!(spans.iter().map(|s| s.text.as_str()).collect::<String>(), line, "no text is lost");
        spans.into_iter().filter_map(|s| s.marks.link).collect()
    }

    #[test]
    fn addresses_become_links() {
        assert_eq!(links("Read https://example.com/a?b=1, then (http://x.org)."), ["https://example.com/a?b=1", "http://x.org"]);
        assert_eq!(links("https://en.wikipedia.org/wiki/Troy_(film)"), ["https://en.wikipedia.org/wiki/Troy_(film)"]);
        assert_eq!(links("“https://example.com/é”  x"), ["https://example.com/é"]);
        for none in ["", "nothing here", "https:// alone", "javascript:alert(1)", "pim://note/1", "pim-blob:ab"] {
            assert!(links(none).is_empty(), "{none}");
        }
    }

    #[test]
    fn saves_what_was_shared() {
        let dir = std::env::temp_dir().join(format!("pim-app-shared-{}", uuid::Uuid::now_v7()));
        let mut a = App::new(dir.join("v"), dir.join("cache"));
        assert!(a.save_shared("memo", "x", "", "[]").is_err(), "locked");
        a.set_vault(Vault::create_with_kdf(dir.join("v"), "test-password", KdfParams::insecure_for_tests()).unwrap());
        let pic: String = a.add_file_bytes(b"\x89PNG\r\n\x1a\n0000", "pic.png").unwrap();
        let doc: String = a.add_file_bytes(b"hello", "a.txt").unwrap();
        let id = a.save_shared("note", " A\npage ", "<b>one</b>\n\nhttps://example.com\n", &format!("[{pic},{doc}]")).unwrap();
        let item = a.vault().unwrap().get(crate::parse_id(&id).unwrap()).unwrap();
        assert_eq!(item.title, "A page");
        assert_eq!(item.body.link_targets(), ["https://example.com"]);
        assert!(item.body.plain_text().starts_with("<b>one</b>"));
        assert!(matches!(&item.body.blocks[3..], [Block::Image { .. }, Block::File { name, .. }] if name == "a.txt"));
        for (s, t, x) in [("memo", " ", " \n"), ("task", "x", "")] {
            assert!(a.save_shared(s, t, x, "[]").is_err());
        }
        assert!(a.save_shared("memo", "", &"x".repeat(MAX_TEXT + 1), "[]").is_err());
        a.lock();
        let _ = std::fs::remove_dir_all(dir);
    }
}
