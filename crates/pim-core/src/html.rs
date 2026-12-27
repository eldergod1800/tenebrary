//! Rich documents ⇄ HTML.
//!
//! Native rich-text editors speak HTML: Qt's `QTextDocument` (desktop) and
//! Compose rich-text editors (Android) both import and export it. This module
//! is the one place that maps between that HTML and [`RichDoc`], so every
//! editor stores exactly the same model.
//!
//! [`to_html`] writes plain, editor-friendly HTML. [`from_html`] accepts
//! ordinary HTML and the dialect Qt writes back (inline `style` attributes,
//! `-qt-list-indent`, `class="checked"` list items, quote blocks written as
//! 40px side margins, headings that repeat their own bold/size as spans).

use ego_tree::NodeRef;
use scraper::{Html, Node};

use crate::model::{BlobRef, Block, Inline, Marks, RichDoc, Span, FILE_MARK, FILE_SCHEME};
use crate::store::is_hash;

/// Pages nested deeper than this are read as plain text: the reader works
/// its way down by recursion, and would run out of stack.
const MAX_DEPTH: usize = 256;

/// URL scheme for attachments inside editor HTML (served by the app's image
/// provider, e.g. `image://pim/<hash>` in Qt). Set by the caller.
pub struct HtmlOptions<'a> {
    /// Prefix put before a blob hash to make an `<img src>`.
    pub image_prefix: &'a str,
    /// Importers: `<img src>` as written in the file → blob hash already
    /// stored in the vault. When set, images not in the map are left out
    /// (the importer counts them) instead of becoming broken references.
    pub image_sources: Option<&'a std::collections::HashMap<String, String>>,
    /// Editor: a paperclip before the names of attached files, so they don't
    /// look like web links. Reading drops it again.
    pub file_mark: bool,
}

impl Default for HtmlOptions<'_> {
    fn default() -> Self {
        HtmlOptions { image_prefix: "image://pim/", image_sources: None, file_mark: false }
    }
}

/// Named highlight colors other apps write (`<mark data-color="green">`).
fn highlight_color(name: Option<&str>) -> String {
    match name.unwrap_or("yellow") {
        "green" => "#c8f7c5",
        "blue" => "#c6e2ff",
        "pink" => "#ffd1e6",
        "purple" => "#e2d1ff",
        "red" => "#ffc9c9",
        "orange" => "#ffe0b2",
        c if c.starts_with('#') => return c.to_string(),
        _ => "#fff59d",
    }
    .to_string()
}

// ───────────────────────────── writing ─────────────────────────────

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\n' => o.push_str("<br />"),
            c => o.push(c),
        }
    }
    o
}

/// Links that run code when opened. Browsers ignore spaces and control
/// characters in the scheme, so this does, too.
fn runs_code(href: &str) -> bool {
    let start: String = href.chars().filter(|c| *c > ' ' && !c.is_control()).take(11).collect::<String>().to_ascii_lowercase();
    ["javascript:", "vbscript:", "data:"].iter().any(|s| start.starts_with(s))
}

fn esc_attr(s: &str) -> String {
    esc(s).replace("<br />", "&#10;")
}

/// Only safe CSS values pass through (colors, font names, sizes).
fn css_safe(v: &str) -> bool {
    !v.is_empty()
        && v.len() < 80
        && v.chars().all(|c| c.is_alphanumeric() || " #-_.,()%".contains(c))
}

