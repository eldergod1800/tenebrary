// SPDX-License-Identifier: GPL-3.0-or-later
// The browser version's screens. The vault lives in worker.js; this file only
// draws what it gets and sends back what you did. Text always goes in as
// text, never as HTML.
import { editor } from "./editor.js"
import { h, icon, toast, menu, ask, field, select, debounce, maker, FOLDER_COLORS } from "./ui.js"

const root = document.getElementById("root")
const keep = {   // survives between visits; nothing here says what's in the vault
    get: k => { try { return localStorage.getItem("tenebrary-" + k) ?? "" } catch { return "" } },
    set: (k, v) => { try { localStorage.setItem("tenebrary-" + k, v) } catch { /* private window */ } },
}

/// On the website: a made-up vault in this tab, without a server.
const demo = "demo" in document.documentElement.dataset

// ── the worker ──

let worker, asked = 0
const waiting = new Map()
function start() {
    worker = new Worker("worker.js", { type: "module" })
    worker.onmessage = ({ data }) => {
        const w = waiting.get(data.id)
        waiting.delete(data.id)
        if ("error" in data) w?.reject(Object.assign(new Error(data.error), { broken: data.broken }))
        else w?.resolve(data.value)
    }
    worker.onerror = () => { for (const w of waiting.values()) w.reject(new Error("Tenebrary couldn't start in this browser. It needs a current version.")); waiting.clear() }
}
export const call = (name, ...args) => new Promise((resolve, reject) => {
    waiting.set(++asked, { resolve, reject })
    worker.postMessage({ id: asked, name, args })
})
export const get = async (name, ...args) => JSON.parse(await call(name, ...args))

// Saving the open text and syncing never overlap: a sync may change what the
// text's line numbers refer to.
let turn = Promise.resolve()
export function alone(f) {
    const mine = turn.then(f)
    turn = mine.catch(() => {})
    return mine
}

// ── before signing in ──

const facts = () => h("div", { class: "facts" },
    h("div", {}, icon("lock"), h("div", {}, h("b", {}, "Your notes are decrypted here, in this browser tab"),
        h("p", {}, "The server sends your vault encrypted. Your password unlocks it on this device, and changes are encrypted again before they are sent."))),
    h("div", {}, icon("key"), h("div", {}, h("b", {}, "Your password isn't sent"),
        h("p", {}, "The server only gets a sign-in key made from it. That key can't unlock your notes. Nobody can reset a forgotten password, so keep it in a password manager."))),
    h("div", {}, icon("tab"), h("div", {}, h("b", {}, "Nothing readable is left behind"),
        h("p", {}, "Decrypted notes stay in this tab's memory. Lock or close the tab and they are gone. Only files you choose to save stay on this device."))),
    h("div", { class: "care" }, icon("eye"), h("div", {}, h("b", {}, "What to be careful about"),
        h("p", {}, "This page itself comes from the server, each time you open it. So use it only on a server you trust, and on a device you trust: browser extensions can read pages. The desktop and phone apps don't depend on the server for their code."))),
    h("details", {}, h("summary", {}, "The details"),
        h("ul", {},
            h("li", {}, "Your password goes through Argon2id (64 MB of memory by default), which makes guessing slow. A long password still matters: someone with a copy of the server's data can try guesses."),
            h("li", {}, "Notes, files and settings are encrypted with XChaCha20-Poly1305, which also detects any change to them."),
            h("li", {}, "The server can see your account name, when you sync, and how many items there are and how big. It can't see titles, text, tags or file names."),
            h("li", {}, "This browser remembers your account name, a random device number, how many changes it has sent, and your settings here."),
            h("li", {}, "Tenebrary has not had an independent security audit. Its source code is free software (GPL).")))) 

function gate(...inside) {
    root.className = "gate"
    root.replaceChildren(h("main", { class: "card" }, h("img", { src: "icon.svg", alt: "", width: 64, height: 64 }), ...inside))
}

function welcome() {
    gate(h("h1", {}, "Tenebrary"), h("p", { class: "lead" }, "Before you sign in: how your notes are protected here."), facts(),
        h("button", { class: "main", onclick: () => { keep.set("welcomed", "1"); signIn() } }, "Continue to sign in"))
}

