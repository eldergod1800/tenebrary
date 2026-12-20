//! RichDoc → Markdown (CommonMark + GitHub tables/task lists/strikethrough).
//!
//! Used by TextBundle export. Underline and highlight use inline HTML
//! (`<u>`, `<mark>`), which Markdown allows and most apps render. Text color,
//! font and size have no Markdown form and are dropped; the JSON backup keeps
//! everything.

use crate::model::{Block, Inline, Marks, RichDoc, Span};

/// How the writer turns references into Markdown link targets.
pub trait Resolver {
    /// Target for an image or file attachment (e.g. `assets/<name>`), or
    /// `None` when the attachment is not part of the export.
    fn blob(&mut self, hash: &str, file_name: Option<&str>) -> Option<String>;
    /// Target for a link. `pim://` links to exported items become relative
    /// paths; anything else is returned unchanged.
    fn link(&mut self, href: &str) -> String;
}

pub fn to_markdown(doc: &RichDoc, r: &mut dyn Resolver) -> String {
    let mut out = String::new();
    let mut numbers: Vec<u32> = Vec::new(); // per-indent counters for numbered lists
    let mut prev_list = false;

    for b in &doc.blocks {
        let is_list = matches!(b, Block::Bullet { .. } | Block::Numbered { .. } | Block::Check { .. });
        if !is_list {
            numbers.clear();
        }
        if !out.is_empty() && !(is_list && prev_list) {
            out.push('\n'); // blank line between blocks (lists stay tight)
        }
        match b {
            Block::Paragraph { content } => {
                let text = inline(content, r);
                if text.trim().is_empty() {
                    // keep intentional empty lines as an HTML line break
                    out.push_str("<br>\n");
                } else {
                    out.push_str(&escape_line_start(&text));
                    out.push('\n');
                }
            }
            Block::Heading { level, content } => {
                out.push_str(&"#".repeat((*level).clamp(1, 6) as usize));
                out.push(' ');
                out.push_str(&inline(content, r));
                out.push('\n');
            }
            Block::Bullet { indent, content } => {
                out.push_str(&"  ".repeat(*indent as usize));
                out.push_str("- ");
                out.push_str(&inline(content, r));
                out.push('\n');
            }
            Block::Check { indent, checked, content } => {
                out.push_str(&"  ".repeat(*indent as usize));
                out.push_str(if *checked { "- [x] " } else { "- [ ] " });
                out.push_str(&inline(content, r));
                out.push('\n');
            }
            Block::Numbered { indent, content } => {
                let level = *indent as usize;
                numbers.truncate(level + 1);
                while numbers.len() <= level {
                    numbers.push(0);
                }
                numbers[level] += 1;
                out.push_str(&"   ".repeat(level));
                out.push_str(&format!("{}. ", numbers[level]));
                out.push_str(&inline(content, r));
                out.push('\n');
            }
            Block::Quote { content } => {
                for line in inline(content, r).split('\n') {
                    out.push_str("> ");
                    out.push_str(line);
                    out.push('\n');
                }
            }
            Block::Callout { kind, content } => {
                out.push_str(&format!("> [!{}]\n", kind.to_uppercase()));
                for line in inline(content, r).split('\n') {
                    out.push_str("> ");
                    out.push_str(line);
                    out.push('\n');
                }
            }
            Block::Code { language, text } => fenced(&mut out, language.as_deref().unwrap_or(""), text),
            Block::Divider => out.push_str("---\n"),
            Block::Table { rows, .. } => table(&mut out, rows, r),
            Block::Image { blob, alt, .. } => match r.blob(&blob.0, None) {
                Some(t) => out.push_str(&format!("![{}]({})\n", escape_text(alt), link_target(&t))),
                None => out.push_str(&format!("*(picture missing: {})*\n", escape_text(alt))),
            },
            Block::File { blob, name } => match r.blob(&blob.0, Some(name)) {
                Some(t) => out.push_str(&format!("[{}]({})\n", escape_text(name), link_target(&t))),
                None => out.push_str(&format!("*(attachment missing: {})*\n", escape_text(name))),
            },
            Block::Chart { spec } => {
                fenced(&mut out, "json", &serde_json::to_string_pretty(spec).unwrap_or_default());
            }
            Block::Diagram { source } => fenced(&mut out, "mermaid", source),
            Block::Math { tex } => {
                out.push_str("$$\n");
                out.push_str(tex.trim_end());
                out.push_str("\n$$\n");
            }
            Block::Embed { link } => {
                out.push_str(&format!("[{}]({})\n", escape_text(link), r.link(link)));
            }
        }
        prev_list = is_list;
    }
    out
}