fn write_inline(out: &mut String, inline: &Inline) {
    for span in inline {
        let m = &span.marks;
        let mut style = String::new();
        if m.bold {
            style.push_str("font-weight:700;");
        }
        if m.italic {
            style.push_str("font-style:italic;");
        }
        let deco: Vec<&str> = [(m.underline, "underline"), (m.strike, "line-through")]
            .iter()
            .filter(|(on, _)| *on)
            .map(|(_, d)| *d)
            .collect();
        if !deco.is_empty() {
            style.push_str(&format!("text-decoration:{};", deco.join(" ")));
        }
        if m.code {
            style.push_str("font-family:'monospace';");
        } else if let Some(f) = m.font.as_deref().filter(|f| css_safe(f)) {
            style.push_str(&format!("font-family:'{f}';"));
        }
        if let Some(s) = m.size.filter(|s| *s > 0.0 && *s < 400.0) {
            style.push_str(&format!("font-size:{s}pt;"));
        }
        if let Some(c) = m.color.as_deref().filter(|c| css_safe(c)) {
            style.push_str(&format!("color:{c};"));
        }
        if let Some(c) = m.highlight.as_deref().filter(|c| css_safe(c)) {
            style.push_str(&format!("background-color:{c};"));
        }
        let text = esc(&span.text);
        let body = if style.is_empty() { text } else { format!("<span style=\"{style}\">{text}</span>") };
        match &m.link {
            Some(href) if !runs_code(href) => out.push_str(&format!("<a href=\"{}\">{body}</a>", esc_attr(href))),
            _ => out.push_str(&body),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum ListKind {
    Bullet,
    Numbered,
}

fn list_info(b: &Block) -> Option<(ListKind, u8)> {
    match b {
        Block::Bullet { indent, .. } | Block::Check { indent, .. } => Some((ListKind::Bullet, *indent)),
        Block::Numbered { indent, .. } => Some((ListKind::Numbered, *indent)),
        _ => None,
    }
}

/// Writes a run of list blocks as nested `<ul>/<ol>`.
fn write_list(out: &mut String, items: &[&Block]) {
    // Stack of open lists: (kind, indent).
    let mut stack: Vec<(ListKind, u8)> = Vec::new();
    for item in items {
        let (kind, indent) = list_info(item).expect("only list blocks");
        // close deeper lists, or a same-level list of another kind
        while let Some(&(k, i)) = stack.last() {
            if i > indent || (i == indent && k != kind) {
                out.push_str(if k == ListKind::Bullet { "</li></ul>" } else { "</li></ol>" });
                stack.pop();
            } else {
                break;
            }
        }
        match stack.last() {
            Some(&(_, i)) if i == indent => out.push_str("</li>"),
            _ => {
                // open lists until we reach this indent (missing levels get opened too)
                let start = stack.last().map(|&(_, i)| i + 1).unwrap_or(0);
                for lvl in start..=indent {
                    out.push_str(if kind == ListKind::Bullet { "<ul>" } else { "<ol>" });
                    stack.push((kind, lvl));
                    if lvl < indent {
                        out.push_str("<li>");
                    }
                }
            }
        }
        match item {
            Block::Check { checked, content, .. } => {
                out.push_str(if *checked { "<li class=\"checked\">" } else { "<li class=\"unchecked\">" });
                write_inline(out, content);
            }
            Block::Bullet { content, .. } | Block::Numbered { content, .. } => {
                out.push_str("<li>");
                write_inline(out, content);
            }
            _ => unreachable!(),
        }
    }
    while let Some((k, _)) = stack.pop() {
        out.push_str(if k == ListKind::Bullet { "</li></ul>" } else { "</li></ol>" });
    }
}

/// Body HTML (no `<html>` wrapper) for an editor.
pub fn to_html(doc: &RichDoc, opts: &HtmlOptions) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < doc.blocks.len() {
        let b = &doc.blocks[i];
        if list_info(b).is_some() {
            let start = i;
            while i < doc.blocks.len() && list_info(&doc.blocks[i]).is_some() {
                i += 1;
            }
            let items: Vec<&Block> = doc.blocks[start..i].iter().collect();
            write_list(&mut out, &items);
            out.push('\n');
            continue;
        }
        match b {
            Block::Paragraph { content } => {
                out.push_str("<p>");
                write_inline(&mut out, content);
                out.push_str("</p>");
            }
            Block::Heading { level, content } => {
                let l = (*level).clamp(1, 6);
                out.push_str(&format!("<h{l}>"));
                write_inline(&mut out, content);
                out.push_str(&format!("</h{l}>"));
            }
            Block::Quote { content } | Block::Callout { content, .. } => {
                out.push_str("<blockquote><p>");
                write_inline(&mut out, content);
                out.push_str("</p></blockquote>");
            }
            Block::Code { text, .. } => {
                out.push_str("<pre>");
                out.push_str(&esc(text).replace("<br />", "\n"));
                out.push_str("</pre>");
            }
            Block::Divider => out.push_str("<hr />"),
            Block::Table { header_row, rows, .. } => {
                out.push_str("<table border=\"1\" cellspacing=\"0\" cellpadding=\"4\">");
                for (r, row) in rows.iter().enumerate() {
                    out.push_str("<tr>");
                    let tag = if r == 0 && *header_row { "th" } else { "td" };
                    for cell in row {
                        out.push_str(&format!("<{tag}>"));
                        write_inline(&mut out, cell);
                        out.push_str(&format!("</{tag}>"));
                    }
                    out.push_str("</tr>");
                }
                out.push_str("</table>");
            }
            // Never a path to some other file.
            Block::Image { blob, alt, .. } if !is_hash(&blob.0) => out.push_str(&format!("<p>{}</p>", esc(alt))),
            Block::Image { blob, alt, width } => {
                out.push_str(&format!(
                    "<p><img src=\"{}{}\" alt=\"{}\"",
                    opts.image_prefix,
                    esc_attr(&blob.0),
                    esc_attr(alt)
                ));
                if let Some(w) = width {
                    out.push_str(&format!(" width=\"{w}\""));
                }
                out.push_str(" /></p>");
            }
            Block::File { blob, name } => {
                out.push_str(&format!(
                    "<p><a href=\"{FILE_SCHEME}{}\">{}{}</a></p>",
                    esc_attr(&blob.0),
                    if opts.file_mark { FILE_MARK } else { "" },
                    esc(name)
                ));
            }
            Block::Embed { link } if runs_code(link) => out.push_str(&format!("<p>{}</p>", esc(link))),
            Block::Embed { link } => {
                out.push_str(&format!("<p><a href=\"{}\">{}</a></p>", esc_attr(link), esc(link)));
            }
            Block::Math { tex } => out.push_str(&format!("<pre>{}</pre>", esc(tex).replace("<br />", "\n"))),
            Block::Diagram { source } => {
                out.push_str(&format!("<pre>{}</pre>", esc(source).replace("<br />", "\n")))
            }
            Block::Chart { .. } => {} // rendered as an image by the app, not editable as text
            Block::Bullet { .. } | Block::Numbered { .. } | Block::Check { .. } => unreachable!("handled above"),
        }
        out.push('\n');
        i += 1;
    }
    out
}

// ───────────────────────────── reading ─────────────────────────────

/// Parsed inline CSS that matters to us.
#[derive(Default)]
struct Css {
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    font: Option<String>,
    size: Option<f32>,
    color: Option<String>,
    highlight: Option<String>,
    margin_top: Option<f32>,
    margin_left: Option<f32>,
    margin_right: Option<f32>,
    list_indent: Option<u8>,
}

fn px(v: &str) -> Option<f32> {
    v.trim().trim_end_matches("px").trim().parse().ok()
}

fn parse_css(style: &str) -> Css {
    let mut c = Css::default();
    for decl in style.split(';') {
        let Some((k, v)) = decl.split_once(':') else { continue };
        let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
        match k.as_str() {
            "font-weight" => {
                c.bold = Some(match v {
                    "bold" | "bolder" => true,
                    n => n.parse::<u32>().map(|n| n >= 600).unwrap_or(false),
                })
            }
            "font-style" => c.italic = Some(v == "italic" || v == "oblique"),
            "text-decoration" => {
                c.underline = Some(v.contains("underline"));
                c.strike = Some(v.contains("line-through"));
            }
            "font-family" => {
                let first = v.split(',').next().unwrap_or("").trim().trim_matches(['\'', '"']);
                if !first.is_empty() {
                    c.font = Some(first.to_string());
                }
            }
            "font-size" => {
                if let Some(n) = v.strip_suffix("pt").and_then(|n| n.trim().parse().ok()) {
                    c.size = Some(n);
                } else if let Some(n) = v.strip_suffix("px").and_then(|n| n.trim().parse::<f32>().ok()) {
                    c.size = Some(n * 0.75);
                }
            }
            "color" => c.color = Some(v.to_ascii_lowercase()),
            "background-color" => c.highlight = Some(v.to_ascii_lowercase()),
            "margin-top" => c.margin_top = px(v),
            "margin-left" => c.margin_left = px(v),
            "margin-right" => c.margin_right = px(v),
            "-qt-list-indent" => c.list_indent = v.parse().ok(),
            _ => {}
        }
    }
    c
}

fn is_mono(font: &str) -> bool {
    let f = font.to_ascii_lowercase();
    f == "monospace" || f.contains("mono") || f.contains("courier") || f == "consolas"
}

fn apply_css(m: &mut Marks, css: &Css) {
    if let Some(b) = css.bold {
        m.bold = b;
    }
    if let Some(i) = css.italic {
        m.italic = i;
    }
    if let Some(u) = css.underline {
        m.underline = u;
    }
    if let Some(s) = css.strike {
        m.strike = s;
    }
    if let Some(f) = &css.font {
        if is_mono(f) {
            m.code = true;
            m.font = None;
        } else {
            m.font = Some(f.clone());
        }
    }
    if let Some(s) = css.size {
        m.size = Some(s);
    }
    if let Some(c) = &css.color {
        m.color = Some(c.clone());
    }
    if let Some(h) = &css.highlight {
        m.highlight = if h == "transparent" { None } else { Some(h.clone()) };
    }
}

/// One piece of a paragraph: running text, or an image that splits it.
enum Piece {
    Text(Span),
    Image(Block),
}

struct Reader<'o> {
    opts: &'o HtmlOptions<'o>,
}

type N<'a> = NodeRef<'a, Node>;

fn tag(n: N<'_>) -> Option<&str> {
    match n.value() {
        Node::Element(e) => Some(e.name()),
        _ => None,
    }
}

fn attr<'a>(n: N<'a>, name: &str) -> Option<&'a str> {
    match n.value() {
        Node::Element(e) => e.attr(name),
        _ => None,
    }
}

