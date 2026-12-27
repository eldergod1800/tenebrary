//! Editing an item's body block by block (the phone editor).
//!
//! Text blocks (paragraphs, headings, lists, checklists, quotes, callouts,
//! code) are editable as plain text. Everything else (tables, images,
//! files, charts …) is shown but kept exactly as it is. A block the user
//! didn't change keeps all its formatting (bold, colours, fonts …); a block
//! whose text changed becomes plain text, since a phone text field can't
//! carry those marks.

use pim_core::html::{self, HtmlOptions};
use pim_core::model::{BlobRef, Block, Inline, RichDoc, Span};
use serde_json::{json, Value};

use crate::{err, parse_id, summary, App, Res};

fn inline_text(c: &Inline) -> String {
    c.iter().map(|s| s.text.as_str()).collect()
}

fn plain(text: &str) -> Inline {
    if text.is_empty() {
        Vec::new()
    } else {
        vec![Span::plain(text)]
    }
}

fn kind(b: &Block) -> &'static str {
    match b {
        Block::Paragraph { .. } => "paragraph",
        Block::Heading { .. } => "heading",
        Block::Bullet { .. } => "bullet",
        Block::Numbered { .. } => "numbered",
        Block::Check { .. } => "check",
        Block::Quote { .. } => "quote",
        Block::Callout { .. } => "callout",
        Block::Code { .. } => "code",
        Block::Divider => "divider",
        Block::Table { .. } => "table",
        Block::Image { .. } => "image",
        Block::File { .. } => "file",
        Block::Chart { .. } => "chart",
        Block::Diagram { .. } => "diagram",
        Block::Math { .. } => "math",
        Block::Embed { .. } => "embed",
    }
}

/// The block's text, if it is a text block the phone can edit.
fn text_of(b: &Block) -> Option<String> {
    match b {
        Block::Paragraph { content }
        | Block::Heading { content, .. }
        | Block::Bullet { content, .. }
        | Block::Numbered { content, .. }
        | Block::Check { content, .. }
        | Block::Quote { content }
        | Block::Callout { content, .. } => Some(inline_text(content)),
        Block::Code { text, .. } => Some(text.clone()),
        _ => None,
    }
}

fn has_marks(b: &Block) -> bool {
    let marked = |c: &Inline| c.iter().any(|s| s.marks != Default::default());
    match b {
        Block::Paragraph { content }
        | Block::Heading { content, .. }
        | Block::Bullet { content, .. }
        | Block::Numbered { content, .. }
        | Block::Check { content, .. }
        | Block::Quote { content }
        | Block::Callout { content, .. } => marked(content),
        _ => false,
    }
}

/// A new block from what the phone sent.
fn from_edit(k: &str, text: &str, e: &Value) -> Block {
    let num = |key: &str, def: u64, max: u64| e.get(key).and_then(Value::as_u64).unwrap_or(def).min(max) as u8;
    match k {
        "heading" => Block::Heading { level: num("level", 2, 6).max(1), content: plain(text) },
        "bullet" => Block::Bullet { indent: num("indent", 0, 8), content: plain(text) },
        "numbered" => Block::Numbered { indent: num("indent", 0, 8), content: plain(text) },
        "check" => Block::Check {
            indent: num("indent", 0, 8),
            checked: e.get("checked").and_then(Value::as_bool).unwrap_or(false),
            content: plain(text),
        },
        "quote" => Block::Quote { content: plain(text) },
        "callout" => Block::Callout { kind: "info".into(), content: plain(text) },
        "code" => Block::Code { language: None, text: text.to_string() },
        _ => Block::Paragraph { content: plain(text) },
    }
}

