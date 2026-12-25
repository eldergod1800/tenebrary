// SPDX-License-Identifier: GPL-3.0-or-later
// Runs in the page when the user clips it (never by itself). Reads the page
// and returns plain, tidy HTML with only the elements a note can hold. It
// changes nothing in the page. `mode` is "article", "page" or "selection".
globalThis.tenebraryExtract = function (mode) {
  // Through the prototypes: a form's fields can hide a node's own properties.
  const getter = (proto, name) => { const g = Object.getOwnPropertyDescriptor(proto, name).get; return n => g.call(n); };
  const kids = getter(Node.prototype, "childNodes"), type = getter(Node.prototype, "nodeType");
  const textOf = getter(Node.prototype, "textContent"), nameOf = getter(Element.prototype, "localName");
  const connected = getter(Node.prototype, "isConnected");
  const attr = (e, n) => Element.prototype.getAttribute.call(e, n) || "";
  const find = (e, s) => Element.prototype.querySelector.call(e, s);
  const visible = e => !connected(e) || !Element.prototype.checkVisibility || Element.prototype.checkVisibility.call(e);

  const esc = s => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
  const absolute = u => { try { return new URL(u, document.baseURI).href; } catch { return ""; } };
  const webLink = u => { const a = u && !u.startsWith("#") ? absolute(u) : ""; return /^(https?|mailto):/.test(a) && a.length <= 4096 ? a.replace(/ /g, "%20") : ""; };

  const MARKS = { b: "strong", strong: "strong", i: "em", em: "em", cite: "em", dfn: "em", var: "em", u: "u", ins: "u",
    s: "s", del: "s", strike: "s", code: "code", kbd: "code", samp: "code", tt: "code", mark: "mark" };
  const SKIP = new Set("script style noscript template iframe object embed svg canvas button select textarea input option datalist dialog audio head title link meta math map portal".split(" "));
  const AROUND = new Set(["nav", "footer", "aside"]); // left out of whole pages
  const BLOCK = new Set("address article aside blockquote body center dd details div dl dt fieldset figcaption figure footer form h1 h2 h3 h4 h5 h6 header hr html legend li main nav ol p pre section summary table tbody td tfoot th thead tr ul video".split(" "));
  const MAX_NEST = 60;
  const pictures = [];

  function picture(e) {
    let url = e.currentSrc || attr(e, "src");
    if (!url || (url.startsWith("data:") && url.length < 1000)) // a placeholder until it's scrolled to
      url = attr(e, "data-src") || attr(e, "data-original") || (attr(e, "data-srcset") || attr(e, "srcset")).split(",").pop().trim().split(/\s+/)[0] || url;
    url = url && absolute(url);
    const box = connected(e) ? Element.prototype.getBoundingClientRect.call(e) : null;
    const width = Math.round((box && box.width) || parseInt(attr(e, "width")) || e.naturalWidth || 0);
    if (!url || (width && width < 32)) return ""; // icons and tracking pixels
    const src = "clip-" + pictures.length;
    pictures.push({ src, url });
    return `<img src="${src}" alt="${esc(attr(e, "alt").slice(0, 300))}"${width ? ` width="${Math.min(width, 640)}"` : ""}>`;
  }

  // ── running text ──
  // runs: [{text, marks: [tag…], href}]; pictures inside go to `after`.
  class Text {
    constructor(after) { this.runs = []; this.after = after; }
    add(text, marks, href) {
      text = text.replace(/[ \t\r\n\f\u200b]+/g, " ");
      const last = this.runs[this.runs.length - 1];
      if (text.startsWith(" ") && (!last || /[ \n]$/.test(last.text))) text = text.slice(1);
      if (text) this.runs.push({ text, marks, href });
    }
    brk() { if (this.runs.length) this.runs.push({ text: "\n", marks: [], href: "" }); }
    html() {
      const r = this.runs;
      while (r.length && !r[r.length - 1].text.trim()) r.pop();
      while (r.length && !r[0].text.trim()) r.shift();
      if (!r.length) return "";
      r[r.length - 1].text = r[r.length - 1].text.trimEnd();
      let out = "";
      for (const x of r) {
        if (x.text === "\n") { out += "<br>"; continue; }
        let h = esc(x.text);
        for (const m of x.marks) h = `<${m}>${h}</${m}>`;
        out += x.href ? `<a href="${esc(x.href)}">${h}</a>` : h;
      }
      this.runs = [];
      return out;
    }
  }

  function inside(n, marks, href) {
    const m = MARKS[nameOf(n)];
    if (m && !marks.includes(m)) marks = [...marks, m];
    if (nameOf(n) === "a") href = webLink(attr(n, "href")) || href;
    return [marks, href];
  }

  // Everything below `node` as running text; blocks become line breaks.
  function inline(node, text, marks, href, nest, skipLists) {
    for (const n of kids(node)) {
      if (type(n) === 3) { text.add(textOf(n), marks, href); continue; }
      if (type(n) !== 1) continue;
      const name = nameOf(n);
      if (SKIP.has(name) || !visible(n) || (skipLists && (name === "ul" || name === "ol"))) continue;
      if (name === "br") { text.brk(); continue; }
      if (name === "img") { const p = picture(n); if (p) text.after.push(p); continue; }
      if (nest > MAX_NEST) { text.add(textOf(n), marks, href); continue; }
      const block = BLOCK.has(name), before = text.runs.length;
      if (block && before && text.runs[before - 1].text !== "\n") text.brk();
      inline(n, text, ...inside(n, marks, href), nest + 1, skipLists);
      if (block && text.runs.length > before && text.runs[text.runs.length - 1].text !== "\n") text.brk();
    }
  }
  const inlineHtml = (node, after, nest, skipLists) => { const t = new Text(after); inline(node, t, [], "", nest, skipLists); return t.html(); };

  function list(node, after, nest) {
    const tag = nameOf(node) === "ol" ? "ol" : "ul";
    let out = "";
    for (const li of kids(node)) {
      if (type(li) !== 1 || SKIP.has(nameOf(li)) || !visible(li)) continue;
      const box = find(li, "input[type=checkbox]");
      let sub = "";
      if (nest < 12) for (const x of li.querySelectorAll?.(":scope > ul, :scope > ol, :scope > * > ul, :scope > * > ol") || []) sub += list(x, after, nest + 1);
      const own = nameOf(li) === "ul" || nameOf(li) === "ol" ? "" : inlineHtml(li, after, nest, nest < 12);
      if (nameOf(li) === "ul" || nameOf(li) === "ol") { out += nest < 12 ? `<li>${list(li, after, nest + 1)}</li>` : ""; continue; }
      if (own || sub) out += `<li${box ? ` class="${box.checked ? "checked" : "unchecked"}"` : ""}>${own}${sub}</li>`;
    }
    return out && `<${tag}>${out}</${tag}>`;
  }

  function table(node, after, nest) {
    const rows = [];
    for (const tr of node.rows || []) {
      if (!visible(tr)) continue;
      const cells = [...tr.cells].map(c => { const h = nameOf(c) === "th"; return `<${h ? "th" : "td"}>${inlineHtml(c, after, nest, false)}</${h ? "th" : "td"}>`; });
      if (cells.length) rows.push(cells);
    }
    return rows.length ? `<table>${rows.map(r => `<tr>${r.join("")}</tr>`).join("")}</table>` : "";
  }
  // used for the page's layout, not for data
  const layoutTable = t => attr(t, "role") === "presentation" || !!find(t, "table, h1, h2, h3, article") || ![...(t.rows || [])].some(r => r.cells.length > 1);

  // ── blocks ──
  function blocks(node, out, tag, marks, href, nest, whole) {
    let text = new Text([]);
    const flush = () => {
      const h = text.html(), after = text.after;
      if (h) out.push(tag === "blockquote" ? `<blockquote><p>${h}</p></blockquote>` : `<p>${h}</p>`);
      out.push(...after);
      text = new Text([]);
    };
    const walk = (parent, marks, href, nest) => {
      for (const n of kids(parent)) {
        if (type(n) === 3) { text.add(textOf(n), marks, href); continue; }
        if (type(n) !== 1) continue;
        const name = nameOf(n);
        if (SKIP.has(name) || !visible(n) || (whole && AROUND.has(name))) continue;
        if (nest > MAX_NEST) { text.add(textOf(n), marks, href); continue; }
        const after = [];
        if (name === "br") text.brk();
        else if (name === "img") { flush(); const p = picture(n); if (p) out.push(p); }
        else if (name === "hr") { flush(); out.push("<hr>"); }
        else if (/^h[1-6]$/.test(name)) { flush(); const h = inlineHtml(n, after, nest, false); if (h) out.push(`<${name}>${h}</${name}>`); out.push(...after); }
        else if (name === "pre") {
          flush();
          const code = find(n, "code"), lang = ((code && attr(code, "class")) + " " + attr(n, "class")).match(/\blang(?:uage)?-([\w+#-]{1,30})/);
          const t = (n.innerText || textOf(n)).replace(/\s+$/, "");
          if (t) out.push(`<pre><code${lang ? ` class="language-${esc(lang[1])}"` : ""}>${esc(t)}</code></pre>`);
        }
        else if (name === "ul" || name === "ol") { flush(); out.push(list(n, after, 0), ...after); }
        else if (name === "table" && !layoutTable(n)) { flush(); out.push(table(n, after, nest), ...after); }
        else if (name === "blockquote") { flush(); blocks(n, out, "blockquote", marks, href, nest + 1, whole); }
        else if (name === "video") { flush(); const v = webLink(n.currentSrc || attr(n, "src")); if (v) out.push(`<p><a href="${esc(v)}">Video</a></p>`); }
        else if (BLOCK.has(name)) { flush(); walk(n, ...inside(n, marks, href), nest + 1); flush(); }
        else walk(n, ...inside(n, marks, href), nest + 1); // inline, though it may hold blocks
      }
    };
    walk(node, marks, href, nest);
    flush();
  }
  function tidy(node, whole) {
    pictures.length = 0;
    const out = [];
    blocks(node, out, "p", [], "", 0, whole);
    return out.filter(Boolean).join("\n");
  }

  // The picture above a story often sits outside its text, where Readability
  // doesn't look: the first big one near the headline, unless it's in already.
  function leadPicture() {
    const file = u => { const m = decodeURIComponent(u.replace(/%(?![0-9a-f]{2})/gi, "")).match(/[^/?&=]+\.(?:jpe?g|png|webp|gif|avif)/gi); return m ? m[m.length - 1].toLowerCase() : u; };
    const box = e => Element.prototype.getBoundingClientRect.call(e);
    const heads = [...document.querySelectorAll("h1")].filter(visible), head = heads.find(h => h.closest("article, main, [role=main]")) || heads[0];
    if (!head) return "";
    const at = box(head).top;
    for (const e of document.querySelectorAll("img")) {
      const b = box(e);
      if (b.width < 300 || b.height < 150 || Math.abs(b.top - at) > 1200 || !visible(e) || e.closest("nav, aside, footer")) continue;
      if (e.closest("a[href]") && !e.closest("figure")) continue; // a teaser for another page
      const have = pictures.length, h = picture(e);
      if (!h) continue;
      const mine = pictures[have].url;
      if (!pictures.slice(0, have).some(p => p.url === mine || file(p.url) === file(mine))) return h;
      pictures.pop();
      return "";
    }
    return "";
  }

  let title = document.title || "", html = "", used = mode;
  if (mode === "selection") {
    const sel = getSelection(), box = document.createElement("div");
    for (let i = 0; sel && i < sel.rangeCount; i++) box.append(sel.getRangeAt(i).cloneContents());
    html = tidy(box, false);
  }
  if (mode === "article") {
    let found = null;
    try {
      const copy = document.cloneNode(true);
      // A heading boxed with a small link ("[edit]", "#") looks like clutter
      // to Readability: keep just the heading.
      for (const h of copy.querySelectorAll("div > h2, div > h3, div > h4, div > h5, div > h6")) {
        const box = h.parentElement;
        if (box.querySelectorAll("h1, h2, h3, h4, h5, h6").length === 1 && textOf(box).trim().length <= textOf(h).trim().length + 20 && !box.querySelector("img, p, ul, ol, table")) box.replaceWith(h);
      }
      found = new Readability(copy, { serializer: e => e, keepClasses: true }).parse();
    } catch { /* then the whole page */ }
    if (found && found.content && found.length > 250) {
      title = found.title || title;
      html = tidy(found.content, false);
      if (html) try { html = [leadPicture(), html].filter(Boolean).join("\n"); } catch { /* do without it */ }
    }
    if (!html) used = "page";
  }
  if (used === "page") html = tidy(document.querySelector("main, [role=main]") || document.body || document.documentElement, true);
  return { title, url: location.href, html, pictures, used };
};