impl Reader<'_> {
    fn inline(&self, n: N, marks: &Marks, in_link: bool, out: &mut Vec<Piece>) {
        match n.value() {
            Node::Text(t) => {
                let s = t.text.replace(['\u{2028}', '\u{2029}'], "\n");
                if !s.is_empty() {
                    out.push(Piece::Text(Span { text: s, marks: marks.clone() }));
                }
            }
            Node::Element(e) => {
                let mut m = marks.clone();
                let mut link = in_link;
                match e.name() {
                    "br" => {
                        out.push(Piece::Text(Span { text: "\n".into(), marks: marks.clone() }));
                        return;
                    }
                    "img" => {
                        if let Some(b) = self.image(n) {
                            out.push(Piece::Image(b));
                        }
                        return;
                    }
                    "b" | "strong" => m.bold = true,
                    "i" | "em" => m.italic = true,
                    "u" | "ins" => m.underline = true,
                    "s" | "del" | "strike" => m.strike = true,
                    "code" | "tt" | "kbd" => m.code = true,
                    "mark" => m.highlight = Some(highlight_color(e.attr("data-color"))),
                    "input" => return, // task-list checkboxes are read by the list item
                    "a" => {
                        if let Some(h) = e.attr("href") {
                            m.link = Some(h.to_string());
                            link = true;
                        }
                    }
                    "style" | "script" | "head" | "title" => return,
                    _ => {}
                }
                if let Some(style) = e.attr("style") {
                    let css = parse_css(style);
                    apply_css(&mut m, &css);
                }
                if link {
                    // Editors paint links with their own underline + color;
                    // those are presentation, not the user's formatting.
                    m.underline = false;
                    m.color = None;
                }
                for c in n.children() {
                    self.inline(c, &m, link, out);
                }
            }
            _ => {}
        }
    }

    fn image(&self, n: N) -> Option<Block> {
        let src = attr(n, "src")?;
        let hash = match self.opts.image_sources {
            Some(map) => map.get(src)?.as_str(),
            None => src.strip_prefix(self.opts.image_prefix).filter(|h| is_hash(h))?,
        };
        Some(Block::Image {
            blob: BlobRef(hash.to_string()),
            alt: attr(n, "alt").unwrap_or("").to_string(),
            width: attr(n, "width").and_then(|w| w.trim_end_matches("px").parse().ok()),
        })
    }

    /// Inline content of `n`, with images split out. List items skip nested lists.
    fn pieces(&self, n: N, skip_lists: bool) -> Vec<Piece> {
        let mut out = Vec::new();
        let base = match attr(n, "style") {
            Some(s) => {
                let mut m = Marks::default();
                apply_css(&mut m, &parse_css(s));
                m
            }
            None => Marks::default(),
        };
        for c in n.children() {
            if skip_lists && matches!(tag(c), Some("ul" | "ol")) {
                continue;
            }
            self.inline(c, &base, false, &mut out);
        }
        out
    }

    fn block(&self, n: N, out: &mut Vec<Block>, list_depth: u8) {
        let Some(name) = tag(n) else {
            if matches!(n.value(), Node::Document | Node::Fragment) {
                return self.children(n, out, list_depth);
            }
            if let Node::Text(t) = n.value() {
                if !t.text.trim().is_empty() {
                    out.push(Block::Paragraph { content: vec![Span::plain(t.text.to_string())] });
                }
            }
            return;
        };
        match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = name[1..].parse().unwrap_or(1);
                let mut content = text_only(self.pieces(n, false));
                for s in &mut content {
                    // the heading style itself, not user formatting
                    s.marks.bold = false;
                    s.marks.size = None;
                }
                out.push(Block::Heading { level, content: merge(content) });
            }
            "p" | "div" if has_block_children(n) => self.children(n, out, list_depth),
            "p" | "div" => {
                let css = attr(n, "style").map(parse_css).unwrap_or_default();
                let quote = css.margin_left.unwrap_or(0.0) >= 30.0 && css.margin_right.unwrap_or(0.0) >= 30.0;
                self.paragraph(self.pieces(n, false), quote, out);
            }
            "blockquote" => {
                let mut inner = Vec::new();
                self.children(n, &mut inner, list_depth);
                for b in inner {
                    out.push(match b {
                        Block::Paragraph { content } => Block::Quote { content },
                        other => other,
                    });
                }
            }
            "pre" => {
                // Qt writes one <pre> per line; a new block starts with a top margin.
                let css = attr(n, "style").map(parse_css).unwrap_or_default();
                let prev_is_pre = n.prev_siblings().find(|s| tag(*s).is_some()).and_then(tag) == Some("pre");
                let continues = prev_is_pre && css.margin_top == Some(0.0);
                match out.last_mut() {
                    Some(Block::Code { text, .. }) if continues => {
                        text.push('\n');
                        text.push_str(&n_text(n));
                    }
                    _ => {
                        // <pre><code class="language-rust"> (Markdown renderers, Notesnook)
                        let language = n
                            .children()
                            .find(|c| tag(*c) == Some("code"))
                            .and_then(|c| attr(c, "class"))
                            .and_then(|cl| cl.split_whitespace().find_map(|x| x.strip_prefix("language-")))
                            .map(str::to_string);
                        let mut text = n_text(n);
                        if text.ends_with('\n') {
                            text.pop();
                        }
                        out.push(Block::Code { language, text })
                    }
                }
            }
            "hr" => out.push(Block::Divider),
            "img" => out.extend(self.image(n)),
            "ul" | "ol" => {
                let css = attr(n, "style").map(parse_css).unwrap_or_default();
                let indent = css.list_indent.map(|i| i.saturating_sub(1)).unwrap_or(list_depth);
                let numbered = name == "ol";
                let task_list = attr(n, "data-type") == Some("taskList")
                    || attr(n, "class").is_some_and(|c| c.split_whitespace().any(|x| x == "contains-task-list" || x == "checklist"));
                for li in n.children().filter(|c| tag(*c) == Some("li")) {
                    let mut content = merge(text_only(self.pieces(li, true)));
                    // Qt pretty-prints a newline before a nested list.
                    if let Some(last) = content.last_mut() {
                        let t = last.text.trim_end_matches(['\n', '\r']).len();
                        last.text.truncate(t);
                        if last.text.is_empty() {
                            content.pop();
                        }
                    }
                    let class = attr(li, "class").unwrap_or("");
                    // A checkbox <input> in the item, not inside a nested list.
                    let input = li
                        .descendants()
                        .filter(|d| !d.ancestors().take_while(|a| a.id() != li.id()).any(|a| matches!(tag(a), Some("ul" | "ol"))))
                        .find(|d| tag(*d) == Some("input") && attr(*d, "type") == Some("checkbox"));
                    let checked = if class.split_whitespace().any(|c| c == "checked") {
                        Some(true)
                    } else if class.split_whitespace().any(|c| c == "unchecked") {
                        Some(false)
                    } else if let Some(v) = attr(li, "data-checked") {
                        Some(v == "true")
                    } else if let Some(i) = input {
                        Some(attr(i, "checked").is_some())
                    } else if task_list || class.split_whitespace().any(|c| c == "task-list-item") {
                        Some(false)
                    } else {
                        None
                    };
                    if let Some(first) = content.first_mut() {
                        if checked.is_some() {
                            // "[ ] " left after the checkbox in some renderers
                            let t = first.text.trim_start().to_string();
                            first.text = t;
                        }
                    }
                    out.push(if let Some(checked) = checked {
                        Block::Check { indent, checked, content }
                    } else if numbered {
                        Block::Numbered { indent, content }
                    } else {
                        Block::Bullet { indent, content }
                    });
                    for sub in li.children().filter(|c| matches!(tag(*c), Some("ul" | "ol"))) {
                        self.block(sub, out, indent + 1);
                    }
                }
            }
            "table" => out.push(self.table(n)),
            "html" | "body" | "section" | "article" | "main" | "tbody" | "thead" | "center" | "figure" | "header"
            | "footer" | "aside" | "nav" | "details" => {
                self.children(n, out, list_depth)
            }
            "head" | "style" | "script" | "meta" | "title" | "input" | "template" | "noscript" | "iframe" | "object"
            | "embed" | "svg" | "canvas" | "form" | "button" | "select" | "textarea" => {}
            _ => self.paragraph(self.pieces(n, false), false, out),
        }
    }

    fn children(&self, n: N, out: &mut Vec<Block>, list_depth: u8) {
        for c in n.children() {
            self.block(c, out, list_depth);
        }
    }

    fn paragraph(&self, pieces: Vec<Piece>, quote: bool, out: &mut Vec<Block>) {
        let mut cur: Inline = Vec::new();
        let flush = |cur: &mut Inline, out: &mut Vec<Block>| {
            let content = merge(std::mem::take(cur));
            if content.iter().all(|s| s.text.trim().is_empty()) && !out.is_empty() {
                return;
            }
            out.push(if quote { Block::Quote { content } } else { Block::Paragraph { content } });
        };
        // Files and pictures are blocks of their own: text typed on the same
        // line goes before or after them.
        let mut had_image = pieces.iter().any(|p| matches!(p, Piece::Image(_)));
        let mut file: Option<String> = None; // the file whose name is being read
        for p in pieces {
            let hash = match &p {
                Piece::Text(s) => s.marks.link.as_deref().and_then(|l| l.strip_prefix(FILE_SCHEME)).map(str::to_string),
                _ => None,
            };
            if let (Some(hash), Piece::Text(s)) = (&hash, &p) {
                if file.as_ref() == Some(hash) {
                    // the same name goes on in another style
                    if let Some(Block::File { name, .. }) = out.last_mut() {
                        name.push_str(&s.text);
                    }
                    continue;
                }
                if s.text.trim().is_empty() {
                    continue;
                }
                if cur.iter().any(|s| !s.text.trim().is_empty()) {
                    flush(&mut cur, out);
                }
                cur.clear();
                out.push(Block::File { blob: BlobRef(hash.clone()), name: s.text.trim_start_matches(FILE_MARK).to_string() });
                (file, had_image) = (Some(hash.clone()), true);
                continue;
            }
            file = None;
            match p {
                Piece::Text(s) => cur.push(s),
                Piece::Image(img) => {
                    if cur.iter().any(|s| !s.text.trim().is_empty()) {
                        flush(&mut cur, out);
                    }
                    cur.clear();
                    out.push(img);
                }
            }
        }
        if !had_image || cur.iter().any(|s| !s.text.trim().is_empty()) {
            // keep empty paragraphs (blank lines the user typed), except after images
            flush(&mut cur, out);
        }
    }

    fn table(&self, n: N) -> Block {
        let mut rows: Vec<Vec<Inline>> = Vec::new();
        let mut header_row = false;
        // Rows in document order, directly in the table or in its
        // thead/tbody/tfoot, never from a table nested in a cell.
        let mut trs = Vec::new();
        for c in n.children() {
            match tag(c) {
                Some("tr") => trs.push(c),
                Some("thead" | "tbody" | "tfoot") => trs.extend(c.children().filter(|r| tag(*r) == Some("tr"))),
                _ => {}
            }
        }
        for (r, tr) in trs.into_iter().enumerate() {
            let mut row = Vec::new();
            let mut all_th = true;
            for cell in tr.children().filter(|c| matches!(tag(*c), Some("td" | "th"))) {
                if tag(cell) != Some("th") {
                    all_th = false;
                }
                // a cell may hold several <p>; join them with newlines
                let mut content: Inline = Vec::new();
                let mut first = true;
                let block_kids = has_block_children(cell);
                if block_kids {
                    for p in cell.children().filter(|c| tag(*c).is_some()) {
                        if !first {
                            content.push(Span::plain("\n"));
                        }
                        first = false;
                        content.extend(text_only(self.pieces(p, false)));
                    }
                } else {
                    content = text_only(self.pieces(cell, false));
                }
                row.push(merge(content));
            }
            // Qt writes <th> back as a <td> holding a centered, bold paragraph.
            let qt_header = tr
                .children()
                .filter(|c| matches!(tag(*c), Some("td" | "th")))
                .all(|cell| {
                    let ps: Vec<_> = cell.children().filter(|c| tag(*c) == Some("p")).collect();
                    !ps.is_empty() && ps.iter().all(|p| attr(*p, "align") == Some("center"))
                });
            let all_bold = row.iter().flatten().all(|s| s.marks.bold || s.text.trim().is_empty());
            if r == 0 && !row.is_empty() && (all_th || (qt_header && all_bold)) {
                header_row = true;
            }
            rows.push(row);
        }
        if header_row {
            for cell in rows.first_mut().into_iter().flatten() {
                for s in cell {
                    s.marks.bold = false; // <th> is bold by style, not by the user
                }
            }
        }
        let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        Block::Table { header_row, col_widths: vec![None; cols], rows }
    }
}

