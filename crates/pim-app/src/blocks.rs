//! Editing an item's body block by block (the phone editor).
//!
//! Text blocks (paragraphs, headings, lists, checklists, quotes, callouts,
//! code) are editable as plain text. Everything else (tables, images,
//! files, charts …) is shown but kept exactly as it is. The phone sends only
//! text, so what changed in a line is worked out here: everything around the
//! change keeps its formatting (bold, links, colors, fonts …).

use pim_core::html::{self, HtmlOptions};
use pim_core::model::{BlobRef, Block, Inline, Marks, RichDoc, Span};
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

fn content_mut(b: &mut Block) -> Option<&mut Inline> {
    match b {
        Block::Paragraph { content }
        | Block::Heading { content, .. }
        | Block::Bullet { content, .. }
        | Block::Numbered { content, .. }
        | Block::Check { content, .. }
        | Block::Quote { content }
        | Block::Callout { content, .. } => Some(content),
        _ => None,
    }
}

/// The parts two texts have in common, in order: (start in a, start in b,
/// length). Same start and end first, then whole words in between, so two
/// edits in one line don't take what's between them along.
fn common(a: &[char], b: &[char]) -> Vec<(usize, usize, usize)> {
    let start = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let end = a[start..].iter().rev().zip(b[start..].iter().rev()).take_while(|(x, y)| x == y).count();
    let words = |t: &[char]| -> Vec<(usize, usize)> {
        let mut out: Vec<(usize, usize)> = Vec::new();
        for i in start..t.len() - end {
            match out.last_mut() {
                Some(w) if t[i].is_alphanumeric() && t[i - 1].is_alphanumeric() => w.1 += 1,
                _ => out.push((i, 1)),
            }
        }
        out
    };
    let (wa, wb) = (words(a), words(b));
    let mut out = vec![(0, 0, start)];
    // longest common run of words; a huge line that changed all over is left
    if wa.len() * wb.len() <= 1_000_000 {
        let eq = |x: (usize, usize), y: (usize, usize)| a[x.0..x.0 + x.1] == b[y.0..y.0 + y.1];
        let w = wb.len() + 1;
        let mut len = vec![0u32; (wa.len() + 1) * w];
        for i in (0..wa.len()).rev() {
            for j in (0..wb.len()).rev() {
                len[i * w + j] = if eq(wa[i], wb[j]) { len[(i + 1) * w + j + 1] + 1 } else { len[(i + 1) * w + j].max(len[i * w + j + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < wa.len() && j < wb.len() {
            if eq(wa[i], wb[j]) {
                out.push((wa[i].0, wb[j].0, wa[i].1));
                (i, j) = (i + 1, j + 1);
            } else if len[(i + 1) * w + j] >= len[i * w + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    out.push((a.len() - end, b.len() - end, end));
    out
}

/// `old` with its text changed to `new`. What stayed keeps its formatting.
/// Text put in place of other text looks like what it replaced; text typed in
/// between continues what's before it, but a link only if it's typed inside
/// one. `part`: `new` was cut out of `old`.
fn edited(old: &Inline, new: &str, part: bool) -> Inline {
    let (was, look): (Vec<char>, Vec<&Marks>) = old.iter().flat_map(|s| s.text.chars().map(move |c| (c, &s.marks))).unzip();
    let now: Vec<char> = new.chars().collect();
    let mut marks: Vec<Marks> = Vec::with_capacity(now.len());
    if part {
        // the end of the line, or else somewhere in it
        let at = was.len().checked_sub(now.len()).and_then(|last| (0..=last).rev().find(|at| was[*at..*at + now.len()] == now));
        marks.extend((0..now.len()).map(|i| at.map(|at| look[at + i].clone()).unwrap_or_default()));
    } else {
        let (mut a, mut b) = (0, 0);
        for (x, y, n) in common(&was, &now) {
            // was[a..x] became now[b..y]
            let start = was[a..x].iter().zip(&now[b..y]).take_while(|(p, q)| p == q).count();
            let end = was[a + start..x].iter().rev().zip(now[b + start..y].iter().rev()).take_while(|(p, q)| p == q).count();
            let at = a + start;
            let typed = if at < x - end {
                look[at].clone()
            } else {
                let mut m = at.checked_sub(1).map(|i| look[i].clone()).unwrap_or_default();
                if look.get(at).is_none_or(|next| next.link != m.link) {
                    m.link = None;
                }
                m
            };
            marks.extend(look[a..at].iter().map(|m| (*m).clone()));
            marks.extend(std::iter::repeat_n(typed, y - end - b - start));
            marks.extend(look[x - end..x + n].iter().map(|m| (*m).clone()));
            (a, b) = (x + n, y + n);
        }
    }
    let mut out: Inline = Vec::new();
    for (c, marks) in now.into_iter().zip(marks) {
        match out.last_mut() {
            Some(s) if s.marks == marks => s.text.push(c),
            _ => out.push(Span { text: c.to_string(), marks }),
        }
    }
    out
}

/// Where a line is formatted, for showing it: [{start, end, bold …, link}],
/// counted in UTF-16 units as on Android.
fn spans_of(b: &Block) -> Value {
    let mut b = b.clone();
    let mut at = 0;
    let spans = content_mut(&mut b).map(std::mem::take).unwrap_or_default().into_iter().filter_map(|s| {
        let start = at;
        at += s.text.encode_utf16().count();
        let m = &s.marks;
        (m.bold || m.italic || m.underline || m.strike || m.code || m.link.is_some()).then(|| {
            json!({ "start": start, "end": at, "bold": m.bold, "italic": m.italic, "underline": m.underline,
                    "strike": m.strike, "code": m.code, "link": m.link.clone().unwrap_or_default() })
        })
    });
    Value::Array(spans.collect())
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
    /// text, level, indent, checked, editable, marked, spans, html, image,
    /// blob}]}. `spans`: see [`spans_of`].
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
                    "spans": spans_of(b),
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
    /// for a new block), kind, text, checked, level, indent, blob, from (a new
    /// block split off this one)}] in the new order; blocks left out are removed. Ok(false): nothing changed.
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
                    // The same kind of line: everything about it stays but what
                    // was edited.
                    Some(o) if kind(o) == k => {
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
                            Block::Code { text: t, .. } => *t = text.to_string(),
                            _ => {}
                        }
                        if let Some(c) = content_mut(&mut b) {
                            if inline_text(c) != text {
                                *c = edited(c, text, false);
                            }
                        }
                        b
                    }
                    // Another kind now, or the second half of a line that was
                    // split in two (`from`: which one).
                    _ => {
                        let from = e.get("from").and_then(Value::as_u64).and_then(|i| old.get(i as usize));
                        let mut b = from_edit(k, text, e);
                        if let (Some(c), Some(mut was)) = (content_mut(&mut b), orig.or(from).cloned()) {
                            if let Some(o) = content_mut(&mut was) {
                                *c = edited(o, text, orig.is_none());
                            }
                        }
                        b
                    }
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

    #[test]
    fn edits_keep_formatting() {
        let m = |f: fn(&mut Marks)| { let mut m = Marks::default(); f(&mut m); m };
        let bold = m(|m| m.bold = true);
        let link = m(|m| m.link = Some("https://example.com".into()));
        let sp = |t: &str, m: &Marks| Span { text: t.into(), marks: m.clone() };
        let old = vec![Span::plain("Call "), sp("Bob", &bold), Span::plain(" about "), sp("the parts", &link), Span::plain(" 📞 today")];
        let show = |new: &str, part: bool| -> String {
            let out = edited(&old, new, part);
            assert_eq!(inline_text(&out), new);
            out.iter().map(|s| if s.marks.bold { format!("*{}*", s.text) } else if s.marks.link.is_some() { format!("[{}]", s.text) } else { s.text.clone() }).collect()
        };
        for (new, want) in [
            ("Call Bob about the parts 📞 today.", "Call *Bob* about [the parts] 📞 today."),
            ("Please call Bob about the parts 📞 today", "Please call *Bob* about [the parts] 📞 today"),
            ("Call Jim about the parts 📞 today", "Call *Jim* about [the parts] 📞 today"),
            ("Call Bobby about the parts 📞 today", "Call *Bobby* about [the parts] 📞 today"),
            ("Call Bob about the new parts 📞 today", "Call *Bob* about [the new parts] 📞 today"),
            ("Call Bob about the parts, 📞 today", "Call *Bob* about [the parts], 📞 today"),
            ("Call Bob about  📞 today", "Call *Bob* about  📞 today"),
            ("Call Bob ab", "Call *Bob* ab"),
            // two edits before it was saved
            ("Phone Bob about the parts 📞 tomorrow", "Phone *Bob* about [the parts] 📞 tomorrow"),
            ("Call Jim about those parts 📞 now", "Call *Jim* about [those parts] 📞 now"),
            ("", ""),
        ] {
            assert_eq!(show(new, false), want);
        }
        // split with Enter: the second half
        assert_eq!(show("ob about the parts 📞 today", true), "*ob* about [the parts] 📞 today");
        assert_eq!(show("the", true), "[the]");
        assert_eq!(show("something else", true), "something else");
        assert_eq!(edited(&Vec::new(), "new", false), vec![Span::plain("new")]);
        assert_eq!(edited(&vec![sp("x", &bold)], "ax", false), vec![Span::plain("a"), sp("x", &bold)]);
    }

    #[test]
    fn a_phone_edit_keeps_links_colors_and_kinds() {
        let base = std::env::temp_dir().join(format!("pim-edit-{}", uuid::Uuid::now_v7()));
        let mut a = crate::App::new(base.join("vault"), base.join("ram"));
        a.set_vault(pim_core::Vault::create_with_kdf(base.join("vault"), "test-password", pim_core::crypto::KdfParams::insecure_for_tests()).unwrap());
        let id = a.create_item("note", "T").unwrap();
        a.save_item(&id, "T", "<p>📞 Call <b>Bob</b> about <a href=\"https://example.com\">the parts</a> <span style=\"color:#da4453\">now</span></p>", "").unwrap();
        let get = |a: &crate::App| serde_json::from_str::<Value>(&a.note_blocks(&id)).unwrap()["blocks"].clone();
        let b = get(&a);
        assert_eq!(b[0]["spans"], json!([
            { "start": 8, "end": 11, "bold": true, "italic": false, "underline": false, "strike": false, "code": false, "link": "" },
            { "start": 18, "end": 27, "bold": false, "italic": false, "underline": false, "strike": false, "code": false, "link": "https://example.com" },
        ]));
        // a word changed, made a checklist item, and split in two
        let edits = json!([
            { "i": 0, "kind": "check", "text": "📞 Call Bob today", "checked": false },
            { "i": -1, "from": 0, "kind": "check", "text": "the parts now" },
        ]);
        assert!(a.save_note_blocks(&id, "T", &edits.to_string()).unwrap());
        let b = get(&a);
        let html = |i: usize| b[i]["html"].as_str().unwrap().to_string();
        assert!(html(0).contains("font-weight:700;\">Bob</span>"), "{}", html(0));
        assert!(html(1).contains("https://example.com") && html(1).contains("#da4453"), "{}", html(1));
        assert_eq!((b[0]["kind"].as_str(), b[1]["kind"].as_str()), (Some("check"), Some("check")));
        std::fs::remove_dir_all(base).unwrap();
    }
}