fn fenced(out: &mut String, lang: &str, text: &str) {
    // A fence longer than any backtick run inside the text.
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    out.push_str(&fence);
    out.push_str(lang);
    out.push('\n');
    out.push_str(text.trim_end_matches('\n'));
    out.push('\n');
    out.push_str(&fence);
    out.push('\n');
}

fn table(out: &mut String, rows: &[Vec<Inline>], r: &mut dyn Resolver) {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    if cols == 0 {
        return;
    }
    let cell = |c: Option<&Inline>, r: &mut dyn Resolver| -> String {
        c.map(|c| inline(c, r).replace('|', "\\|").replace('\n', "<br>")).unwrap_or_default()
    };
    // GitHub tables always have a header row; the first row plays that part.
    for (i, row) in rows.iter().enumerate() {
        out.push('|');
        for c in 0..cols {
            out.push(' ');
            out.push_str(&cell(row.get(c), r));
            out.push_str(" |");
        }
        out.push('\n');
        if i == 0 {
            out.push('|');
            out.push_str(&" --- |".repeat(cols));
            out.push('\n');
        }
    }
}

/// Inline spans → Markdown. Delimiters hug the text: surrounding spaces are
/// moved outside them (`** bold **` would not render as bold).
fn inline(content: &Inline, r: &mut dyn Resolver) -> String {
    let mut out = String::new();
    for Span { text, marks } in content {
        if text.is_empty() {
            continue;
        }
        let core = text.trim();
        if core.is_empty() {
            out.push_str(&escape_text(text));
            continue;
        }
        let lead = &text[..text.len() - text.trim_start().len()];
        let trail = &text[text.trim_end().len()..];
        out.push_str(lead);
        out.push_str(&styled(core, marks, r));
        out.push_str(trail);
    }
    out
}

fn styled(text: &str, m: &Marks, r: &mut dyn Resolver) -> String {
    let mut s = if m.code {
        let ticks = "`".repeat(text.split(|c| c != '`').map(str::len).max().unwrap_or(0) + 1);
        let pad = if text.starts_with('`') || text.ends_with('`') { " " } else { "" };
        format!("{ticks}{pad}{text}{pad}{ticks}")
    } else {
        escape_text(text).replace('\n', "  \n")
    };
    if m.highlight.is_some() {
        s = format!("<mark>{s}</mark>");
    }
    if m.underline {
        s = format!("<u>{s}</u>");
    }
    if m.strike {
        s = format!("~~{s}~~");
    }
    if m.italic {
        s = format!("*{s}*");
    }
    if m.bold {
        s = format!("**{s}**");
    }
    if let Some(href) = &m.link {
        s = format!("[{s}]({})", link_target(&r.link(href)));
    }
    s
}

/// Link targets with spaces or parentheses go in angle brackets.
fn link_target(t: &str) -> String {
    if t.contains([' ', '(', ')', '<', '>']) {
        format!("<{}>", t.replace('<', "%3C").replace('>', "%3E"))
    } else {
        t.to_string()
    }
}