fn has_block_children(n: N) -> bool {
    n.children().any(|c| {
        matches!(
            tag(c),
            Some("p" | "div" | "ul" | "ol" | "table" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "pre" | "blockquote" | "hr")
        )
    })
}

fn n_text(n: N) -> String {
    let mut s = String::new();
    for d in n.descendants() {
        match d.value() {
            Node::Text(t) => s.push_str(&t.text),
            Node::Element(e) if e.name() == "br" => s.push('\n'),
            _ => {}
        }
    }
    s.replace(['\u{2028}', '\u{2029}'], "\n")
}

fn text_only(pieces: Vec<Piece>) -> Inline {
    pieces
        .into_iter()
        .filter_map(|p| match p {
            Piece::Text(s) => Some(s),
            Piece::Image(_) => None,
        })
        .collect()
}

/// Joins neighbouring spans that have the same marks; drops empty ones.
fn merge(spans: Inline) -> Inline {
    let mut out: Inline = Vec::new();
    for s in spans {
        if s.text.is_empty() {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.marks == s.marks => last.text.push_str(&s.text),
            _ => out.push(s),
        }
    }
    out
}

/// Parses editor HTML into a document.
///
/// `default_font` is the editor's base font family: spans that merely repeat
/// it (Qt writes the base font into every span after some operations) do not
/// become a font mark.
pub fn from_html(html: &str, opts: &HtmlOptions, default_font: Option<&str>) -> RichDoc {
    let doc = Html::parse_document(html);
    let reader = Reader { opts };
    let mut blocks = Vec::new();
    if tree_depth(&doc) > MAX_DEPTH {
        return RichDoc { blocks: plain_text(&doc) };
    }
    reader.block(doc.tree.root(), &mut blocks, 0);
    // A trailing empty paragraph is just the editor's last line.
    while matches!(blocks.last(), Some(Block::Paragraph { content }) if content.is_empty()) {
        blocks.pop();
    }
    if let Some(df) = default_font {
        strip_font(&mut blocks, df);
    }
    RichDoc { blocks }
}

