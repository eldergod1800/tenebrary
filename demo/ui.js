// SPDX-License-Identifier: GPL-3.0-or-later
// Small building blocks for the screens.

export const FOLDER_COLORS = 12

/// An element. Text children go in as text.
export function h(tag, props, ...kids) {
    const e = document.createElement(tag)
    for (const [k, v] of Object.entries(props ?? {})) {
        if (v === undefined || v === null) continue
        if (k === "class") e.className = v
        else if (k === "dataset") Object.assign(e.dataset, v)
        else if (k.startsWith("on") || ["value", "checked", "disabled", "required", "spellcheck"].includes(k)) e[k] = v
        else e.setAttribute(k, v)
    }
    e.append(...kids.filter(k => k !== null && k !== undefined))
    return e
}

const PATHS = {
    note: "M6 3h9l4 4v14H6zM9 9h6M9 13h7M9 17h7", memo: "M4 4h16v11l-5 5H4zM20 15h-5v5", task: "M4 12l5 5L20 6", habit: "M4 12a8 8 0 0 1 14-5l2 2M20 4v5h-5M20 12a8 8 0 0 1-14 5l-2-2M4 20v-5h5",
    journal: "M5 4h12a2 2 0 0 1 2 2v15H7a2 2 0 0 1-2-2zM9 4v17M12 9h4", date: "M4 6h16v14H4zM4 10h16M8 3v4M16 3v4", trash: "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5",
    settings: "M4 7h9M17 7h3M4 17h3M11 17h9M15 5v4M9 15v4", lock: "M6 11h12v9H6zM8 11V8a4 4 0 0 1 8 0v3", key: "M8 12a4 4 0 1 0 0 .01M12 12h9M18 12v4M15 12v3", tab: "M3 6h18v13H3zM3 10h18M10 6v4",
    eye: "M2 12s4-6 10-6 10 6 10 6-4 6-10 6S2 12 2 12zM12 10a2 2 0 1 0 0 4 2 2 0 0 0 0-4", cloud: "M7 18a4 4 0 0 1 0-8 5.500 5.500 0 0 1 10.500-1A4.500 4.500 0 0 1 17 18z", alert: "M12 4l9 16H3zM12 10v4M12 17v.5",
    add: "M12 5v14M5 12h14", done: "M5 12l5 5L19 7", back: "M15 5l-7 7 7 7", pin: "M9 3h6l-1 7 3 3H7l3-3zM12 13v8", star: "M12 3l2.700 5.800 6.300.7-4.700 4.200 1.300 6.300-5.600-3.200L6.400 20l1.300-6.300L3 9.500l6.300-.7z",
    file: "M7 3h7l4 4v14H7zM14 3v4h4", more: "M12 6v.01M12 12v.01M12 18v.01",
}
export function icon(name) {
    const NS = "http://www.w3.org/2000/svg"
    const s = document.createElementNS(NS, "svg"), p = document.createElementNS(NS, "path")
    s.setAttribute("viewBox", "0 0 24 24")
    s.setAttribute("aria-hidden", "true")
    p.setAttribute("d", PATHS[name] ?? "")
    s.append(p)
    return s
}

/// Makes something and opens it. Off meanwhile, so that keys typed right after
/// the click don't press it again.
export const maker = (text, make) => h("button", {
    class: "main", onclick: async e => {
        const b = e.currentTarget
        b.disabled = true
        try { await make() } finally { b.disabled = false }
    },
}, text)

export const field = (name, input) => h("label", { class: "field" }, h("span", {}, name), input)

export function select(options, value, change, name) {
    const s = h("select", { "aria-label": name, onchange: e => change(e.target.value) }, ...options.map(([v, text]) => h("option", { value: v }, text)))
    s.value = value
    return s
}

export function debounce(f, ms) {
    let t
    return (...a) => { clearTimeout(t); t = setTimeout(f, ms, ...a) }
}

let hiding
export function toast(text, ms = 4000, button, press) {
    const t = document.getElementById("toast")
    t.replaceChildren(h("span", {}, text))
    if (button) t.append(h("button", { onclick: () => { t.classList.remove("on"); press() } }, button))
    t.classList.add("on")
    clearTimeout(hiding)
    hiding = setTimeout(() => t.classList.remove("on"), ms)
}

export function menu(title, inside) {
    const d = h("dialog", { "aria-label": title, onclose: () => d.remove(), onclick: e => { if (e.target === d) d.close() } })
    d.append(h("div", { class: "inside" }, h("h2", {}, title), ...inside(() => d.close()), h("div", { class: "buttons" }, h("button", { onclick: () => d.close() }, "Close"))))
    document.body.append(d)
    d.showModal()
    return d
}

/// A question. → true, or what was typed; false or "" if cancelled.
export const ask = (title, text, { ok = "OK", danger = false, input } = {}) => new Promise(resolve => {
    const field = input && h("input", { type: input, autocomplete: "current-password", "aria-label": title })
    let answer = input ? "" : false
    const d = h("dialog", { "aria-label": title, onclose: () => { d.remove(); resolve(answer) } })
    d.append(h("form", { class: "inside", onsubmit: e => { e.preventDefault(); answer = input ? field.value : true; d.close() } }, h("h2", {}, title), h("p", {}, text), field,
        h("div", { class: "buttons" }, h("button", { type: "button", onclick: () => d.close() }, "Cancel"), h("button", { class: danger ? "danger" : "main" }, ok))))
    document.body.append(d)
    d.showModal()
})