/// Backslash-escapes characters that Markdown would treat as syntax. (`|` is
/// only special inside tables; `table` escapes it there, code spans included.)
fn escape_text(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    for c in t.chars() {
        if matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '~' | '$') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A paragraph that starts like a heading, list or quote would turn into
/// one; escape that first character.
fn escape_line_start(text: &str) -> String {
    let t = text.trim_start();
    let starts_block = t.starts_with('#')
        || t.starts_with("- ")
        || t.starts_with("+ ")
        || t == "-"
        || t.starts_with("---")
        || t.starts_with("===")
        || {
            let digits = t.chars().take_while(char::is_ascii_digit).count();
            digits > 0 && (t[digits..].starts_with(". ") || t[digits..].starts_with(") "))
        };
    if !starts_block {
        return text.to_string();
    }
    let indent = text.len() - t.len();
    let mut out = text[..indent].to_string();
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 {
        out.push_str(&t[..digits]);
        out.push('\\');
        out.push_str(&t[digits..]);
    } else {
        out.push('\\');
        out.push_str(t);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BlobRef;

    struct R;
    impl Resolver for R {
        fn blob(&mut self, hash: &str, name: Option<&str>) -> Option<String> {
            Some(format!("assets/{}", name.unwrap_or(&hash[..8])))
        }
        fn link(&mut self, href: &str) -> String {
            href.replace("pim://note/", "../")
        }
    }

    fn sp(t: &str) -> Span {
        Span::plain(t)
    }
    fn m(t: &str, f: impl FnOnce(&mut Marks)) -> Span {
        let mut marks = Marks::default();
        f(&mut marks);
        Span { text: t.into(), marks }
    }

    #[test]
    fn full_document() {
        let doc = RichDoc {
            blocks: vec![
                Block::Heading { level: 2, content: vec![sp("Trip plan")] },
                Block::Paragraph {
                    content: vec![
                        sp("Bring "),
                        m("tent ", |m| m.bold = true),
                        sp("and "),
                        m("gps", |m| m.code = true),
                        sp(", see "),
                        m("Camping", |m| m.link = Some("pim://note/abc".into())),
                        sp(" and "),
                        m("site", |m| m.link = Some("https://example.com/a (b)".into())),
                        sp(". 5*3 = [15]"),
                    ],
                },
                Block::Check { indent: 0, checked: false, content: vec![sp("Pack food")] },
                Block::Check { indent: 1, checked: true, content: vec![sp("Book site")] },
                Block::Numbered { indent: 0, content: vec![sp("Drive")] },
                Block::Numbered { indent: 1, content: vec![sp("Gas")] },
                Block::Numbered { indent: 0, content: vec![sp("Hike")] },
                Block::Quote { content: vec![sp("Leave no trace")] },
                Block::Code { language: None, text: "a ``` b\nc".into() },
                Block::Table {
                    header_row: true,
                    col_widths: vec![None, None],
                    rows: vec![vec![vec![sp("Day")], vec![sp("Miles")]], vec![vec![sp("Sat")], vec![sp("6|7")]]],
                },
                Block::Image { blob: BlobRef("0123456789abcdef".into()), alt: "map".into(), width: None },
                Block::File { blob: BlobRef("ff".repeat(32)), name: "permit.pdf".into() },
                Block::Paragraph { content: vec![sp("# not a heading")] },
                Block::Paragraph { content: vec![sp("1. not a list")] },
                Block::Paragraph {
                    content: vec![m("marked", |m| {
                        m.underline = true;
                        m.highlight = Some("#ff0".into());
                        m.italic = true;
                    })],
                },
                Block::Divider,
                Block::Math { tex: "e = mc^2".into() },
            ],
        };
        let md = to_markdown(&doc, &mut R);
        let expected = "\
## Trip plan

Bring **tent** and `gps`, see [Camping](../abc) and [site](<https://example.com/a %28b%29>). 5\\*3 = \\[15\\]

- [ ] Pack food
  - [x] Book site
1. Drive
   1. Gas
2. Hike

> Leave no trace

````
a ``` b
c
````

| Day | Miles |
| --- | --- |
| Sat | 6\\|7 |

![map](assets/01234567)

[permit.pdf](assets/permit.pdf)

\\# not a heading

1\\. not a list

*<u><mark>marked</mark></u>*

---

$$
e = mc^2
$$
";
        // the link target with parens: we percent-encode nothing but angle
        // brackets, so fix up the expectation for the plain form
        let expected = expected.replace("%28b%29", "(b)");
        assert_eq!(md, expected, "\n--- got ---\n{md}");
    }
}