function signIn(message = "") {
    const account = h("input", { name: "username", autocomplete: "username", required: true, value: keep.get("account"), autocapitalize: "none", spellcheck: false })
    const password = h("input", { name: "password", type: "password", autocomplete: "current-password", required: true })
    const error = h("p", { class: "error", role: "alert" }, message)
    const button = h("button", { class: "main" }, "Unlock")
    const form = h("form", {
        onsubmit: async e => {
            e.preventDefault()
            if (button.disabled) return
            button.disabled = true
            button.textContent = "Unlocking…"
            error.textContent = ""
            const slow = setTimeout(() => { button.textContent = "Getting your vault…" }, 2500)
            const typed = password.value
            try {
                if (!await onlyTab()) throw new Error("Tenebrary is already open in another tab of this browser. Use that one, or close it first.")
                await call("set_display", keep.get("clock24") === "1", 0)
                await call("sign_in", location.origin, account.value.trim(), typed, keep.get("device"))
                password.value = ""
                keep.set("account", account.value.trim())
                open()
            } catch (x) {
                error.textContent = x.message
                password.select()
            } finally {
                clearTimeout(slow)
                button.disabled = false
                button.textContent = "Unlock"
            }
        },
    }, field("Account", account), field("Vault password", password), error, button)
    gate(h("h1", {}, "Unlock Tenebrary"), h("p", { class: "lead" }, "Your vault is decrypted in this tab. The password isn't sent to the server."), form,
        h("details", { class: "more" }, h("summary", {}, "How your notes are protected here"), facts()),
        h("p", { class: "faint" }, "New to Tenebrary? Create your vault in the desktop or phone app first, and set up sync there."))
    ;(account.value ? password : account).focus()
}

let holding = false
/// One tab at a time may go on under this browser's device number.
const onlyTab = () => holding || new Promise(resolve => {
    navigator.locks.request("tenebrary", { ifAvailable: true }, lock => {
        holding = !!lock
        resolve(holding)
        return lock ? new Promise(() => {}) : undefined
    })
})

// ── syncing ──

let unsent = 0, syncing = false, timer = 0
const status = h("button", { class: "status", onclick: () => syncNow(true) })
function say(text, bad = false) {
    status.replaceChildren(icon(bad ? "alert" : "cloud"), h("span", {}, text))
    status.classList.toggle("bad", bad)
    status.title = text
}

/// While typing, before it's saved here; `settled` if nothing came of it.
export const writing = () => say("Saving…")
export const settled = () => { clearTimeout(timer); timer = setTimeout(syncNow, 300) }

/// After every change.
export function changed() {
    unsent++
    say("Saving…")
    clearTimeout(timer)
    timer = setTimeout(syncNow, 1200)
}

export async function syncNow(shown = false) {
    clearTimeout(timer)
    if (demo) {
        await page.editor?.save().catch(e => toast(e.message, 8000))
        unsent = 0
        return say("Only in this tab")
    }
    if (syncing) { timer = setTimeout(syncNow, 1000); return }
    syncing = true
    const before = unsent
    try {
        await page.editor?.save()
        const r = await alone(async () => {
            const r = await get("sync_now")
            keep.set("device", await call("device"))
            if (r.changed) await page.editor?.refresh()
            return r
        })
        const info = await get("sync_info")
        if (unsent === before && !info.pending) unsent = 0
        say(unsent ? "Saving…" : "Saved")
        if (r.changed) refresh()
        if (shown) toast(r.message)
        if (unsent) timer = setTimeout(syncNow, 1200)
    } catch (e) {
        const info = await get("sync_info").catch(() => ({}))
        say(unsent ? "Not saved to the server. Keep this tab open" : "Can't sync right now", true)
        if (info.needsSignIn) signInAgain(e.message)
        else if (shown) toast(e.message)
        if (!info.needsSignIn) timer = setTimeout(syncNow, 15000)
    } finally {
        syncing = false
    }
}

let asking = false
async function signInAgain(message) {
    if (asking) return
    asking = true
    const pw = await ask("Sign in again", message, { input: "password", ok: "Sign in" })
    asking = false
    if (!pw) return
    try {
        await call("sign_in_again", pw)
        syncNow(true)
    } catch (e) { toast(e.message, 8000) }
}

addEventListener("beforeunload", e => { if (!demo && (unsent || page.editor?.dirty())) e.preventDefault() })
// Shown again from the browser's memory after going "back": start clean.
addEventListener("pageshow", e => { if (e.persisted) location.reload() })
document.addEventListener("visibilitychange", () => { if (page.section) syncNow() })
setInterval(() => { if (page.section && !document.hidden) syncNow() }, 60000)

// ── locking ──

let used = Date.now(), cover = null
for (const e of ["pointerdown", "keydown", "wheel", "touchstart"]) addEventListener(e, () => { if (!cover) used = Date.now() }, { passive: true })
const lockAfter = () => Number(keep.get("lock") || 15)
setInterval(() => { if (!demo && page.section && lockAfter() && Date.now() - used > lockAfter() * 60000) lock(true) }, 10000)

