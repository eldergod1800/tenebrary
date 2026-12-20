// SPDX-License-Identifier: GPL-3.0-or-later
//
// `pim --selftest <dir>`: drives the real UI through its main flows against a
// throwaway vault (PIM_VAULT_DIR), checks results, saves screenshots to <dir>,
// prints PASS/FAIL lines and quits. Used for development and CI.
import QtQuick
import org.kde.kirigami as Kirigami
import org.pim.desktop

QtObject {
    id: t
    required property var app       // the ApplicationWindow
    required property var backend
    required property string outDir

    property DevTools devtools: DevTools {}
    property int step: 0
    property int failures: 0
    property string noteId: ""

    function log(msg) { console.warn("SELFTEST " + msg) }
    function check(ok, what) {
        if (!ok) failures++
        log((ok ? "PASS " : "FAIL ") + what)
    }
    function shot(name) {
        if (!devtools.grabWindow(app, outDir + "/" + name + ".png"))
            log("screenshot failed: " + name)
    }
    function page() { return app.pageStack.currentItem }

    readonly property string richHtml:
        "<h2>Trip plan</h2>" +
        "<p>Bring <span style=\"font-weight:700;\">tent</span>, <span style=\"color:#da4453;\">stove</span> and " +
        "<span style=\"font-family:'monospace';\">gps</span>.</p>" +
        "<ul><li class=\"unchecked\">Pack food</li><li class=\"checked\">Book site</li></ul>" +
        "<ol><li>Drive</li><li>Hike</li></ol>" +
        "<blockquote><p>Leave no trace</p></blockquote>" +
        "<table border=\"1\" cellspacing=\"0\" cellpadding=\"4\"><tr><th>Day</th><th>Miles</th></tr><tr><td>Sat</td><td>6</td></tr></table>" +
        "<pre>lat 39.7\nlon -105.0</pre>"

    property Timer driver: Timer {
        interval: 600
        repeat: true
        running: true
        onTriggered: {
            t.step++
            switch (t.step) {
            case 1:
                t.check(!t.backend.vaultExists, "fresh vault dir")
                t.shot("01-create-vault")
                t.check(!t.backend.createVault("short"), "rejects short password")
                t.check(t.backend.createVault("correct horse battery"), "create vault")
                break
            case 2:
                t.check(t.backend.unlocked, "unlocked after create")
                t.shot("02-notes-empty")
                t.page().newNote()
                break
            case 3: {
                const ed = t.app.pageStack.currentItem
                t.check(ed && ed.itemId, "note editor opened")
                t.noteId = ed ? ed.itemId : ""
                break
            }
            case 4: {
                const ed = t.app.pageStack.currentItem
                const rich = t.findEditor(ed)
                t.check(!!rich, "found rich editor")
                rich.title = "Camping"
                rich.handler.setHtml(t.richHtml)
                rich.dirty = true
                rich.save()
                break
            }
            case 5: {
                const it = JSON.parse(t.backend.loadItem(t.noteId))
                t.check(it.title === "Camping", "title saved")
                t.check(it.html.indexOf("<h2>Trip plan</h2>") >= 0, "heading survived")
                t.check(it.html.indexOf("class=\"unchecked\">Pack food") >= 0, "unchecked item survived")
                t.check(it.html.indexOf("class=\"checked\">Book site") >= 0, "checked item survived")
                t.check(it.html.indexOf("<th>Day</th>") >= 0, "table header survived")
                t.check(it.html.indexOf("<pre>lat 39.7\nlon -105.0</pre>") >= 0, "multi-line code survived")
                t.check(it.html.indexOf("color:#da4453") >= 0, "text color survived")
                t.check(it.html.indexOf("<blockquote>") >= 0, "quote survived")
                t.check(JSON.stringify(it.preview).indexOf("☐ Pack food") >= 0, "checklist preview")
                t.shot("03-note-editor")
                break
            }
            case 6:
                t.app.showSection("memo")
                break
            case 7: {
                const p = t.page()
                const a = t.backend.createItem("memo", "Groceries")
                const b = t.backend.createItem("memo", "")
                const c = t.backend.createItem("memo", "Gate code")
                // give memos bodies by saving HTML directly
                t.backend.saveItem(a, "Groceries", "<ul><li class=\"unchecked\">Milk</li><li class=\"checked\">Eggs</li><li class=\"unchecked\">Coffee</li></ul>", "")
                t.backend.saveItem(b, "", "<p>Call the vet about Max. Link: <a href=\"pim://note/" + t.noteId + "\">Camping</a></p>", "")
                t.backend.saveItem(c, "Gate code", "<p>4417#</p>", "")
                t.backend.setFlag(a, "color", "yellow")
                t.backend.setFlag(b, "color", "blue")
                t.backend.setFlag(c, "pinned", "true")
                t.memoA = a; t.memoB = b
                break
            }
            case 8: {
                const p = t.page()
                t.check(p.memos.length === 3, "3 memos listed (" + p.memos.length + ")")
                t.check(p.memos.length > 0 && p.memos[0].title === "Gate code", "pinned memo first")
                const back = JSON.parse(t.backend.backlinks(t.noteId))
                t.check(back.length === 1 && back[0].section === "memo", "memo → note backlink")
                t.shot("04-memos")
                t.backend.setFlag(t.memoA, "archived", "true")
                break
            }
            case 9:
                t.check(t.page().memos.length === 2, "archived memo hidden")
                t.page().edit(t.memoB)
                break
            case 10:
                t.shot("05-memo-dialog")
                break
            case 11:
                t.backend.deleteItem(t.memoB)
                t.app.showSection("trash")
                break
            case 12:
                t.check(t.page().items.length === 1, "one item in trash")
                t.shot("06-trash")
                t.app.showSection("note", t.noteId)
                break
            case 13:
                t.shot("07-note-via-link")
                t.backend.lock()
                break
            case 14:
                t.check(!t.backend.unlocked, "locked")
                t.check(!t.backend.unlock("wrong password"), "wrong password rejected")
                t.check(t.backend.lastError === "Wrong password.", "wrong password message")
                t.shot("08-unlock-error")
                t.check(t.backend.unlock("correct horse battery"), "unlock")
                break
            case 15: {
                const notes = JSON.parse(t.backend.listItems("note", "", false))
                t.check(notes.length === 1 && notes[0].title === "Camping", "data after unlock")
                const found = JSON.parse(t.backend.listItems("note", "tent", false))
                t.check(found.length === 1, "search finds body text")
                t.check(t.backend.changePassword("correct horse battery", "new password 2"), "change password")
                t.backend.lock()
                t.check(t.backend.unlock("new password 2"), "unlock with new password")
                break
            }
            case 16: {
                const md = t.backend.exportTo("note", "markdown", t.outDir + "/export-notes")
                t.check(md.indexOf("Exported 1 note") === 0 && md.indexOf("export-notes.zip") > 0, "markdown export: " + md)
                const html = t.backend.exportTo("memo", "html", t.outDir + "/export-memos.html")
                t.check(html.indexOf("Exported 2 memos") === 0, "html export: " + html)
                const all = t.backend.exportTo("", "backup", t.outDir + "/export-all.zip")
                t.check(all.indexOf("Exported 3 items") === 0, "backup export: " + all)
                t.check(t.backend.exportFileName("", "backup").match(/^pim backup \d{4}-\d\d-\d\d\.zip$/) !== null,
                        "default backup name: " + t.backend.exportFileName("", "backup"))
                t.check(t.backend.exportTo("note", "nope", t.outDir + "/x") === "", "unknown format rejected")
                t.app.showSection("note")
                break
            }
            case 17:
                t.page().openExport()
                break
            case 18:
                t.check(t.app.globalDrawer.drawerOpen, "sidebar back after lock/unlock")
                t.shot("09-export-dialog")
                break
            case 19: {
                const same = t.backend.importFrom("backup", t.outDir + "/export-all.zip")
                t.check(same.indexOf("Imported 0 items.") === 0 && same.indexOf("3 items were already imported") > 0,
                        "backup into same vault skips: " + same)
                const md = t.backend.importFrom("markdown", t.outDir + "/export-notes.zip")
                t.check(md.indexOf("Imported 1 note.") === 0, "markdown import: " + md)
                const again = t.backend.importFrom("markdown", t.outDir + "/export-notes.zip")
                t.check(again.indexOf("Imported 0 notes.") === 0, "markdown re-import skipped: " + again)
                t.check(t.backend.importFrom("anchor", t.outDir + "/export-notes.zip") === ""
                        && t.backend.lastError === "Import failed: This isn't an Anchor export (no manifest.json inside).",
                        "wrong file for Anchor explained: " + t.backend.lastError)
                const notes = JSON.parse(t.backend.listItems("note", "", false))
                t.check(notes.length === 2, "imported note listed (" + notes.length + ")")
                t.page().openImport("anchor")
                break
            }
            case 20:
                t.shot("10-import-dialog")
                break
            case 21:
                t.log("DONE failures=" + t.failures)
                Qt.exit(t.failures === 0 ? 0 : 1)
            }
        }
    }
    property string memoA: ""
    property string memoB: ""

    function findEditor(item) {
        if (!item) return null
        if (item.handler !== undefined && item.textArea !== undefined) return item
        const kids = item.children || []
        for (let i = 0; i < kids.length; i++) {
            const r = findEditor(kids[i])
            if (r) return r
        }
        if (item.contentItem && item.contentItem !== item) return findEditor(item.contentItem)
        return null
    }
}
