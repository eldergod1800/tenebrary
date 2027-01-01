// SPDX-License-Identifier: GPL-3.0-or-later
const $ = id => document.getElementById(id)
const stage = $("stage"), light = $("light"), state = $("state")

// The lamp follows the mouse while the demo is still dark.
stage.addEventListener("pointermove", e => {
    if (e.pointerType !== "mouse" || frame) return
    const r = stage.getBoundingClientRect()
    stage.style.setProperty("--x", e.clientX - r.left + "px")
    stage.style.setProperty("--y", e.clientY - r.top + "px")
})

let frame
function openDemo(section) {
    if (frame) {
        if (section) frame.contentWindow.location.hash = section
        return
    }
    light.disabled = true
    light.textContent = "Turning on the light…"
    state.textContent = "Getting the app, about 2 MB, and making an encrypted vault"
    frame = document.createElement("iframe")
    frame.title = "Tenebrary demo"
    frame.src = "demo/" + (section ? "#" + section : "")
    stage.append(frame)
    // If it can't start, the demo says why: show it then too.
    const slow = setTimeout(() => stage.classList.add("on"), 20000)
    addEventListener("message", e => {
        if (e.origin !== location.origin || e.source !== frame.contentWindow) return
        clearTimeout(slow)
        stage.classList.add("on")
    })
}
light.onclick = () => openDemo()
for (const a of document.querySelectorAll("[data-section]")) a.onclick = e => {
    if (e.ctrlKey || e.metaKey || e.shiftKey) return
    e.preventDefault()
    openDemo(a.dataset.section)
    $("demo").scrollIntoView()
}

// One book is pulled out at a time.
const books = [...document.querySelectorAll(".book")]
for (const b of books) b.querySelector("button").onclick = () => {
    for (const x of books) {
        x.classList.toggle("open", x === b)
        x.querySelector("button").setAttribute("aria-expanded", String(x === b))
    }
}

// Without this script, the link opens the recording itself.
const hear = $("hear")
let sound
hear.onkeydown = e => { if (e.key === " ") { e.preventDefault(); hear.click() } }
hear.onclick = e => {
    e.preventDefault()
    if (!sound) {
        sound = new Audio(hear.href)
        for (const n of ["play", "pause", "ended"]) sound.addEventListener(n, () => { hear.textContent = sound.paused || sound.ended ? "Hear it" : "Stop" })
    }
    if (sound.paused) { sound.currentTime = 0; sound.play().catch(() => { location.href = hear.href }) } else sound.pause()
}