/// Nobody was here for a while, but there are changes only this tab has:
/// covers everything until the password is typed.
function hide() {
    if (cover) return
    const password = h("input", { type: "password", autocomplete: "current-password", placeholder: "Vault password", "aria-label": "Vault password" }), error = h("p", { class: "error", role: "alert" })
    cover = h("dialog", { class: "cover", "aria-label": "Hidden", oncancel: e => e.preventDefault(), onclose: () => { if (cover) cover.showModal() } },
        h("form", { class: "inside", onsubmit: async e => {
            e.preventDefault()
            const typed = password.value
            password.value = error.textContent = ""
            try {
                if (await call("is_password", typed) !== "true") { error.textContent = "Wrong password."; return }
                const c = cover
                cover = null
                used = Date.now()
                c.remove()
            } catch (x) { error.textContent = x.message }
        } }, h("h2", {}, "Hidden"), h("p", {}, "Your last changes haven't reached the server yet, so Tenebrary keeps this tab open and locks it once they have. Don't close it."), password, error,
            h("div", { class: "buttons" }, h("button", { class: "main" }, "Show"))))
    document.body.append(cover)
    cover.showModal()
}

let locking = false
async function lock(idle = false) {
    if (locking) return
    locking = true
    if (demo) { worker.terminate(); location.reload(); return }
    await syncNow()
    if (unsent || page.editor?.dirty()) {
        // Locking now would lose them. Tried again until they are sent.
        if (idle) hide()
        if (idle || !await ask("Lock anyway?", "Your last changes haven't reached the server. If you lock now, they are lost.", { ok: "Lock and lose them", danger: true })) {
            locking = false
            return
        }
        unsent = 0
        page.editor?.drop()
    }
    await Promise.race([call("sign_out").catch(() => {}), new Promise(r => setTimeout(r, 4000))])
    worker.terminate()   // and with it everything decrypted
    page.section = ""
    location.reload()
}

// ── the main screen ──

const SECTIONS = [["note", "Notes"], ["memo", "Memos"], ["task", "To-dos"], ["habit", "Habits"], ["journal", "Journal"], ["date", "Dates"], ["trash", "Trash"]]
export const page = { section: "", scope: {}, query: "", id: "", editor: null }
let nav, band, tools, list, detail

function open() {
    root.className = "app"
    nav = h("nav", { "aria-label": "Sections" }, h("div", { class: "brand" }, h("img", { src: "icon.svg", alt: "", width: 28, height: 28 }), "Tenebrary"),
        ...SECTIONS.map(([id, name]) => h("button", { dataset: { id }, onclick: () => go(id) }, icon(id), h("span", {}, name))),
        h("div", { class: "grow" }), status,
        h("button", { onclick: settings }, icon("settings"), h("span", {}, "Settings")),
        h("button", { class: "lock", onclick: () => lock() }, icon(demo ? "habit" : "lock"), h("span", {}, demo ? "Start over" : "Lock")))
    band = h("header", {})
    tools = h("div", { class: "tools" })
    list = h("div", { class: "list" })
    detail = h("section", { class: "detail", "aria-label": "Details" })
    root.replaceChildren(nav, h("main", {}, band, tools, list), detail)
    say(demo ? "Only in this tab" : "Saved")
    unsent = 0
    if (!demo) keepDevice()
    return go("note")
}
const keepDevice = async () => keep.set("device", await call("device"))

async function go(section) {
    await closeDetail()
    page.section = section
    page.query = ""
    for (const b of nav.querySelectorAll("[data-id]")) b.setAttribute("aria-current", b.dataset.id === section ? "page" : "false")
    band.replaceChildren(h("h1", {}, SECTIONS.find(s => s[0] === section)[1]),
        h("button", { class: "icon phone", title: "Settings", onclick: settings }, icon("settings")),
        h("button", { class: "icon phone", title: demo ? "Start over" : "Lock", onclick: () => lock() }, icon(demo ? "habit" : "lock")))
    tools.replaceChildren()
    list.replaceChildren()
    list.className = "list " + section
    await views[section].tools?.()
    await refresh()
}

let drawn = 0
/// Draws the list again.
export async function refresh() {
    const mine = ++drawn
    const rows = await views[page.section].list()
    if (mine !== drawn) return   // something newer is on its way
    const at = list.scrollTop
    list.replaceChildren(...(rows.length ? rows : [h("p", { class: "empty" }, page.query ? "Nothing found." : views[page.section].empty)]))
    list.scrollTop = at
    mark()
    if (page.id && page.redraw) page.redraw()
}
const mark = () => { for (const r of list.querySelectorAll("[data-item]")) r.classList.toggle("selected", r.dataset.item === page.id) }

/// Does something, then shows the result.
async function act(...args) {
    try {
        const r = await call(...args)
        changed()
        await refresh()
        return r
    } catch (e) { toast(e.message) }
}

export async function closeDetail() {
    try { await page.editor?.save() } catch (e) { toast(e.message, 8000); throw e }
    page.editor?.close()
    page.editor = null
    page.redraw = null
    page.id = ""
    root.classList.remove("showing")
    detail?.replaceChildren(h("p", { class: "empty" }, "Nothing open"))
    if (list) mark()
}