impl App {
    /// JSON {id, section, title, tags, updated, pinned …, blocks:[{i, kind,
    /// text, level, indent, checked, editable, marked, html, image, blob}]}.
    /// `image`: a cached file:// path for image blocks; `blob`: which file,
    /// for file blocks.
    pub fn note_blocks(&self, id: &str) -> String {
        let (Some(v), Some(id)) = (&self.vault, parse_id(id)) else { return "{}".into() };
        let Ok(item) = v.get(id) else { return "{}".into() };
        self.cache_images(&item);
        let prefix = self.image_prefix();
        let opts = HtmlOptions { image_prefix: &prefix, ..Default::default() };
        let blocks: Vec<Value> = item
            .body
            .blocks
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let mut j = json!({
                    "i": i,
                    "kind": kind(b),
                    "text": text_of(b).unwrap_or_default(),
                    "editable": text_of(b).is_some(),
                    "marked": has_marks(b),
                    "html": html::to_html(&RichDoc { blocks: vec![b.clone()] }, &opts),
                });
                match b {
                    Block::Heading { level, .. } => j["level"] = json!(level),
                    Block::Bullet { indent, .. } | Block::Numbered { indent, .. } => j["indent"] = json!(indent),
                    Block::Check { indent, checked, .. } => {
                        j["indent"] = json!(indent);
                        j["checked"] = json!(checked);
                    }
                    Block::Image { blob, alt, .. } => {
                        j["image"] = json!(format!("{prefix}{}", blob.0));
                        j["text"] = json!(alt);
                    }
                    Block::File { blob, name } => {
                        j["text"] = json!(name);
                        j["blob"] = json!(blob.0);
                    }
                    _ => {}
                }
                j
            })
            .collect();
        let mut s = summary(&item);
        s["blocks"] = Value::Array(blocks);
        s.to_string()
    }

    /// Saves a block edit. `blocks`: JSON [{i (index from note_blocks, or -1
    /// for a new block), kind, text, checked, level, indent, blob}] in the new
    /// order; blocks left out are removed. Ok(false): nothing changed.
    pub fn save_note_blocks(&mut self, id: &str, title: &str, blocks: &str) -> Res<bool> {
        let id = parse_id(id).ok_or("Bad id.")?;
        let edits: Vec<Value> = serde_json::from_str(blocks).map_err(err)?;
        self.change(|v| {
            let mut item = v.get(id)?;
            let old = &item.body.blocks;
            let mut out = Vec::with_capacity(edits.len());
            for e in &edits {
                let orig = e.get("i").and_then(Value::as_i64).filter(|i| *i >= 0).and_then(|i| old.get(i as usize));
                let k = e.get("kind").and_then(Value::as_str).unwrap_or("paragraph");
                let text = e.get("text").and_then(Value::as_str).unwrap_or("");
                let block = match orig {
                    // A file just attached (`blob`: from add_file).
                    None if k == "file" => {
                        let blob = BlobRef(e.get("blob").and_then(Value::as_str).unwrap_or_default().to_string());
                        if !v.has_blob(&blob) {
                            continue;
                        }
                        Block::File { blob, name: text.to_string() }
                    }
                    // Not editable here: kept exactly.
                    Some(o) if text_of(o).is_none() => o.clone(),
                    // Same kind and text: keep its formatting; only the
                    // checkbox / level / indent may have changed.
                    Some(o) if kind(o) == k && text_of(o).as_deref() == Some(text) => {
                        let mut b = o.clone();
                        let num = |key: &str| e.get(key).and_then(Value::as_u64);
                        match &mut b {
                            Block::Check { checked, indent, .. } => {
                                if let Some(c) = e.get("checked").and_then(Value::as_bool) {
                                    *checked = c;
                                }
                                if let Some(n) = num("indent") {
                                    *indent = n.min(8) as u8;
                                }
                            }
                            Block::Bullet { indent, .. } | Block::Numbered { indent, .. } => {
                                if let Some(n) = num("indent") {
                                    *indent = n.min(8) as u8;
                                }
                            }
                            Block::Heading { level, .. } => {
                                if let Some(n) = num("level") {
                                    *level = n.clamp(1, 6) as u8;
                                }
                            }
                            _ => {}
                        }
                        b
                    }
                    _ => from_edit(k, text, e),
                };
                out.push(block);
            }
            if out == item.body.blocks && title == item.title {
                return Ok(false);
            }
            item.body.blocks = out;
            item.title = title.to_string();
            v.put(&mut item).map(|()| true)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pim_core::crypto::KdfParams;
    use pim_core::Vault;

    #[test]
    fn phone_edits_keep_what_they_dont_touch() {
        let dir = std::env::temp_dir().join(format!("pim-blocks-{}", uuid::Uuid::now_v7()));
        let v = Vault::create_with_kdf(&dir, "test-password", KdfParams::insecure_for_tests()).unwrap();
        let mut a = App::new(&dir, dir.join("cache"));
        a.set_vault(v);
        let id = a.create_item("note", "Trip").unwrap();
        let html_in = "<p>Bring <b>tent</b></p><ul><li class=\"unchecked\">Pack food</li></ul>\
                       <table border=\"1\"><tr><td>Sat</td><td>6</td></tr></table><p>plain line</p>";
        a.save_item(&id, "Trip", html_in, "").unwrap();
        let before: Value = serde_json::from_str(&a.note_blocks(&id)).unwrap();
        let bl = before["blocks"].as_array().unwrap();
        let kinds: Vec<&str> = bl.iter().map(|b| b["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["paragraph", "check", "table", "paragraph"], "{before}");
        assert_eq!(bl[0]["text"], "Bring tent");
        assert_eq!(bl[0]["marked"], true);
        assert_eq!(bl[2]["editable"], false);

        // Tick the checkbox, edit the last line, add a block; touch nothing else.
        let edits = json!([
            { "i": 0, "kind": "paragraph", "text": "Bring tent" },
            { "i": 1, "kind": "check", "text": "Pack food", "checked": true },
            { "i": 2, "kind": "table", "text": "" },
            { "i": 3, "kind": "paragraph", "text": "edited line" },
            { "i": -1, "kind": "check", "text": "Buy gas" },
        ]);
        assert!(a.save_note_blocks(&id, "Trip", &edits.to_string()).unwrap());
        let after: Value = serde_json::from_str(&a.note_blocks(&id)).unwrap();
        let al = after["blocks"].as_array().unwrap();
        assert_eq!(al[0]["marked"], true, "untouched block keeps its bold");
        assert_eq!(al[0]["html"], bl[0]["html"]);
        assert_eq!(al[1]["checked"], true);
        assert_eq!(al[2]["html"], bl[2]["html"], "table kept exactly");
        assert_eq!(al[3]["text"], "edited line");
        assert_eq!((al[4]["kind"].as_str(), al[4]["text"].as_str()), (Some("check"), Some("Buy gas")));
        // Same again: nothing changed.
        let same: Vec<Value> = al.iter().map(|b| json!({ "i": b["i"], "kind": b["kind"], "text": b["text"], "checked": b["checked"] })).collect();
        assert!(!a.save_note_blocks(&id, "Trip", &Value::Array(same).to_string()).unwrap());
        // Removing a block.
        let fewer = json!([{ "i": 2, "kind": "table", "text": "" }]);
        a.save_note_blocks(&id, "Trip", &fewer.to_string()).unwrap();
        let only: Value = serde_json::from_str(&a.note_blocks(&id)).unwrap();
        assert_eq!(only["blocks"].as_array().unwrap().len(), 1);
    }
}