/// How deeply the elements of a page are nested (counted without recursion).
pub fn depth(html: &str) -> usize {
    tree_depth(&Html::parse_document(html))
}

/// The text of a page, a paragraph per piece (without recursion).
fn plain_text(doc: &Html) -> Vec<Block> {
    let hidden = |n: N| n.parent().and_then(tag).is_some_and(|t| matches!(t, "style" | "script" | "title"));
    doc.tree
        .root()
        .descendants()
        .filter(|n| !hidden(*n))
        .filter_map(|n| match n.value() {
            Node::Text(t) if !t.text.trim().is_empty() => Some(Block::Paragraph { content: vec![Span::plain(t.text.trim().to_string())] }),
            _ => None,
        })
        .collect()
}

fn tree_depth(doc: &Html) -> usize {
    use ego_tree::iter::Edge;
    let (mut now, mut max) = (0usize, 0usize);
    for e in doc.tree.root().traverse() {
        match e {
            Edge::Open(_) => {
                now += 1;
                max = max.max(now);
            }
            Edge::Close(_) => now -= 1,
        }
    }
    max
}

fn strip_font(blocks: &mut [Block], df: &str) {
    let fix = |i: &mut Inline| {
        for s in i.iter_mut() {
            if s.marks.font.as_deref().is_some_and(|f| f.eq_ignore_ascii_case(df)) {
                s.marks.font = None;
            }
        }
        let merged = merge(std::mem::take(i));
        *i = merged;
    };
    for b in blocks {
        match b {
            Block::Paragraph { content }
            | Block::Heading { content, .. }
            | Block::Bullet { content, .. }
            | Block::Numbered { content, .. }
            | Block::Check { content, .. }
            | Block::Quote { content }
            | Block::Callout { content, .. } => fix(content),
            Block::Table { rows, .. } => rows.iter_mut().flatten().for_each(fix),
            _ => {}
        }
    }
}