async function show(section, id) {
    await closeDetail()
    page.id = id
    root.classList.add("showing")
    detail.scrollTop = 0
    mark()
    try {
        await details[section](id)
    } catch (e) {
        console.error(e)
        if (page.id !== id) return
        page.editor = null
        detail.replaceChildren(bar(id), h("p", { class: "empty", role: "alert" }, `This can't be shown here: ${e.message} It's unchanged; open it in the desktop or phone app.`))
    }
}

const search = () => h("input", { type: "search", placeholder: "Search", "aria-label": "Search", value: page.query, oninput: debounce(e => { page.query = e.target.value; refresh() }, 200) })
const adder = (placeholder, add) => h("form", {
    class: "add", onsubmit: async e => {
        e.preventDefault()
        const i = e.target.elements[0], text = i.value.trim()
        if (!text) return
        if (await add(text) !== undefined) i.value = ""
        i.focus()
    },
}, h("input", { placeholder, "aria-label": placeholder }), h("button", { class: "icon", title: "Add" }, icon("add")))
const when = ms => { const d = new Date(ms); return d.toLocaleDateString(undefined, d.getFullYear() === new Date().getFullYear() ? { month: "short", day: "numeric" } : { dateStyle: "medium" }) }
const day = s => new Date(s + "T12:00").toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric", year: "numeric" })
const row = (section, i, ...inside) => h("article", { dataset: { item: i.id }, tabindex: 0, onclick: () => show(section, i.id), onkeydown: e => { if (e.key === "Enter" && e.target === e.currentTarget) show(section, i.id) } }, ...inside)
const own = f => e => { e.stopPropagation(); f(e) }
const tags = i => i.tags?.length ? h("div", { class: "tags" }, ...i.tags.map(t => h("span", {}, "#" + t))) : null

