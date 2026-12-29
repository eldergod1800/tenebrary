// SPDX-License-Identifier: GPL-3.0-or-later
// Edits an item's text line by line, as on the phone: only text is sent, and
// the core keeps each line's formatting. Tables, pictures and the like are
// shown and stay as they are.
import { alone, call, changed, follow, get, refresh, settled, writing } from "./app.js"
import { merge } from "./merge.js"
import { h, icon, toast } from "./ui.js"

const KINDS = [["paragraph", "Text"], ["heading", "Heading"], ["bullet", "Bullet"], ["numbered", "Number"], ["check", "Checkbox"], ["quote", "Quote"], ["code", "Code"]]
const LISTS = ["bullet", "numbered", "check"]
const signature = item => JSON.stringify([item.title, item.blocks])

export async function editor(id, { title: titled, placeholder = "Start writing…" } = {}) {
    let item = await get("note_blocks", id)
    let rows = [], seen = signature(item), edits = 0, saved = 0, timer, dropped = false
    const urls = []   // decrypted pictures, given back on closing
    let closed = false

    const title = h("textarea", { class: "title", rows: 1, placeholder: titled, "aria-label": "Title", oninput: () => { title.value = title.value.replace(/\n/g, " "); grow(title); touch() },
        onkeydown: e => { if (e.key === "Enter") { e.preventDefault(); if (rows[0]?.editable) edit(rows[0], 0); else insert(0) } } })
    const lines = h("div", { class: "lines" })
    const file = h("input", { type: "file", hidden: true, onchange: attach })
    const kind = h("select", { "aria-label": "Kind of line", onchange: () => { const r = active; if (!r) return; r.kind = kind.value; r.level ??= 2; touch(); draw(r); edit(r) } }, ...KINDS.map(([v, t]) => h("option", { value: v }, t)))
    let active = null
    const view = h("div", { class: "editor" }, titled ? title : null, h("div", { class: "strip" }, kind,
        h("button", { onclick: () => file.click() }, "Attach a file"), file), lines,
        h("button", { class: "end", "aria-label": "Write at the end", onclick: () => { const l = rows.at(-1); l?.editable && !l.text ? edit(l) : insert(rows.length) } }))

    function grow(t) { t.style.height = "auto"; t.style.height = t.scrollHeight + "px" }
    function touch() {
        edits++
        writing()
        clearTimeout(timer)
        timer = setTimeout(() => save().catch(e => toast(e.message, 8000)), 700)
    }

    function load() {
        rows = item.blocks.map(b => ({ ...b }))
        if (titled) title.value = item.title
        if (!rows.length) rows.push(fresh("paragraph"))
        redraw()
        if (titled) requestAnimationFrame(() => grow(title))
    }
    const fresh = (k, more = {}) => ({ i: -1, kind: k, text: "", editable: true, spans: [], indent: 0, checked: false, ...more })

    function redraw() {
        active = null
        lines.replaceChildren(...rows.map(r => { r.view = h("div", {}); draw(r); return r.view }))
        number()
    }
    function number() {
        const n = []
        for (const r of rows) {
            if (r.kind !== "numbered") { n.length = 0; continue }
            n.length = Math.min(n.length, r.indent + 1)
            n[r.indent] = (n[r.indent] ?? 0) + 1
            const m = r.view?.querySelector(".mark")   // no view yet: numbered when it gets one
            if (m) m.textContent = n[r.indent] + "."
        }
    }

    function draw(r) {
        r.view.className = "line " + (r.kind === "check" ? "tickable" : r.kind) + (r.checked ? " ticked" : "") + (r.kind === "heading" ? " h" + (r.level ?? 2) : "")
        r.view.style.marginInlineStart = (r.indent ?? 0) * 24 + "px"
        const mark = r.kind === "check" ? h("button", { class: "check", role: "checkbox", "aria-checked": String(r.checked), "aria-label": r.text, onclick: () => { r.checked = !r.checked; draw(r); touch() } }, r.checked ? icon("done") : null)
            : r.kind === "bullet" ? h("span", { class: "mark" }, "•") : r.kind === "numbered" ? h("span", { class: "mark" }) : null
        if (!r.editable) { r.view.replaceChildren(fixed(r)); return }
        const shown = h("div", { class: "text", tabindex: 0, onclick: e => { if (!e.target.closest("a")) edit(r, place(e)) }, onfocus: e => { if (e.target === e.currentTarget && e.target.matches(":focus-visible")) edit(r) } }, ...pieces(r))
        if (!r.text) shown.append(h("span", { class: "faint" }, rows.length === 1 ? placeholder : "\u200b"))
        r.view.replaceChildren(...[mark, shown].filter(Boolean))
        if (r.kind === "numbered") number()
    }

    /// Where in the line it was clicked.
    function place(e) {
        const p = document.caretPositionFromPoint?.(e.clientX, e.clientY)
        const node = p?.offsetNode ?? document.caretRangeFromPoint?.(e.clientX, e.clientY)?.startContainer
        const at = p?.offset ?? document.caretRangeFromPoint?.(e.clientX, e.clientY)?.startOffset
        if (node?.nodeType !== 3) return undefined
        const range = document.createRange()
        range.setStart(e.currentTarget, 0)
        range.setEnd(node, at)
        return range.toString().length
    }

    function pieces(r) {
        const out = []
        let at = 0
        for (const s of r.spans ?? []) {
            if (s.end > r.text.length) break
            if (s.start > at) out.push(r.text.slice(at, s.start))
            const words = r.text.slice(s.start, s.end)
            const e = s.link ? link(s.link, words) : h("span", {}, words)
            for (const m of ["bold", "italic", "underline", "strike", "code"]) if (s[m]) e.classList.add("m-" + m)
            out.push(e)
            at = s.end
        }
        out.push(r.text.slice(at))
        return out
    }

    function link(to, words) {
        const inside = /^pim:\/\/(\w+)\/([0-9a-f-]{36})$/.exec(to), blob = /^pim-blob:([0-9a-f]{64})/.exec(to)
        if (inside) return h("a", { href: "#", onclick: e => { e.preventDefault(); follow(inside[1], inside[2]) } }, words)
        if (blob) return h("a", { href: "#", onclick: e => { e.preventDefault(); download(blob[1], words) } }, words)
        if (!/^(https?|mailto):/i.test(to)) return h("span", {}, words)
        return h("a", { href: to, target: "_blank", rel: "noopener noreferrer", title: to }, words)
    }

    // ── what can't be edited here ──

    function fixed(r) {
        if (r.kind === "file") return h("button", { class: "attached", onclick: () => download(r.blob, r.text) }, icon("file"), r.text, h("span", { class: "faint" }, "Save"))
        if (r.kind === "divider") return h("hr")
        if (r.kind === "image") {
            const box = h("button", { class: "picture" }, r.text ? `Picture: ${r.text}` : "Picture")
            const blob = r.image?.split("/").pop()
            const look = async () => {
                look.done = true
                try {
                    const bytes = await call("file", blob)
                    if (closed) return
                    const url = URL.createObjectURL(new Blob([bytes]))
                    urls.push(url)
                    box.replaceChildren(h("img", { src: url, alt: r.text }))
                } catch (e) { box.textContent = `Picture: ${e.message}`; look.done = false }
            }
            box.onclick = () => { if (!look.done) look() }
            new IntersectionObserver((seen, o) => { if (seen.some(s => s.isIntersecting)) { o.disconnect(); if (!look.done) look() } }).observe(box)
            return box
        }
        return h("div", { class: "fixed" }, ...clean(new DOMParser().parseFromString(r.html ?? "", "text/html").body))
    }
    /// Copies text and table structure only: no attributes, no other tags.
    function clean(from) {
        const ok = ["TABLE", "TBODY", "THEAD", "TR", "TD", "TH", "P", "BR", "B", "STRONG", "I", "EM", "U", "S", "CODE", "PRE", "UL", "OL", "LI", "SPAN"]
        return [...from.childNodes].flatMap(n => n.nodeType === 3 ? [n.data] : n.nodeType !== 1 || ["STYLE", "SCRIPT"].includes(n.tagName) ? [] : ok.includes(n.tagName) ? [h(n.tagName.toLowerCase(), {}, ...clean(n))] : clean(n))
    }

    async function download(blob, name) {
        try {
            const url = URL.createObjectURL(new Blob([await call("file", blob)], { type: "application/octet-stream" }))
            h("a", { href: url, download: name || "file" }).click()
            setTimeout(() => URL.revokeObjectURL(url), 60000)
        } catch (e) { toast(e.message) }
    }

    async function attach() {
        const f = file.files[0]
        file.value = ""
        if (!f) return
        if (f.size > 50 * 2 ** 20) return toast("That file is too big. The limit is 50 MB.")
        const after = active
        try {
            const a = JSON.parse(await call("add_file", new Uint8Array(await f.arrayBuffer()), f.name))
            const at = after && rows.includes(after) ? rows.indexOf(after) + 1 : rows.length
            const r = fresh("file", { editable: false, text: a.name, blob: a.blob, view: h("div", {}) })
            rows.splice(at, 0, r)
            lines.insertBefore(r.view, lines.children[at] ?? null)
            draw(r)
            touch()
        } catch (e) { toast(e.message) }
    }

    // ── writing ──

    function insert(at, r = fresh("paragraph")) {
        r.view = h("div", {})
        rows.splice(at, 0, r)
        lines.insertBefore(r.view, lines.children[at] ?? null)
        draw(r)
        touch()
        edit(r, 0)
    }

    function edit(r, at) {
        const t = h("textarea", { rows: 1, value: r.text, "aria-label": "Line" })
        active = r
        kind.value = KINDS.some(k => k[0] === r.kind) ? r.kind : "paragraph"
        t.oninput = () => {
            const parts = r.kind === "code" ? [t.value] : t.value.split("\n")
            if (parts.length > 1) return split(r, parts)
            r.text = t.value
            grow(t)
            touch()
        }
        t.onblur = () => { if (r.view.contains(t)) { r.view.classList.remove("writing"); draw(r) } }
        t.onkeydown = e => {
            const n = rows.indexOf(r), start = t.selectionStart === 0 && t.selectionEnd === 0
            if (e.key === "Enter" && !e.shiftKey && r.kind !== "code" && !e.isComposing) {
                e.preventDefault()
                if (LISTS.includes(r.kind) && !r.text) { r.kind = "paragraph"; r.indent = 0; touch(); draw(r); return edit(r, 0) }
                split(r, [t.value.slice(0, t.selectionStart), t.value.slice(t.selectionEnd)])
            } else if (e.key === "Backspace" && start) {
                if (r.kind !== "paragraph") { e.preventDefault(); r.kind = "paragraph"; r.indent = 0; touch(); draw(r); edit(r, 0) }
                else if (n > 0 && rows[n - 1].editable) { e.preventDefault(); const p = rows[n - 1], end = p.text.length; p.text += r.text; remove(n); touch(); edit(p, end) }
                else if (n > 0 && !r.text) { e.preventDefault(); remove(n); touch() }
            } else if (e.key === "Tab" && LISTS.includes(r.kind)) {
                e.preventDefault()
                r.indent = Math.max(0, Math.min(8, (r.indent ?? 0) + (e.shiftKey ? -1 : 1)))
                r.view.style.marginInlineStart = r.indent * 24 + "px"
                number()
                touch()
            } else if (e.key === "ArrowUp" && t.selectionStart === 0 && rows[n - 1]?.editable) { e.preventDefault(); edit(rows[n - 1]) }
            else if (e.key === "ArrowDown" && t.selectionEnd === t.value.length && rows[n + 1]?.editable) { e.preventDefault(); edit(rows[n + 1], 0) }
        }
        r.view.classList.add("writing")
        r.view.querySelector(".text, textarea")?.replaceWith(t)
        t.focus()
        at = Math.min(at ?? t.value.length, t.value.length)
        t.setSelectionRange(at, at)
        grow(t)
    }

    function remove(n) {
        const [r] = rows.splice(n, 1)
        r.view.remove()
        number()
    }

    /// The first part stays, the others become lines of their own.
    function split(r, [first, ...rest]) {
        const n = rows.indexOf(r)
        r.text = first
        const next = LISTS.includes(r.kind) ? r.kind : "paragraph"
        rest.forEach((text, k) => {
            const x = fresh(next, { text, indent: r.indent ?? 0, from: r.i >= 0 ? r.i : r.from })
            x.view = h("div", {})
            rows.splice(n + 1 + k, 0, x)
            r.view.parentNode.insertBefore(x.view, rows[n + k].view.nextSibling)
            draw(x)
        })
        r.view.classList.remove("writing")
        draw(r)
        touch()
        edit(rows[n + rest.length], rest.length > 1 ? undefined : 0)
    }

    // ── saving ──

    const packed = () => rows.map(({ i, kind, text, checked, level, indent, blob, from }) => ({ i, kind, text, checked, level, indent, blob, from }))
    /// An empty line made only to write on isn't a change.
    const blank = () => item.blocks.length === 0 && rows.length === 1 && rows[0].i < 0 && !rows[0].text && (!titled || title.value === item.title)

    function save() {
        clearTimeout(timer)
        if (saved === edits || dropped) return Promise.resolve()
        return alone(async () => {
            if (saved === edits || dropped) return
            const now = edits, sent = [...rows]
            if (blank()) { saved = now; settled(); return }
            const did = await call("save_note_blocks", id, titled ? title.value.trim() : item.title, JSON.stringify(packed()))
            // From here on the lines are known by their new places.
            const moved = new Map(sent.map((r, k) => [r.i, k]).filter(([i]) => i >= 0))
            for (const r of rows) if (!sent.includes(r) && r.from !== undefined) r.from = moved.get(r.from)
            sent.forEach((r, k) => { r.i = k; delete r.from })
            saved = now
            item = await get("note_blocks", id)
            seen = signature(item)
            item.blocks.forEach((b, k) => { const r = sent[k]; if (r && r.text === b.text) { r.spans = b.spans; r.html = b.html; if (r !== active || !r.view.classList.contains("writing")) draw(r) } })
            if (did === "true") { changed(); refresh() } else settled()
        })
    }

    /// After a sync, with nothing else going on: another device may have
    /// changed this item.
    async function fresher() {
        const now = await get("note_blocks", id)
        if (signature(now) === seen || dropped) return
        if (!now.id || now.deleted) toast(now.id ? "This was moved to the trash on another device." : "This was deleted on another device.", 8000)
        if (!now.id) {
            if (saved !== edits && !blank()) {   // written here meanwhile: keep it
                const name = `${(titled ? title.value : item.title) || "Untitled"} (deleted on another device)`, copy = await call("create_item", "note", name)
                await call("save_note_blocks", copy, name, JSON.stringify(packed().map(b => ({ ...b, i: -1, from: undefined }))))
                changed()
            }
            dropped = true
            return
        }
        const writing = active && active.view.classList.contains("writing") ? active : null
        if (titled && title.value === item.title) { title.value = now.title; grow(title) }
        rows = merge(rows, item.blocks, now.blocks, writing)
        item = now
        seen = signature(now)
        if (!rows.length) rows.push(fresh("paragraph"))
        // The line being written stays as it is, cursor and all.
        for (const r of rows) if (r !== writing) { r.view ??= h("div", {}); draw(r) }
        for (const old of [...lines.children]) if (!rows.some(r => r.view === old)) old.remove()
        const at = rows.indexOf(writing)
        rows.forEach((r, k) => { if (k < at) lines.insertBefore(r.view, writing.view); else if (k > at) lines.append(r.view) })
        number()
    }

    load()
    return {
        view, get item() { return item }, save, refresh: fresher,
        dirty: () => !dropped && saved !== edits && !blank(),
        drop: () => { dropped = true; clearTimeout(timer) },
        close: () => { closed = true; for (const u of urls) URL.revokeObjectURL(u) },
        start: () => { if (titled) grow(title); if (!item.blocks.length && !item.title) titled === "Title" ? title.focus() : edit(rows[0], 0) },
    }
}