/// Full standalone HTML page (used by HTML export).
pub fn to_html_page(title: &str, body: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\">\
<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:; style-src 'unsafe-inline'\"><title>{}</title>\n<style>\n\
body{{font-family:system-ui,sans-serif;max-width:48rem;margin:2rem auto;padding:0 1rem;line-height:1.5}}\n\
img{{max-width:100%}}table{{border-collapse:collapse}}td,th{{border:1px solid #888;padding:.3rem .5rem}}\n\
blockquote{{border-left:3px solid #888;margin-left:0;padding-left:1rem;color:#555}}\n\
pre{{background:#f4f4f4;padding:.6rem;overflow:auto}}li.checked{{list-style:'☒ '}}li.unchecked{{list-style:'☐ '}}\n\
</style></head><body>\n<h1>{}</h1>\n{}</body></html>\n",
        esc(title),
        esc(title),
        body
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> HtmlOptions<'static> {
        HtmlOptions::default()
    }

    fn sp(t: &str) -> Span {
        Span::plain(t)
    }

    fn marked(t: &str, f: impl FnOnce(&mut Marks)) -> Span {
        let mut m = Marks::default();
        f(&mut m);
        Span { text: t.into(), marks: m }
    }

    fn sample() -> RichDoc {
        RichDoc {
            blocks: vec![
                Block::Heading { level: 2, content: vec![sp("Plan")] },
                Block::Paragraph {
                    content: vec![
                        sp("a "),
                        marked("bold", |m| m.bold = true),
                        sp(" "),
                        marked("red serif", |m| {
                            m.color = Some("#ff0000".into());
                            m.font = Some("Serif".into());
                            m.size = Some(18.0);
                            m.underline = true;
                        }),
                        sp(" "),
                        marked("link", |m| m.link = Some("pim://note/x".into())),
                        sp(" "),
                        marked("code", |m| m.code = true),
                        sp(" <&>"),
                    ],
                },
                Block::Check { indent: 0, checked: false, content: vec![sp("todo")] },
                Block::Check { indent: 0, checked: true, content: vec![sp("done")] },
                Block::Bullet { indent: 0, content: vec![sp("b1")] },
                Block::Bullet { indent: 1, content: vec![sp("nested")] },
                Block::Numbered { indent: 0, content: vec![sp("one")] },
                Block::Numbered { indent: 0, content: vec![sp("two")] },
                Block::Quote { content: vec![sp("quoted")] },
                Block::Code { language: None, text: "fn x() {\n  1 < 2\n}".into() },
                Block::Divider,
                Block::Table {
                    header_row: true,
                    col_widths: vec![None, None],
                    rows: vec![vec![vec![sp("h1")], vec![sp("h2")]], vec![vec![sp("c1")], vec![sp("c2")]]],
                },
                Block::Image { blob: BlobRef("ab".repeat(32)), alt: "pic".into(), width: Some(300) },
                Block::File { blob: BlobRef("def".into()), name: "doc.pdf".into() },
            ],
        }
    }

    #[test]
    fn no_links_that_run_code_and_no_paths_as_pictures() {
        for bad in ["javascript:alert(1)", " JavaScript:x", "java\nscript:x", "\u{1}javascript:x", "vbscript:x", "data:text/html,x"] {
            let doc = RichDoc { blocks: vec![
                Block::Paragraph { content: vec![marked("text", |m| m.link = Some(bad.into()))] },
                Block::Embed { link: bad.into() },
            ] };
            let html = to_html(&doc, &opts());
            assert!(!html.contains("href") && html.contains("text"), "{html}");
        }
        for good in ["https://a.b", "mailto:a@b.c", "pim://note/x", "file:///x", "tel:1", "#top", "notes/data.html"] {
            let doc = RichDoc { blocks: vec![Block::Paragraph { content: vec![marked("t", |m| m.link = Some(good.into()))] }] };
            assert!(to_html(&doc, &opts()).contains(&format!("href=\"{good}\"")), "{good}");
        }
        let path = "../../../../etc/x.png";
        assert!(from_html(&format!("<p>a<img src=\"{path}\"><img src=\"{}{path}\"></p>", opts().image_prefix), &opts(), None)
            .blocks.iter().all(|b| !matches!(b, Block::Image { .. })));
        let doc = RichDoc { blocks: vec![Block::Image { blob: BlobRef(path.into()), alt: "pic".into(), width: None }] };
        let html = to_html(&doc, &opts());
        assert!(!html.contains("etc") && html.contains("pic"), "{html}");
        assert!(to_html_page("t", "b").contains("default-src 'none'"));
    }

    #[test]
    fn deep_nesting_keeps_the_text() {
        let deep = |n: usize| format!("{}<b>words</b>{}", "<div>".repeat(n), "</div>".repeat(n));
        // The size of a small thread on a phone. Debug builds need several
        // times the stack for the same page, so they get more.
        let stack = if cfg!(debug_assertions) { 4 << 20 } else { 1 << 20 };
        std::thread::Builder::new().stack_size(stack).spawn(move || {
            for n in [100, 240, 300, 5_000] {
                let doc = from_html(&deep(n), &opts(), None);
                assert_eq!(doc.blocks.len(), 1, "{n}");
                assert!(to_html(&doc, &opts()).contains("words"), "{n}");
            }
        }).unwrap().join().unwrap();
    }

    #[test]
    fn roundtrip_own_html() {
        let doc = sample();
        let html = to_html(&doc, &opts());
        let back = from_html(&html, &opts(), None);
        assert_eq!(back, doc, "\nHTML was:\n{html}");
    }

    /// Writes the sample as HTML for the Qt round-trip probe
    /// (`cargo test -p pim-core write_qt_probe_input -- --ignored`).
    #[test]
    #[ignore]
    fn write_qt_probe_input() {
        let dir = std::env::var("PIM_PROBE_DIR").expect("PIM_PROBE_DIR");
        std::fs::write(format!("{dir}/sample.html"), to_html(&sample(), &opts())).unwrap();
    }

    /// The sample, after Qt loaded it into a QTextDocument and wrote it back,
    /// must parse to the same document.
    #[test]
    fn survives_qt_roundtrip() {
        let html = include_str!("../tests/fixtures/qt_roundtrip_sample.html");
        let back = from_html(html, &opts(), Some("Sans Serif"));
        let want = sample();
        for (i, (a, b)) in back.blocks.iter().zip(want.blocks.iter()).enumerate() {
            assert_eq!(a, b, "block {i}");
        }
        assert_eq!(back.blocks.len(), want.blocks.len());
    }

    #[test]
    fn script_and_attribute_injection_is_escaped() {
        let doc = RichDoc {
            blocks: vec![Block::Paragraph {
                content: vec![marked("<script>alert(1)</script>", |m| {
                    m.link = Some("\" onclick=\"x".into());
                    m.color = Some("red;}</style><script>".into());
                })],
            }],
        };
        let html = to_html(&doc, &opts());
        assert!(!html.contains("<script>"));
        assert!(!html.contains("\" onclick"));
        assert!(!html.contains("</style>"));
    }

    #[test]
    fn reads_qt_markdown_conversion() {
        let html = include_str!("../tests/fixtures/qt_from_markdown.html");
        let doc = from_html(html, &opts(), Some("Sans Serif"));
        let b = &doc.blocks;
        assert_eq!(b[0], Block::Heading { level: 1, content: vec![sp("Head")] });
        let Block::Paragraph { content } = &b[1] else { panic!("{:?}", b[1]) };
        // Qt repeats font-size 9pt on every span; that survives as a size mark
        // (it is real formatting in the document), but the base font is stripped.
        let texts: Vec<_> = content.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts.concat(), "Para bold it st code link");
        let bold = content.iter().find(|s| s.text == "bold").unwrap();
        assert!(bold.marks.bold && bold.marks.font.is_none());
        assert!(content.iter().find(|s| s.text == "it").unwrap().marks.italic);
        assert!(content.iter().find(|s| s.text == "st").unwrap().marks.strike);
        assert!(content.iter().find(|s| s.text == "code").unwrap().marks.code);
        let link = content.iter().find(|s| s.text == "link").unwrap();
        assert_eq!(link.marks.link.as_deref(), Some("pim://note/1"));
        assert!(!link.marks.underline && link.marks.color.is_none(), "link styling is not user formatting");

        assert!(matches!(&b[2], Block::Check { checked: false, indent: 0, content } if content[0].text == "todo"));
        assert!(matches!(&b[3], Block::Check { checked: true, .. }));
        assert!(matches!(&b[4], Block::Bullet { indent: 0, content } if content[0].text.trim() == "plain"));
        assert!(matches!(&b[5], Block::Bullet { indent: 1, content } if content[0].text == "nested"));
        assert!(matches!(&b[6], Block::Numbered { indent: 0, .. }));
        assert!(matches!(&b[7], Block::Numbered { indent: 0, .. }));
        assert!(matches!(&b[8], Block::Quote { content } if content[0].text == "quote"));
        // Qt turned the fenced code block into a monospace paragraph
        assert!(matches!(&b[9], Block::Paragraph { content } if content[0].marks.code));
        assert_eq!(b[10], Block::Divider);
        let Block::Table { rows, header_row, .. } = &b[11] else { panic!("{:?}", b[11]) };
        assert!(!header_row);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1][1][0].text, "2");
        assert_eq!(
            b[12],
            Block::Image { blob: BlobRef("ab".repeat(32)), alt: "alt".into(), width: None }
        );
        assert_eq!(b.len(), 13);
    }

    #[test]
    fn reads_qt_rich_styles() {
        let html = include_str!("../tests/fixtures/qt_rich.html");
        let doc = from_html(html, &opts(), None);
        let Block::Paragraph { content } = &doc.blocks[0] else { panic!() };
        assert_eq!(content[0], sp("x "));
        let m = &content[1].marks;
        assert_eq!(content[1].text, "styled");
        assert_eq!(m.color.as_deref(), Some("#ff0000"));
        assert_eq!(m.highlight.as_deref(), Some("#ffff00"));
        assert_eq!(m.font.as_deref(), Some("Serif"));
        assert_eq!(m.size, Some(18.0));
        assert!(m.underline);
        assert!(matches!(&doc.blocks[1], Block::Table { rows, .. } if rows.len() == 2));
    }

    #[test]
    fn table_with_thead_keeps_header_first() {
        let doc = from_html(
            "<table><thead><tr><th>A</th><th>B</th></tr></thead><tbody><tr><td>1</td><td>2</td></tr><tr><td>3</td><td>4</td></tr></tbody></table>",
            &opts(),
            None,
        );
        let Block::Table { header_row, rows, .. } = &doc.blocks[0] else { panic!("{:?}", doc.blocks) };
        assert!(header_row);
        let cells: Vec<String> = rows.iter().map(|r| r.iter().map(|c| c.iter().map(|s| s.text.as_str()).collect::<String>()).collect::<Vec<_>>().join(",")).collect();
        assert_eq!(cells, vec!["A,B", "1,2", "3,4"]);
    }

    #[test]
    fn missing_list_levels_and_kind_changes() {
        let doc = RichDoc {
            blocks: vec![
                Block::Bullet { indent: 0, content: vec![sp("a")] },
                Block::Numbered { indent: 0, content: vec![sp("b")] },
                Block::Bullet { indent: 2, content: vec![sp("deep")] },
                Block::Bullet { indent: 0, content: vec![sp("c")] },
            ],
        };
        let html = to_html(&doc, &opts());
        let back = from_html(&html, &opts(), None);
        let kinds: Vec<_> = back
            .blocks
            .iter()
            .map(|b| match b {
                Block::Bullet { indent, content } => format!("b{indent}:{}", content.first().map(|s| s.text.as_str()).unwrap_or("")),
                Block::Numbered { indent, content } => format!("n{indent}:{}", content[0].text),
                other => format!("{other:?}"),
            })
            .collect();
        assert_eq!(kinds, vec!["b0:a", "n0:b", "b1:", "b2:deep", "b0:c"], "{html}");
    }
}