const MEMO_COLORS = [["", "No color"], ["red", "Red"], ["orange", "Orange"], ["yellow", "Yellow"], ["green", "Green"], ["teal", "Teal"], ["blue", "Blue"], ["darkblue", "Dark blue"], ["purple", "Purple"], ["pink", "Pink"], ["brown", "Brown"], ["gray", "Gray"]]
/// Without a color of its own, one picked from its id: the same as in the apps.
function habitColor(x) {
    if (/^#[0-9a-f]{6}$/i.test(x.color)) return x.color
    const some = ["#5fb3a1", "#9b8cff", "#6ea8fe", "#e8a25a", "#d07fd6", "#f2766b", "#e6c35c", "#7fc8d6"]
    return some[[...x.id].reduce((n, c) => (n * 31 + c.charCodeAt(0)) % 9973, 0) % some.length]
}

const views = {
    note: {
        empty: "No notes here.",
        async tools() {
            const folders = await get("note_folders")
            page.scope.note ??= "*"
            tools.append(select([["*", "All notes"], ["", "Not in a folder"], ...folders.map(f => [f.path, "\u2003".repeat(f.depth) + f.name + (f.count ? ` (${f.count})` : "")])], page.scope.note, v => { page.scope.note = v; refresh() }, "Folder"),
                search(), maker("New note", async () => {
                    const id = await act("create_item", "note", "")
                    if (!id) return
                    if (!["*", ""].includes(page.scope.note)) await act("set_folder", id, page.scope.note)
                    await show("note", id)
                }))
        },
        async list() {
            const [notes, colors] = await Promise.all([get("list_notes", page.scope.note, page.query), get("folder_colors", FOLDER_COLORS)])
            return notes.map(n => {
                const c = colors[n.folder.split("/")[0]]
                return row("note", n, h("div", { class: "bar" + (c === undefined ? "" : " c" + c) }), h("div", { class: "head" }, n.pinned ? icon("pin") : null, h("b", {}, n.title || "Untitled")),
                    h("p", { class: "preview" }, n.preview.filter(l => l.trim()).slice(0, 2).join("\n")),
                    h("div", { class: "foot" }, h("span", {}, n.folder), h("time", {}, when(n.updated))), tags(n))
            })
        },
    },
    memo: {
        empty: "No memos.",
        tools() {
            page.scope.memo ??= "open"
            const text = h("textarea", { rows: 2, placeholder: "Quick memo. The first line is its title.", "aria-label": "Quick memo" })
            const save = async () => { if (text.value.trim() && await act("capture_memo", text.value)) text.value = "" }
            text.onkeydown = e => { if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) save() }
            tools.append(h("div", { class: "capture" }, text, h("button", { class: "main", onclick: save }, "Save")),
                select([["open", "Memos"], ["archived", "Archived"]], page.scope.memo, v => { page.scope.memo = v; refresh() }, "Show"), search())
        },
        async list() {
            return (await get("list_items", "memo", page.query, page.scope.memo === "archived")).map(m => {
                const a = row("memo", m, h("div", { class: "head" }, m.pinned ? icon("pin") : null, m.title ? h("b", {}, m.title) : null), h("p", { class: "preview" }, m.preview.join("\n") + (m.more ? "\n…" : "")), tags(m))
                if (MEMO_COLORS.some(c => c[0] && c[0] === m.color)) a.classList.add("memo-" + m.color)
                return a
            })
        },
    },
    task: {
        empty: "Nothing to do here.",
        async tools() {
            page.scope.task ??= "view:today"
            const o = await get("task_overview"), v = o.views
            tools.append(select([["view:today", `Today (${v.today})`], ["view:inbox", `Inbox (${v.inbox})`], ["view:next7", `Next 7 days (${v.next7})`], ["view:all", `All (${v.all})`], ["view:completed", "Completed"],
                ...o.lists.map(l => ["list:" + l.name, l.name + (l.shopping ? " 🛒" : "")])], page.scope.task, s => { page.scope.task = s; refresh() }, "List"),
                search(), adder("Add a to-do: “Call Sam fri 5pm”", t => act("quick_add_task", t, page.scope.task)))
        },
        async list() {
            const draw = (t, depth) => {
                const r = row("task", t, h("button", { class: "check p" + t.priority, role: "checkbox", "aria-checked": String(t.done), "aria-label": t.title, onclick: own(() => tick(t.id, !t.done)) }, t.done ? icon("done") : null),
                    h("div", { class: "grow" }, h("div", { class: "title" }, t.title), h("div", { class: "foot" },
                        t.dueText ? h("span", { class: t.overdue ? "late" : t.dueToday ? "today" : "" }, t.dueText) : null, t.repeat ? h("span", {}, "↻ " + t.repeat) : null,
                        t.list && !page.scope.task.startsWith("list:") ? h("span", {}, t.list) : null, t.noteLine ? h("span", { class: "one" }, t.noteLine) : null)))
                r.classList.toggle("done", t.done)
                r.style.marginInlineStart = depth * 28 + "px"
                return [r, ...(t.subtaskItems ?? []).flatMap(s => draw(s, depth + 1))]
            }
            return (await get("list_tasks", page.scope.task, page.query)).flatMap(t => draw(t, 0))
        },
    },
    habit: {
        empty: "No habits.",
        tools() {
            page.scope.habit ??= "today"
            tools.append(select([["today", "Today"], ["all", "All"], ["archived", "Archived"]], page.scope.habit, v => { page.scope.habit = v; refresh() }, "Show"), adder("New habit", t => act("create_habit", t)))
        },
        async list() {
            return (await get("list_habits", page.scope.habit, page.query)).map(x => {
                const r = row("habit", x, h("button", { class: "check round", role: "checkbox", "aria-checked": String(x.doneToday), "aria-label": x.title, onclick: own(() => act("habit_check", x.id, "", x.goal === "check" ? "toggle" : "add", "")) }, x.doneToday ? icon("done") : x.goal === "check" ? null : icon("add")),
                    h("div", { class: "grow" }, h("div", { class: "title" }, x.title), h("div", { class: "foot" }, h("span", {}, x.goal === "check" ? x.scheduleText : x.progressText), x.offToday ? h("span", {}, x.nextText ? "next: " + x.nextText : "not today") : null, x.streak ? h("span", {}, `🔥 ${count(x.streak, x.streakUnit)}`) : null)),
                    h("div", { class: "week", "aria-hidden": "true" }, ...x.week.map(d => h("i", { class: d.state, title: d.date }))))
                r.style.setProperty("--tint", habitColor(x))
                r.classList.toggle("off", x.offToday)
                return r
            })
        },
    },
    journal: {
        empty: "No entries.",
        tools() {
            page.scope.journal ??= "all"
            tools.append(select([["all", "All entries"], ["onthisday", "On this day"], ["starred", "Starred"]], page.scope.journal, v => { page.scope.journal = v; refresh() }, "Show"), search(),
                maker("New entry", async () => { const id = await act("create_journal_entry", ""); if (id) await show("journal", id) }))
        },
        async list() {
            return (await get("list_journal", page.scope.journal, page.query)).map(j => row("journal", j,
                h("div", { class: "head" }, j.starred ? icon("star") : null, h("b", {}, day(j.date)), h("span", { class: "faint" }, [clock(j.time), j.moodLabel].filter(Boolean).join(" · "))),
                j.title ? h("div", { class: "title" }, j.title) : null, h("p", { class: "preview" }, j.preview.join("\n")), tags(j)))
        },
    },
    date: {
        empty: "No important dates.",
        tools() {
            page.scope.date ??= "all"
            tools.append(select([["all", "All"], ["soon", "In the next 30 days"], ["birthday", "Birthdays"], ["anniversary", "Anniversaries"], ["death", "Remembrance"], ["event", "Events"]], page.scope.date, v => { page.scope.date = v; refresh() }, "Show"),
                search(), adder("Add a date: “Mom's birthday 3/14/1958”", t => act("create_date", t)))
        },
        async list() {
            return (await get("list_dates", page.scope.date, page.query)).map(d => row("date", d, h("div", { class: "grow" }, h("div", { class: "title" }, d.title), h("div", { class: "foot" }, h("span", {}, d.dateText), d.next?.years ? h("span", {}, d.next.years) : null)),
                h("b", { class: "until" }, d.next?.text ?? (d.since ? d.since.daysText + " ago" : ""))))
        },
    },
    trash: {
        empty: "The trash is empty.",
        async list() {
            return (await get("trash_items")).map(t => h("article", { class: "plain" }, h("div", { class: "grow" }, h("div", { class: "title" }, t.title || t.preview[0] || "Untitled"), h("div", { class: "foot" }, SECTIONS.find(s => s[0] === t.section)?.[1] ?? "")),
                h("button", { onclick: () => act("restore_item", t.id) }, "Restore"),
                h("button", { class: "danger", onclick: async () => { if (await ask("Delete for good?", "It is removed from all your devices. This can't be undone.", { ok: "Delete", danger: true })) act("purge_item", t.id) } }, "Delete")))
        },
    },
}

async function tick(id, done) {
    const next = await act("set_task_done", id, done)
    if (next) toast(next)
}
const count = (n, unit) => `${n} ${n === 1 ? unit.replace(/s$/, "") : unit}`
const clock = t => {
    if (!t || keep.get("clock24") === "1") return t ?? ""
    const [hh, mm] = t.split(":").map(Number)
    return `${hh % 12 || 12}:${String(mm).padStart(2, "0")} ${hh < 12 ? "AM" : "PM"}`
}

// ── one item ──

const bar = (id, ...buttons) => h("div", { class: "bar-top" }, h("button", { class: "icon", title: "Close", onclick: () => closeDetail().catch(() => {}) }, icon("back")), h("div", { class: "grow" }),
    demo ? h("button", { onclick: () => serverView(id) }, icon("eye"), "What a server sees") : null, ...buttons,
    h("button", { class: "icon", title: "Move to trash", onclick: async () => {
        await closeDetail()
        if (await act("delete_item", id) !== undefined) toast("Moved to the trash.", 6000, "Undo", () => act("restore_item", id))
    } }, icon("trash")))
/// The demo's: the open item as a sync would send it.
async function serverView(id) {
    try {
        await page.editor?.save()
        const bytes = await call("sealed", id)
        menu("What a server sees", () => [
            h("p", {}, `This is the item you have open, encrypted the way a sync sends it: ${bytes.length.toLocaleString()} bytes. Without your password, nobody can turn it back into text.`),
            h("pre", { class: "sealed", tabindex: 0 }, Array.from(bytes, b => b.toString(16).padStart(2, "0")).join(" ")),
            h("p", { class: "faint" }, "Nothing was sent: this demo has no server.")])
    } catch (e) { toast(e.message) }
}
const flag = (on, name, picture, set) => h("button", { class: "icon", title: name, "aria-pressed": String(on), onclick: async e => { const b = e.currentTarget, now = b.getAttribute("aria-pressed") !== "true"; b.setAttribute("aria-pressed", String(now)); await set(now) } }, icon(picture))
const patcher = (name, id) => p => act(name, id, JSON.stringify(p))
const text = (value, save, props = {}) => h("input", { value, ...props, onchange: e => save(e.target.value) })
const splitTags = s => s.split(/[,\s]+/).filter(Boolean)

/// Opens links between items.
export async function follow(section, id) {
    if (details[section]) { await go(section); await show(section, id) }
}

async function body(id, options) {
    const e = await editor(id, options)
    if (page.id === id) page.editor = e
    else e.close()
    return e
}

const details = {
    async note(id) {
        const e = await body(id, { title: "Title" })
        const folders = await get("note_folders")
        const n = e.item
        detail.replaceChildren(bar(id, flag(n.pinned, "Pin", "pin", on => act("set_flag", id, "pinned", String(on))), flag(n.favorite, "Favorite", "star", on => act("set_flag", id, "favorite", String(on)))),
            h("div", { class: "fields" }, field("Folder", select([["", "Not in a folder"], ...folders.map(f => [f.path, f.path])], n.folder, v => act("set_folder", id, v), "Folder"))), e.view)
        e.start()
    },
    async memo(id) {
        const e = await body(id, { title: "Title (optional)" })
        detail.replaceChildren(bar(id, flag(e.item.pinned, "Pin", "pin", on => act("set_flag", id, "pinned", String(on))),
            h("button", { onclick: async () => { await closeDetail(); act("set_flag", id, "archived", String(!e.item.archived)) } }, e.item.archived ? "Take out of the archive" : "Archive")),
            h("div", { class: "fields" }, field("Color", select(MEMO_COLORS, e.item.color, v => act("set_flag", id, "color", v), "Color"))), e.view)
        e.start()
    },
    async task(id) {
        const e = await body(id, { placeholder: "Notes" })
        const fields = h("div", { class: "fields" }), subs = h("div", { class: "subtasks" }), save = patcher("update_task", id)
        const draw = async () => {
            const [t, o] = await Promise.all([get("task_detail", id), get("task_overview")])
            if (page.id !== id) return
            subs.replaceChildren(...t.subtaskItems.map(s => h("div", { class: "sub" + (s.done ? " done" : "") },
                h("button", { class: "check", role: "checkbox", "aria-checked": String(s.done), "aria-label": s.title, onclick: () => tick(s.id, !s.done) }, s.done ? icon("done") : null),
                h("a", { href: "#", onclick: ev => { ev.preventDefault(); show("task", s.id) } }, s.title))))
            // Not while something is being typed there.
            if (fields.contains(document.activeElement)) return
            fields.replaceChildren(
                h("div", { class: "titled" }, h("button", { class: "check p" + t.priority, role: "checkbox", "aria-checked": String(t.done), "aria-label": "Done", onclick: () => tick(id, !t.done) }, t.done ? icon("done") : null),
                    text(t.title, v => v.trim() && save({ title: v }), { class: "title", "aria-label": "Title" })),
                field("Due", text(t.dueText, async v => {
                    const due = v.trim() ? await get("parse_due", v) : null
                    if (v.trim() && !due) return toast("Couldn't read that. Try “fri 5pm” or “jan 12”.")
                    await save({ due: due && { date: due.date, time: due.time } })
                }, { placeholder: "fri 5pm" })),
                field("Repeat", text(t.repeat, async v => {
                    const r = v.trim() ? await get("parse_repeat", v) : null
                    if (v.trim() && !r) return toast("Couldn't read that. Try “every 2 weeks”.")
                    await save({ repeat: r && r.rule })
                }, { placeholder: "every 2 weeks" })),
                field("Priority", select([["0", "None"], ["1", "Low"], ["2", "Medium"], ["3", "High"]], String(t.priority), v => save({ priority: Number(v) }), "Priority")),
                field("List", select([["", "Inbox"], ...o.lists.map(l => [l.name, l.name])], t.list, v => save({ list: v }), "List")),
                field("Tags", text(t.tags.join(" "), v => save({ tags: splitTags(v) }))))
        }
        await draw()
        detail.replaceChildren(bar(id), fields, h("div", { class: "fields" }, subs, adder("Add a subtask", v => act("add_subtask", id, v))), e.view)
        page.redraw = draw
    },
    async journal(id) {
        const e = await body(id, { title: "Title (optional)", placeholder: "Write…" })
        const save = patcher("update_journal", id), j = await get("journal_entry", id)
        detail.replaceChildren(bar(id, flag(j.starred, "Star", "star", on => save({ starred: on }))), h("div", { class: "fields" },
            field("Day", text(j.date, v => v && save({ date: v }), { type: "date" })), field("Time", text(clock(j.time), v => save({ time: v }), { placeholder: "9:15 PM" })),
            field("Mood", select([["0", "No mood"], ["5", "Great"], ["4", "Good"], ["3", "Okay"], ["2", "Bad"], ["1", "Awful"]], String(j.mood), v => save({ mood: Number(v) }), "Mood")),
            field("Place", text(j.location, v => save({ location: v }))), field("Tags", text(j.tags.join(" "), v => save({ tags: splitTags(v) })))), e.view)
        e.start()
    },
    async habit(id) {
        const box = h("div", {}), save = patcher("update_habit", id)
        const draw = async () => {
            const x = await get("habit_detail", id, 12)
            if (page.id !== id || (box.contains(document.activeElement) && /INPUT|TEXTAREA|SELECT/.test(document.activeElement.tagName))) return
            const check = (d, a, v = "") => act("habit_check", id, d, a, v)
            box.style.setProperty("--tint", habitColor(x))
            box.replaceChildren(h("div", { class: "fields" }, text(x.title, v => v.trim() && save({ title: v }), { class: "title", "aria-label": "Name" }),
                h("p", { class: "faint" }, x.scheduleText),
                h("div", { class: "buttons" }, h("button", { class: "main", onclick: () => check("", x.goal === "check" ? "toggle" : "add") }, x.goal === "check" ? (x.doneToday ? "Undo today" : "Done today") : `+${x.step} ${x.unit}`),
                    x.goal !== "check" ? h("button", { onclick: () => check("", "clear") }, "Clear today") : null,
                    h("button", { onclick: () => check("", x.skippedToday ? "unskip" : "skip") }, x.skippedToday ? "Don't skip today" : "Skip today"),
                    h("button", { onclick: () => save({ archived: !x.archived }) }, x.archived ? "Take out of the archive" : "Archive")),
                h("div", { class: "stats" }, ...[["Streak", count(x.stats.current, x.stats.unit)], ["Best", count(x.stats.best, x.stats.unit)], ["Total", x.stats.total], ["Today", x.progressText]].filter(([, v]) => v !== "").map(([k, v]) => h("div", {}, h("b", {}, String(v)), h("span", {}, k)))),
                h("div", { class: "history" }, ...x.history.map(d => h("button", { class: d.state, title: day(d.date), "aria-label": `${day(d.date)}: ${d.state}`, disabled: d.state === "out", onclick: () => x.goal === "check" ? check(d.date, "toggle") : check(d.date, d.value ? "clear" : "add") }))),
                field("Notes", h("textarea", { rows: 4, onchange: e => save({ notes: e.target.value }) }, x.notes)),
                h("p", { class: "faint" }, "Goal, schedule and reminders are set in the desktop and phone apps.")))
        }
        await draw()
        detail.replaceChildren(bar(id), box)
        page.redraw = draw
    },
    async date(id) {
        const box = h("div", {}), save = patcher("update_date", id)
        const draw = async () => {
            const d = await get("date_detail", id)
            if (page.id !== id || box.contains(document.activeElement)) return
            box.replaceChildren(h("div", { class: "fields" }, text(d.title, v => save({ title: v }), { class: "title", "aria-label": "Title" }),
                h("p", { class: "lead" }, d.next ? `${d.next.dateText} · ${d.next.text}${d.next.years ? " · " + d.next.years : ""}` : d.since ? `${d.since.calendar} ago` : ""),
                field("Date", text(d.dateText, v => save({ date: v }), { placeholder: "3/14/1958" })),
                field("Kind", select([["birthday", "Birthday"], ["anniversary", "Anniversary"], ["death", "Remembrance"], ["event", "Event"]], d.kind, v => save({ kind: v }), "Kind")),
                h("label", { class: "tick" }, h("input", { type: "checkbox", checked: d.yearly, disabled: d.noYear, onchange: e => save({ yearly: e.target.checked }) }), "Every year"),
                field("Description", h("textarea", { rows: 4, onchange: e => save({ description: e.target.value }) }, d.description))))
        }
        await draw()
        detail.replaceChildren(bar(id), box)
        page.redraw = draw
    },
}

async function settings() {
    const [about, info] = await Promise.all([get("about"), get("sync_info")])
    const clockField = () => field("Clock", select([["0", "12 hours"], ["1", "24 hours"]], keep.get("clock24") || "0", async v => { keep.set("clock24", v); await call("set_display", v === "1", 0); refresh() }, "Clock"))
    if (demo) return menu("Settings", () => [
        h("p", {}, "This is a demo with made-up notes. It runs only in this tab, and everything in it is gone when you close or reload the page."),
        clockField(),
        h("p", { class: "faint" }, `Tenebrary ${about.version}. ${about.audit} ${about.license}`)])
    menu("Settings", close => [
        h("p", {}, "Account: ", h("b", {}, info.account ?? "")),
        field("Lock after", select([["5", "5 minutes without use"], ["15", "15 minutes without use"], ["60", "1 hour without use"], ["0", "Only when I lock or close the tab"]], String(lockAfter()), v => keep.set("lock", v), "Lock after")),
        clockField(),
        h("p", { class: "faint" }, "It waits with locking while changes haven't reached the server, so nothing gets lost."),
        h("details", {}, h("summary", {}, "How your notes are protected here"), facts()),
        h("p", { class: "faint" }, `Tenebrary ${about.version}. ${about.audit} ${about.license}`),
        h("p", { class: "faint" }, "Reminders, import, export, changing your password and security keys are in the desktop and phone apps."),
    ])
}

// ── begin ──

async function startDemo() {
    gate(h("h1", {}, "Tenebrary"), h("p", { class: "lead", role: "status" }, "Making an encrypted vault in this tab…"))
    start()
    try {
        await call("set_display", keep.get("clock24") === "1", 0)
        await call("demo", Array.from(crypto.getRandomValues(new Uint8Array(24)), b => b.toString(16)).join(""))
        await open()
        const visit = async () => { const s = location.hash.slice(1); if (views[s]) await go(s) }
        await visit()
        addEventListener("hashchange", visit)
        if (innerWidth > 1000 && page.section === "note") list.querySelector("article")?.click()
        document.documentElement.dataset.ready = ""
    } catch (e) { gate(h("h1", {}, "Tenebrary"), h("p", { class: "error", role: "alert" }, e.message)) }
    parent.postMessage("tenebrary-demo", location.origin)   // something to show, good or bad
}

if (!isSecureContext || !navigator.locks || typeof WebAssembly !== "object") {
    gate(h("h1", {}, "Tenebrary"), h("p", { class: "error" }, isSecureContext ? "This browser is too old for Tenebrary." : "Open this page over https. Without it, someone on the network could swap this page for one that steals your password."))
} else if (demo) {
    startDemo()
} else {
    start()
    keep.get("welcomed") ? signIn() : welcome()
}
