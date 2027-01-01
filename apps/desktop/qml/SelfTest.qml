// SPDX-License-Identifier: GPL-3.0-or-later
//
// `tenebrary --selftest <dir>`: drives the real UI through its main flows against a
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
    property int recPhase: 0
    property string recWords: ""
    property var recDone: null
    property Connections recEnd: Connections {
        target: t.backend
        function onRecoveryFinished(ok, refused, message) { t.recDone = { ok: ok, refused: refused, message: message } }
    }
    property string noteId: ""
    property string longNote: ""

    function log(msg) { console.warn("SELFTEST " + msg) }
    function check(ok, what) {
        if (!ok) failures++
        log((ok ? "PASS " : "FAIL ") + what)
    }
    /// Nothing on the unlock page sticks out of its card, and no button's
    /// text is cut off.
    function cardFits() {
        const col = page().column
        for (const c of col.children)
            if (c.visible && (c.x < -1 || c.x + c.width > col.width + 1 || ("clicked" in c && c.implicitWidth > c.width + 1))) {
                console.log("SELFTEST too wide:", c, c.x, c.width, "in", col.width)
                return false
            }
        return true
    }
    /// The page's header knows its page: its title and buttons come from there.
    function checkHeader(page, what) {
        check(page.header && page.header.forPage === page, what + ": the header has its page")
    }
    /// The list pane has its width, and the page beside it gets the rest.
    function checkPanes(what) {
        const list = app.pageStack.get(0), w = list.paneWidth
        const beside = app.pageStack.depth > 1 ? app.pageStack.get(1) : null
        const right = beside ? beside.mapToItem(app.pageStack, beside.width, 0).x : 0
        const left = list.mapToItem(app.pageStack, 0, 0).x
        check(Math.abs(left) < 2 && list.width >= w.minimum - 1 && (!beside || list.width <= w.maximum + 1) && (!beside || Math.abs(right - app.pageStack.width) < 3),
              "pane widths, " + what + ": " + Math.round(list.width) + " from " + Math.round(left) + (beside ? " + " + Math.round(beside.width) + " ends at " + Math.round(right) + " of " + Math.round(app.pageStack.width) : ""))
    }
    function shot(name) {
        if (!devtools.grabWindow(app, outDir + "/" + name + ".png"))
            log("screenshot failed: " + name)
    }
    // the same screen in the light theme (not saved as the user's choice)
    function shotLight(name) {
        const was = Ink.control.mode
        Ink.control.setMode("light", false)
        check(!Ink.dark && Ink.surface.toString() === "#ffffff", "light theme on: " + name)
        shot(name)
        Ink.control.setMode("dark", false)
        check(Ink.dark && Ink.surface.toString() === "#1d1f24", "back to dark: " + name)
        Ink.control.setMode(was, false)
    }
    // the same screen with bigger text (not saved either)
    function shotBig(name, scale) {
        Ink.control.setTextScale(scale, false)
        shot(name)
        Ink.control.setTextScale(1, false)
    }
    // the text size is only for showing: it must not end up in the notes
    function textSizeStaysOut(rich) {
        const html = () => JSON.parse(backend.loadItem(noteId)).html
        const before = html()
        Ink.control.setTextScale(1.5, false)
        check(Qt.application.font.pointSize === 15 && rich.textArea.font.pointSize === 15, "text size reaches the editor: " + rich.textArea.font.pointSize)
        rich.dirty = true
        rich.save()
        check(html() === before, "saving with bigger text changes nothing in the note")
        shot("03b-note-big")
        const area = rich.textArea
        const at = area.getText(0, area.length).indexOf("Bring")
        area.select(at, at + 5)
        area.copy()
        area.cursorPosition = area.length
        area.paste()
        rich.dirty = true
        rich.save()
        check(html() !== before && html().indexOf("font-size") < 0, "nor does copying and pasting: " + (/.{60}font-size.{30}/.exec(html()) || [""])[0])
        Ink.control.setTextScale(1, false)
        rich.handler.setHtml(before)
        rich.dirty = true
        rich.save()
        if (html() !== before) log("DIFF was " + JSON.stringify(before) + " NOW " + JSON.stringify(html()))
        check(html() === before, "note put back")
    }
    function memoCards(item, found) {
        for (const c of item.children || []) {
            if (c.uniformHeight !== undefined) found.push(c)
            else memoCards(c, found)
        }
        return found
    }
    function texts(item, found) {
        for (const c of item.children || []) {
            if (c.visible && typeof c.text === "string") found.push(c.text)
            texts(c, found)
        }
        return found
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

    // `--join <folder>`: a second device. Instead of the main flows, sign in
    // from the first screen to a folder an earlier self-test synced to.
    readonly property int joinArg: Qt.application.arguments.indexOf("--join")
    readonly property string joinFolder: joinArg >= 0 ? Qt.application.arguments[joinArg + 1] : ""
    property Timer joinDriver: Timer {
        interval: 600
        repeat: true
        running: t.joinFolder !== ""
        onTriggered: {
            t.step++
            switch (t.step) {
            case 1:
                t.check(!t.backend.vaultExists, "second device starts without a vault")
                t.page().joining = true
                t.shot("j1-sign-in")
                t.check(t.cardFits(), "sign-in card holds its contents")
                t.lastSync = null
                t.backend.joinFromServer(t.joinFolder, "", "not the password")
                break
            case 2:
                if (t.backend.syncBusy || t.lastSync === null) { if (++t.waits < 50) t.step--; break }
                t.waits = 0
                t.check(!t.lastSync.ok && !t.backend.unlocked && !t.backend.vaultExists,
                        "wrong password refused and nothing left behind: " + t.lastSync.message)
                t.lastSync = null
                t.backend.joinFromServer(t.joinFolder, "", "new password 2")  // the main self-test changes it to this
                break
            case 3: {
                if (t.backend.syncBusy || t.lastSync === null) { if (++t.waits < 80) t.step--; break }
                t.waits = 0
                t.check(t.lastSync.ok && t.backend.unlocked, "joined and unlocked: " + t.lastSync.message)
                const notes = JSON.parse(t.backend.listItems("note", "", false))
                t.check(notes.length >= 2, "notes arrived: " + notes.length)
                const tasks = JSON.parse(t.backend.listTasks("view:all", "Synced task"))
                t.check(tasks.length === 1, "the to-do made after setup arrived")
                const info = JSON.parse(t.backend.syncInfo())
                t.check(info.configured && info.kind === "folder" && info.pending === 0, "this device keeps syncing: " + JSON.stringify(info))
                t.shot("j2-joined")
                break
            }
            case 4:
                t.log("DONE failures=" + t.failures)
                Qt.exit(t.failures === 0 ? 0 : 1)
            }
        }
    }

    // `--dav <address>`: set up WebDAV storage in Settings (a new vault), or
    // with `--dav-join` too: sign in to it from the first screen.
    readonly property int davArg: Qt.application.arguments.indexOf("--dav")
    readonly property string davUrl: davArg >= 0 ? Qt.application.arguments[davArg + 1] : ""
    readonly property bool davJoin: Qt.application.arguments.indexOf("--dav-join") >= 0
    // the visible control whose text or placeholder is `label`
    function control(item, label) {
        for (const c of item.children || []) {
            if (!c.visible) continue
            if (c.placeholderText === label || (c.text === label && c.clicked !== undefined)) return c
            const f = control(c, label)
            if (f) return f
        }
        return null
    }
    function choice(item) {
        for (const c of item.children || []) {
            if (c.visible && c.currentIndex !== undefined && c.model && String(c.model[1]).indexOf("WebDAV") === 0) return c
            const f = c.visible ? choice(c) : null
            if (f) return f
        }
        return null
    }
    function fill(label, text) {
        const c = control(page(), label)
        check(c !== null, "field shown: " + label)
        if (c) c.text = text
    }
    property Timer davDriver: Timer {
        interval: 600
        repeat: true
        running: t.davUrl !== ""
        onTriggered: {
            t.step++
            if (t.davJoin) switch (t.step) {
            case 1:
                t.page().joining = true
                t.choice(t.page()).currentIndex = 1
                break
            case 2:
                t.fill("Address (https://…)", t.davUrl)
                t.fill("User name", "me")
                t.fill("Storage password (or app password)", "storage-pw")
                t.fill("Vault password", "vault password 1")
                t.shot("d4-join")
                t.lastSync = null
                t.control(t.page(), "Sign in and download").clicked()
                break
            case 3:
                if (t.backend.syncBusy || t.lastSync === null) { if (++t.waits < 80) t.step--; break }
                t.check(t.lastSync.ok && t.backend.unlocked, "joined from storage: " + t.lastSync.message)
                t.check(JSON.parse(t.backend.listTasks("view:all", "Over WebDAV")).length === 1, "the to-do arrived")
                break
            case 4:
                t.log("DONE failures=" + t.failures)
                Qt.exit(t.failures === 0 ? 0 : 1)
            } else switch (t.step) {
            case 1:
                t.check(t.backend.createVault("vault password 1"), "new vault")
                t.backend.quickAddTask("Over WebDAV", "view:inbox")
                break
            case 2:
                app.showSection("settings")
                break
            case 3:
                t.choice(t.page()).currentIndex = 1
                break
            case 4:
                t.check(t.control(t.page(), "First device only (from the server admin)") === null, "no invite code for storage")
                t.fill("https://cloud.example.com", t.davUrl)
                t.fill("Your user name there", "me")
                t.fill("App password, not your vault password", "wrong")
                t.lastSync = null
                t.control(t.page(), "Start syncing").clicked()
                break
            case 5:
                if (t.backend.syncBusy || t.lastSync === null) { if (++t.waits < 80) t.step--; break }
                t.waits = 0
                t.check(!t.lastSync.ok && !JSON.parse(t.backend.syncInfo()).configured, "wrong storage password: " + t.lastSync.message)
                t.page().flickable.contentY = 420
                t.shot("d1-refused")
                t.fill("App password, not your vault password", "storage-pw")
                t.page().flickable.contentY = 420
                t.shot("d2-form")
                t.lastSync = null
                t.control(t.page(), "Start syncing").clicked()
                break
            case 6: {
                if (t.backend.syncBusy || t.lastSync === null) { if (++t.waits < 80) t.step--; break }
                const info = JSON.parse(t.backend.syncInfo())
                t.check(t.lastSync.ok && info.kind === "webdav" && info.pending === 0, "storage set up: " + JSON.stringify(info))
                t.page().flickable.contentY = 420
                t.shot("d3-set-up")
                break
            }
            case 7:
                t.log("DONE failures=" + t.failures)
                Qt.exit(t.failures === 0 ? 0 : 1)
            }
        }
    }

    property Timer driver: Timer {
        interval: 600
        repeat: true
        running: t.joinFolder === "" && t.davUrl === ""
        onTriggered: {
            t.step++
            switch (t.step) {
            case 1:
                t.check(!t.backend.vaultExists, "fresh vault dir")
                t.shot("01-create-vault")
                t.check(t.cardFits(), "sign-in card holds its contents")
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
                devtools.type(t.app, "Typed title")
                t.check(t.findEditor(ed).title === "Typed title", "typing goes to a new note's title: " + t.findEditor(ed).title)
                t.findEditor(ed).title = ""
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
                t.textSizeStaysOut(t.findEditor(t.app.pageStack.currentItem))
                // folders
                const np = t.app.pageStack.get(0)
                t.check(t.backend.addFolder("Recipes") === "Recipes", "folder created")
                t.check(t.backend.setFolder(t.noteId, " Outdoors / Trips "), "note moved to a new folder")
                const fs = JSON.parse(t.backend.noteFolders()).map(f => f.path + ":" + f.count).join(",")
                t.check(fs === "Outdoors:0,Outdoors/Trips:1,Recipes:0", "folder tree: " + fs)
                np.folder = "Recipes"
                t.check(np.notes.length === 0, "empty folder shows no notes")
                np.folder = "*"
                t.check(np.notes.length === 1, "All notes shows it")
                np.folder = "Outdoors/Trips"
                t.check(np.notes.length === 1 && np.expanded["Outdoors"] === true, "folder selected and its parent expanded")
                const extra = t.backend.createItem("note", "Packing list")
                t.backend.setFolder(extra, "Outdoors/Trips")
                t.backend.setFlag(extra, "pinned", "true")
                np.refresh()
                t.check(np.notes.length === 2 && np.notes[0].id === extra && np.hasPinned, "pinned note on top of the folder")
                t.shot("03-note-editor")
                t.checkPanes("notes")
                const missing = ["user-trash", "configure", "list-add", "format-text-bold", "folder", "object-locked"].filter(n => !devtools.hasIcon(n))
                t.check(missing.length === 0, "icons are there" + (missing.length ? ", but not " + missing : ""))
                t.check(Qt.colorEqual(t.findEditor(t.app.pageStack.get(1)).textArea.palette.link, "#b7adff"), "links have our color: " + t.findEditor(t.app.pageStack.get(1)).textArea.palette.link)
                t.check(Qt.colorEqual(t.app.Kirigami.Theme.linkColor, "#b7adff"), "pages have our colors: " + t.app.Kirigami.Theme.linkColor)
                break
            }
            case 6: {
                // real mouse drags: note → folder, folder → folder, note → "Not in a folder".
                // drag() runs the event loop between moves: pause this timer so
                // the next step can't start in the middle of a drag.
                t.driver.stop()
                const np = t.app.pageStack.get(0)
                np.folder = "*"
                np.refresh()
                const a = np.notePoint(t.noteId), b = np.folderPoint("Recipes")
                t.check(!!a && !!b, "rows found on screen")
                if (a && b) t.devtools.drag(t.app, a.x, a.y, b.x, b.y)
                t.check(JSON.parse(t.backend.loadItem(t.noteId)).folder === "Recipes", "note dragged onto a folder")
                const f1 = np.folderPoint("Recipes"), f2 = np.folderPoint("Outdoors")
                if (f1 && f2) t.devtools.drag(t.app, f1.x, f1.y, f2.x, f2.y)
                t.check(JSON.parse(t.backend.loadItem(t.noteId)).folder === "Outdoors/Recipes", "folder dragged into a folder, note went with it")
                np.folder = "Outdoors/Recipes"
                np.revealFolder("Outdoors/Recipes")
                np.refresh()
                const c = np.notePoint(t.noteId), d = np.folderPoint("Outdoors")
                if (c && d) t.devtools.drag(t.app, c.x, c.y, d.x, d.y)
                t.check(JSON.parse(t.backend.loadItem(t.noteId)).folder === "Outdoors", "note dragged up a level")
                const e = np.folderPoint("Outdoors/Recipes"), g = np.folderPoint("Outdoors/Trips")
                if (e && g) t.devtools.drag(t.app, e.x, e.y, g.x, g.y)
                t.check(JSON.parse(t.backend.noteFolders()).some(f => f.path === "Outdoors/Trips/Recipes"), "folder nested by drag")
                const h = np.folderPoint("Outdoors"), k = np.folderPoint("Outdoors/Trips/Recipes")
                if (h && k) t.devtools.drag(t.app, h.x, h.y, k.x, k.y)
                t.check(JSON.parse(t.backend.noteFolders()).some(f => f.path === "Outdoors"), "folder can't be dropped into its own subfolder")
                t.backend.setFolder(t.noteId, "Outdoors/Trips")
                t.driver.start()
                break
            }
            case 7: {
                t.check(t.backend.renameFolder("Outdoors", "Outside") === "Outside", "folder renamed")
                t.check(JSON.parse(t.backend.loadItem(t.noteId)).folder === "Outside/Trips", "note followed the rename")
                t.check(t.backend.deleteFolder("Outside/Trips"), "folder deleted")
                const it = JSON.parse(t.backend.loadItem(t.noteId))
                t.check(it.folder === "Outside" && !it.deleted, "note moved up, not trashed")
                const pl = JSON.parse(t.backend.listNotes("*", "Packing list"))
                if (pl.length === 1) t.backend.purgeItem(pl[0].id)
                t.app.showSection("memo")
                break
            }
            case 8: {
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
            case 9: {
                const p = t.page()
                t.check(p.memos.length === 3, "3 memos listed (" + p.memos.length + ")")
                t.check(p.memos.length > 0 && p.memos[0].title === "Gate code", "pinned memo first")
                t.check(p.memos.filter(m => m.pinned).length === 1, "one pinned memo in its own section")
                const back = JSON.parse(t.backend.backlinks(t.noteId))
                t.check(back.length === 1 && back[0].section === "memo", "memo → note backlink")
                t.shot("04-memos")
                t.backend.setFlag(t.memoA, "archived", "true")
                break
            }
            case 10:
                t.check(t.page().memos.length === 2, "archived memo hidden")
                t.page().edit(t.memoB)
                break
            case 11:
                t.shot("05-memo-dialog")
                break
            case 12:
                t.backend.deleteItem(t.memoB)
                t.app.showSection("trash")
                break
            case 13:
                t.check(t.page().items.length === 1, "one item in trash")
                t.check(["note", "memo", "task", "habit", "journal", "date"].every(k => !!t.page().sectionNames[k]), "every kind of item has a name in the trash")
                t.shot("06-trash")
                t.app.showSection("note", t.noteId)
                break
            case 14:
                t.shot("07-note-via-link")
                t.backend.lock()
                break
            case 15:
                t.check(!t.backend.unlocked, "locked")
                t.check(!t.backend.unlock("wrong password"), "wrong password rejected")
                t.check(t.backend.lastError === "Wrong password.", "wrong password message")
                t.shot("08-unlock-error")
                t.check(t.backend.unlock("correct horse battery"), "unlock")
                break
            case 16: {
                const notes = JSON.parse(t.backend.listItems("note", "", false))
                t.check(notes.length === 1 && notes[0].title === "Camping", "data after unlock")
                const found = JSON.parse(t.backend.listItems("note", "tent", false))
                t.check(found.length === 1, "search finds body text")
                t.check(t.backend.changePassword("correct horse battery", "new password 2"), "change password")
                t.backend.lock()
                t.check(t.backend.unlock("new password 2"), "unlock with new password")
                break
            }
            case 17: {
                // recovery key: made in Settings, used on the unlock screen
                if (t.recPhase === 0) {
                    t.app.showSection("settings")
                    t.check(!JSON.parse(t.backend.recoveryInfo()).on, "no recovery key at first")
                    t.page().recoveryDialog.open()
                    t.recPhase++; t.step--; break
                }
                if (t.recPhase === 1) {
                    const d = t.page().recoveryDialog
                    t.recWords = d.words
                    t.check(d.list.length === 24 && !JSON.parse(t.backend.recoveryInfo()).on, "24 words shown, not in use yet")
                    t.shot("08-recovery-words")
                    d.next()
                    d.fields[0].text = d.list[d.ask[0]]
                    d.fields[1].text = "nonsense"
                    d.fields[2].text = "new password 2"
                    d.next()
                    t.check(d.visible && d.error.indexOf("Word " + (d.ask[1] + 1)) === 0, "a wrong word is noticed: " + d.error)
                    d.fields[1].text = " " + d.list[d.ask[1]].toUpperCase()
                    d.fields[2].text = "not it"
                    d.next()
                    t.check(d.visible && d.error === "Wrong password.", "needs the password: " + d.error)
                    d.fields[2].text = "new password 2"
                    t.recPhase++; t.step--; break
                }
                if (t.recPhase === 2) {
                    const d = t.page().recoveryDialog
                    t.shot("08-recovery-check")
                    d.next()
                    t.check(JSON.parse(t.backend.recoveryInfo()).on && t.page().recovery.on && d.words === "", "recovery key on, words gone")
                    t.page().showRecovery()
                    t.recPhase++; t.step--; break
                }
                if (t.recPhase === 3) {
                    if (++t.waits < 3) { t.step--; break } // the dialog fades out
                    t.waits = 0
                    t.shot("08-recovery-settings")
                    t.check(JSON.parse(t.backend.keySlots()).length === 0, "it isn't listed as a security key")
                    t.backend.lock()
                    t.recPhase++; t.step--; break
                }
                if (t.recPhase === 4) {
                    const p = t.page()
                    t.check(p.hasRecovery && !p.useKey && !p.recovering, "unlock screen knows of the recovery key")
                    p.recovering = true
                    const f = p.recoveryFields.fields
                    f[0].text = t.recWords.split(" ").reverse().join(" ")
                    f[1].text = "new password 3"
                    f[2].text = "new password"
                    p.submitRecovery(false)
                    t.check(p.backend.lastError === "The passwords don't match.", "new password typed twice")
                    f[2].text = "new password 3"
                    t.recDone = null
                    p.submitRecovery(false)
                    t.recPhase++; t.step--; break
                }
                if (t.recPhase === 5) {
                    if (t.recDone === null && ++t.waits < 40) { t.step--; break }
                    t.waits = 0
                    t.check(t.recDone && !t.recDone.ok && !t.backend.unlocked && t.cardFits(), "misplaced words refused: " + t.backend.lastError)
                    t.shot("08-recovery-unlock")
                    const p = t.page()
                    p.recoveryFields.fields[0].text = t.recWords
                    t.recDone = null
                    p.submitRecovery(false)
                    t.recPhase++; t.step--; break
                }
                if (t.recPhase === 6) {
                    if (t.recDone === null && ++t.waits < 40) { t.step--; break }
                    t.waits = 0
                    t.check(t.recDone && t.recDone.ok && t.backend.unlocked, "recovery key unlocks: " + JSON.stringify(t.recDone))
                    t.check(!JSON.parse(t.backend.recoveryInfo()).on, "and is used up")
                    t.backend.lock()
                    t.check(!t.backend.unlock("new password 2") && t.backend.unlock("new password 3"), "the new password counts")
                    t.check(t.backend.changePassword("new password 3", "new password 2"), "back to the old one")
                    t.recPhase++
                }
                const md = t.backend.exportTo("note", "markdown", t.outDir + "/export-notes", "")
                t.check(md.indexOf("Exported 1 note") === 0 && md.indexOf("export-notes.zip") > 0, "markdown export: " + md)
                const html = t.backend.exportTo("memo", "html", t.outDir + "/export-memos.html", "")
                t.check(html.indexOf("Exported 2 memos") === 0, "html export: " + html)
                const all = t.backend.exportTo("", "backup", t.outDir + "/export-all.zip", "")
                t.check(all.indexOf("Exported 3 items") === 0, "backup export: " + all)
                t.check(t.backend.exportFileName("", "backup").match(/^Tenebrary backup \d{4}-\d\d-\d\d\.zip$/) !== null,
                        "default backup name: " + t.backend.exportFileName("", "backup"))
                t.check(t.backend.exportTo("note", "nope", t.outDir + "/x", "") === "", "unknown format rejected")
                const enc = t.backend.exportTo("", "backup", t.outDir + "/export-enc.zip", "a long backup password")
                t.check(enc.indexOf("export-enc.zip.age") > 0 && enc.indexOf("encrypted") > 0, "encrypted backup: " + enc)
                t.check(t.backend.exportTo("", "backup", t.outDir + "/export-short", "short") === "", "short backup password refused")
                t.app.showSection("note")
                break
            }
            case 18:
                t.page().openExport()
                break
            case 19:
                t.check(t.app.globalDrawer.drawerOpen && t.app.section === "note", "sidebar back after lock/unlock")
                t.shot("09-export-dialog")
                break
            case 20: {
                t.check(t.backend.importFrom("backup", t.outDir + "/export-enc.zip.age", "") === "" && t.backend.lastError === "needs-password",
                        "encrypted backup asks for its password")
                t.check(t.backend.importFrom("backup", t.outDir + "/export-enc.zip.age", "wrong password here") === ""
                        && t.backend.lastError === "Wrong password for this file.", "wrong backup password refused")
                const encIn = t.backend.importFrom("backup", t.outDir + "/export-enc.zip.age", "a long backup password")
                t.check(encIn.length > 0, "encrypted backup imports with its password: " + encIn)
                const same = t.backend.importFrom("backup", t.outDir + "/export-all.zip", "")
                t.check(same.indexOf("Restored 0 items.") === 0 && same.indexOf("3 items were already here.") > 0,
                        "backup into same vault skips: " + same)
                const md = t.backend.importFrom("markdown", t.outDir + "/export-notes.zip", "")
                t.check(md.indexOf("Imported 1 note.") === 0, "markdown import: " + md)
                const again = t.backend.importFrom("markdown", t.outDir + "/export-notes.zip", "")
                t.check(again.indexOf("Imported 0 notes.") === 0, "markdown re-import skipped: " + again)
                t.check(t.backend.importFrom("anchor", t.outDir + "/export-notes.zip", "") === ""
                        && t.backend.lastError === "Import failed: This isn't an Anchor export (no manifest.json inside).",
                        "wrong file for Anchor explained: " + t.backend.lastError)
                const notes = JSON.parse(t.backend.listItems("note", "", false))
                t.check(notes.length === 2, "imported note listed (" + notes.length + ")")
                t.page().openImport("anchor")
                break
            }
            case 21:
                if (++t.waits < 3) { t.step--; break } // the dialog fades in
                t.waits = 0
                t.shot("10-import-dialog")
                break
            // --- security key (simulated: PIM_FAKE_FIDO=1, PIN 123456) ---
            case 22:
                t.page().closeImport()
                // Never talk to real hardware from a test: a wrong PIN costs
                // one of the key's retries.
                if (!t.backend.simulatedKey()) {
                    t.log("security-key steps skipped (set PIM_FAKE_FIDO=1 for the simulated key)")
                    t.step = 29
                    break
                }
                t.check(JSON.parse(t.backend.keySlots()).length === 0, "no security keys at first")
                t.check(t.backend.keysConnected() === 1, "simulated key connected")
                t.app.showSection("settings")
                t.backend.addKey("Test key", "000000")
                break
            case 23:
                if (t.lastKey.ok === null && ++t.waits < 20) { t.step--; break } // a busy computer takes longer
                t.waits = 0
                t.check(t.lastKey.ok === false && t.lastKey.message === "Wrong security-key PIN.",
                        "wrong key PIN on enrol rejected: " + t.lastKey.message)
                t.lastKey = { ok: null, message: "" }
                t.backend.addKey("Test key", "123456")
                break
            case 24: {
                if (t.lastKey.ok === null && ++t.waits < 20) { t.step--; break } // a busy computer takes longer
                t.waits = 0
                t.check(t.lastKey.ok === true, "key enrolled: " + t.lastKey.message)
                const slots = JSON.parse(t.backend.keySlots())
                t.check(slots.length === 1 && slots[0].label === "Test key", "key listed")
                t.page().refreshKeys()
                break
            }
            case 25:
                t.shot("11-settings-keys")
                t.backend.lock()
                break
            case 26:
                t.check(t.page().useKey === true, "unlock screen offers the key first")
                t.shot("12-unlock-key")
                t.backend.unlockWithKey("999999")
                break
            case 27:
                if (t.backend.lastError !== "Wrong security-key PIN." && ++t.waits < 20) { t.step--; break } // a busy computer takes longer
                t.waits = 0
                t.check(!t.backend.unlocked && t.backend.lastError === "Wrong security-key PIN.",
                        "wrong PIN at unlock: " + t.backend.lastError)
                t.backend.unlockWithKey("123456")
                break
            case 28: {
                if (!t.backend.unlocked && ++t.waits < 20) { t.step--; break } // a busy computer takes longer
                t.waits = 0
                t.check(t.backend.unlocked, "unlocked with security key")
                const notes = JSON.parse(t.backend.listItems("note", "", false))
                t.check(notes.length === 2, "data readable after key unlock (" + notes.length + ")")
                t.backend.lock()
                t.check(t.backend.unlock("new password 2"), "password still works with a key enrolled")
                const id = JSON.parse(t.backend.keySlots())[0].id
                t.check(t.backend.removeKey(id), "key removed")
                t.check(JSON.parse(t.backend.keySlots()).length === 0, "no keys after removal")
                t.backend.lock()
                break
            }
            case 29:
                if (!t.backend.unlocked) {
                    t.check(t.page().useKey === false, "unlock screen back to password after removal")
                    t.check(t.backend.unlock("new password 2"), "final unlock")
                }
                break
            // --- to-dos ---
            case 30:
                t.check(t.backend.unlocked, "unlocked at the end")
                t.app.showSection("task")
                break
            case 31: {
                const tp = t.page()
                t.check(tp.scope === "view:today", "to-dos open on Today")
                const a = t.backend.quickAddTask("Pay rent tomorrow 5pm !high #home ~Bills every month", tp.scope)
                const b = t.backend.quickAddTask("Water plants", tp.scope)
                const c = t.backend.quickAddTask("Renew tags !2", "view:inbox")
                t.check(a && b && c, "quick add")
                const da = JSON.parse(t.backend.taskDetail(a))
                t.check(da.list === "Bills" && da.priority === 3 && da.repeat === "every month" && da.dueText.indexOf("Tomorrow 5:00") === 0
                        && da.tags[0] === "home", "quick add understood: " + da.list + "|" + da.dueText + "|" + da.repeat)
                t.check(JSON.parse(t.backend.taskDetail(b)).dueText === "Today", "added in Today gets today's date")
                tp.refresh()
                t.check(tp.tasks.length === 1 && tp.tasks[0].id === b, "Today lists today's task")
                const ov = JSON.parse(t.backend.taskOverview())
                t.check(ov.lists.length === 1 && ov.lists[0].name === "Bills" && ov.views.inbox === 2 && ov.views.next7 === 2,
                        "views and lists counted: " + JSON.stringify(ov.views))
                // repeating: completing moves it on, stays open
                const msg = t.backend.setTaskDone(a, true)
                const da2 = JSON.parse(t.backend.taskDetail(a))
                t.check(msg.indexOf("Next: ") === 0 && !da2.done && da2.historyCount === 1, "repeating task moved on: " + msg)
                // one-off: done, in Completed, reopen
                t.backend.setTaskDone(c, true)
                t.check(JSON.parse(t.backend.listTasks("view:completed", "")).some(x => x.id === c), "completed task listed")
                t.backend.setTaskDone(c, false)
                t.check(!JSON.parse(t.backend.taskDetail(c)).done, "task reopened")
                // subtasks + edits
                const s1 = t.backend.addSubtask(c, "Find insurance card")
                t.backend.addSubtask(c, "Pay online")
                t.backend.setTaskDone(s1, true)
                const dc = JSON.parse(t.backend.taskDetail(c))
                t.check(dc.subtasks === 2 && dc.subtasksDone === 1 && dc.subtaskItems.length === 2, "subtasks")
                t.check(t.backend.updateTask(c, JSON.stringify({ due: JSON.parse(t.backend.parseDue("12/29/2026 9am")), list: "Car", reminders: [30] })),
                        "task edited")
                const dc2 = JSON.parse(t.backend.taskDetail(c))
                t.check(dc2.list === "Car" && dc2.due.time === "09:00" && dc2.reminders[0] === 30, "edits saved")
                t.check(JSON.parse(t.backend.parseRepeat("every monday and thursday")).text === "every monday, thursday", "repeat text")
                // reminders: due 12/29/2026 9:00 AM, 30 min before → 8:30 AM local
                const [dy, dm, dd] = dc2.due.date.split("-").map(Number)
                const at = new Date(dy, dm - 1, dd, 8, 30).getTime()
                const hit = JSON.parse(t.backend.dueReminders(at - 1000, at + 1000))
                t.check(hit.length === 1 && hit[0].id === c && /^Due .+ 9:00 AM · Car$/.test(hit[0].body),
                        "reminder goes off at 8:30: " + JSON.stringify(hit))
                t.check(JSON.parse(t.backend.dueReminders(at + 1000, at + 60000)).length === 0, "reminder only once")
                tp.scope = "view:all"
                tp.open(a)
                break
            }
            case 32: {
                // calendar: open it, check days, add a task on a picked day
                const tp = t.app.pageStack.get(0)
                tp.scope = "view:calendar"
                const cal = JSON.parse(t.backend.tasksCalendar("2026-12-01", "2027-03-31"))
                t.check(cal["2026-12-29"] && cal["2026-12-29"].some(x => x.title === "Renew tags"), "calendar shows a task on its day")
                // (created "tomorrow": which months follow depends on the run date)
                const isoIn = n => { const x = new Date(); x.setDate(x.getDate() + n); return x.getFullYear() + "-" + ("0" + (x.getMonth() + 1)).slice(-2) + "-" + ("0" + x.getDate()).slice(-2) }
                const ahead = JSON.parse(t.backend.tasksCalendar(isoIn(2), isoIn(150)))
                const rentMonths = Object.keys(ahead).filter(k => ahead[k].some(x => x.repeat && x.title.indexOf("Pay rent") === 0)).map(k => k.slice(0, 7))
                t.check(rentMonths.length >= 2 && rentMonths[0] !== rentMonths[1], "repeating task shows on future months: " + JSON.stringify(rentMonths))
                const onDay = t.backend.quickAddTask("Oil change 8am", "date:2027-01-05")
                const od = JSON.parse(t.backend.taskDetail(onDay))
                t.check(od.due.date === "2027-01-05" && od.due.time === "08:00", "quick add on a picked day keeps the time")
                break
            }
            case 33: {
                const cp = t.app.pageStack.depth > 1 ? t.app.pageStack.get(1) : null
                if (cp) {
                    const right = cp.mapToItem(t.app.contentItem, cp.width, 0).x
                    t.check(right <= t.app.width + 1 && cp.width > 300, "the to-do beside the calendar fits: " + Math.round(cp.width) + " wide, ends at " + Math.round(right))
                } else t.check(false, "a to-do is open beside the calendar")
                t.shot("14-calendar")
                t.shotBig("14-calendar-big", 1.5)
                t.app.pageStack.get(0).scope = "view:all"
                const tp = t.app.pageStack.get(0)
                t.check(tp.tasks.length === 4, "back from the calendar, the list shows its tasks: " + tp.tasks.length)
                const pr = tp.tasks.find(x => x.title === "Pay rent")
                if (pr) tp.open(pr.id)
                break
            }
            case 34: {
                const dp = t.page()
                t.check(dp.itemId !== undefined && dp.title === "Pay rent", "task details open: " + dp.title)
                // edit the title and notes in the detail page's editor
                const rich = t.findEditor(dp)
                rich.title = "Pay rent (online)"
                rich.handler.setHtml("<p>Portal: landlord site</p>")
                rich.dirty = true
                rich.save()
                const after = JSON.parse(t.backend.taskDetail(dp.itemId))
                t.check(after.title === "Pay rent (online)" && after.repeat === "every month" && after.list === "Bills",
                        "title and notes saved, task fields kept")
                // a time next to the date; each keeps the other
                const day = dp.t.due.date, had = dp.t.due.time || null
                dp.setDueTime("17:30")
                t.check(dp.t.due.date === day && dp.t.due.time === "17:30" && dp.timeText === "5:30 PM" && dp.t.dueText === dp.dayText + " 5:30 PM",
                        "time added to the due date: " + dp.dayText + " | " + dp.timeText)
                dp.setDueDay("2027-03-04")
                t.check(dp.t.due.date === "2027-03-04" && dp.t.due.time === "17:30", "another day keeps the time")
                for (const x of ["00:05", "09:00", "12:00", "17:30", "23:59"]) {
                    dp.timePicker.show(x)
                    t.check(dp.timePicker.current() === x, "time picker reads and gives " + x + ": " + dp.timePicker.current())
                }
                dp.setDueTime(null)
                t.check(dp.t.due.date === "2027-03-04" && !dp.t.due.time && dp.timeText === "", "time removed, date kept")
                dp.patch({ due: null, reminders: [] })
                dp.setDueTime("23:59")
                t.check(JSON.stringify(dp.t.reminders) === "[0]", "a new time reminds at that time: " + JSON.stringify(dp.t.reminders))
                t.check(dp.t.due && dp.t.due.time === "23:59" && dp.dayText === "Today", "a time alone means today: " + dp.t.dueText)
                dp.patch({ due: { date: day, time: "17:30" } })
                dp.timePicker.selected = "17:30"
                dp.timePicker.open()
                t.shot("13-tasks")
                t.checkHeader(t.app.pageStack.get(1), "to-do")
                t.checkPanes("to-dos")
                break
            }
            case 35:
                t.check(t.page().timePicker.current() === "17:30", "time picker opens on the task's time")
                t.shot("13-task-time")
                t.page().timePicker.close()
                for (const n of ["Grocery list", "Furnace filter sizes", "Wi-Fi passwords to rotate", "Book ideas"]) {
                    const id = t.backend.createItem("note", n)
                    t.backend.saveItem(id, n, "<p>Some text for " + n + "</p>", "")
                }
                let longText = ""
                for (let i = 1; i <= 80; i++) longText += "<p>Paragraph " + i + "</p>"
                t.longNote = t.backend.createItem("note", "Long note")
                t.backend.saveItem(t.longNote, "Long note", longText, "")
                t.app.showSection("note")
                break
            case 36: {
                const np = t.app.pageStack.get(0)
                const n = JSON.parse(t.backend.listNotes("*", "")).length
                t.check(np.totalCount() === n && np.unfiledCount() === JSON.parse(t.backend.listNotes("", "")).length,
                        "note counts: all " + np.totalCount() + "/" + n + ", unfiled " + np.unfiledCount())
                t.shot("15-notes-list")
                // tabs
                const ids = JSON.parse(t.backend.listNotes("*", "")).map(x => x.id)
                np.open(ids[1])
                np.open(t.longNote, true)
                t.check(np.tabs.length === 2 && np.currentId === t.longNote, "second note opened in a new tab")
                np.open(ids[2])
                t.check(np.tabs.length === 2 && np.tabs[0] === ids[1] && np.tabs[1] === ids[2], "plain click replaced the current tab")
                np.open(ids[1])
                t.check(np.tabs.length === 2 && t.app.pageStack.get(1).itemId === ids[1], "clicking an open note switches to its tab")
                np.open(t.longNote, true)
                break
            }
            case 37: {
                const ed = t.app.pageStack.get(1)
                const rich = t.findEditor(ed)
                t.check(ed.itemId === t.longNote && rich.textArea.cursorPosition === 0, "note opens at the top")
                t.shot("16-note-tabs")
                t.shotLight("16-note-tabs-light")
                const np = t.app.pageStack.get(0)
                np.closeTab(t.longNote)
                t.check(np.tabs.length === 2 && np.currentId !== t.longNote && t.app.pageStack.depth === 2, "closing a tab shows the next")
                ed.closePane()
                break
            }
            case 38: {
                const np = t.app.pageStack.get(0)
                t.check(t.app.pageStack.depth === 1 && np.tabs.length === 0 && np.currentId === "", "close button closes the pane")
                // long memo: cut to a similar size with Read more
                let lines = ""
                for (let i = 1; i <= 30; i++) lines += "<p>Line " + i + " of a long memo</p>"
                const m = t.backend.createItem("memo", "Long memo")
                t.backend.saveItem(m, "Long memo", lines, "")
                const card = (title, color, html, pin) => {
                    const id = t.backend.createItem("memo", title)
                    t.backend.saveItem(id, title, html, "")
                    if (color) t.backend.setFlag(id, "color", color)
                    if (pin) t.backend.setFlag(id, "pinned", "true")
                }
                card("Camping weekend", "green", "<ul><li class=\"unchecked\">Tent and stakes</li><li class=\"unchecked\">Stove fuel</li><li class=\"checked\">Book the site</li><li class=\"checked\">Sleeping bags</li></ul>", true)
                card("Truck service", "blue", "<p>Oil and filters every 25,000 miles. Ask about the left rear light.</p>", true)
                card("Gift ideas", "purple", "<ul><li>Headlamp</li><li>Good gloves</li><li>Coffee grinder</li></ul>", false)
                card("Paint colors", "yellow", "<p>Kitchen: warm white. Hall: the grey sample.</p>", false)
                card("", "", "<p>The gate sticks when it's below freezing.</p>", false)
                t.app.showSection("memo")
                break
            }
            case 39: {
                const mp = t.app.pageStack.get(0)
                const camp = mp.memos.find(m => m.title === "Camping weekend")
                t.check(camp.checks[0] === 2 && camp.checks[1] === 4, "checklist progress is counted")
                const before = mp.memos.length
                t.check(!mp.capture("   ") && mp.capture("a < b & c"), "capture bar saves a memo, not an empty one")
                mp.refresh()
                t.check(mp.memos.length === before + 1 && mp.memos.some(m => m.title === "a < b & c" && m.preview.length === 0), "captured text becomes the title, as typed")
                t.shot("17-memos-read-more")
                t.shotLight("17-memos-read-more-light")
                const heights = () => t.memoCards(mp, []).map(c => Math.round(c.height))
                const same = heights()
                t.check(same.length === mp.memos.length && same.every(h => h > 150 && h === same[0]), "memo cards are all the same size: " + same)
                mp.sameSize = false
                t.shot("17-memos-own-size")   // draws it, so the sizes are settled
                const own = heights()
                t.check(own.length === same.length && own.some(h => h !== own[0]), "switched off, each card fits its text: " + own)
                t.app.showSection("task")
                break
            }
            case 40: {
                // subtasks of subtasks, open a subtask, trash and restore together
                const tp = t.app.pageStack.get(0)
                tp.scope = "view:all"
                const top = tp.tasks.find(x => x.title === "Renew tags")
                const kids = JSON.parse(t.backend.taskDetail(top.id)).subtaskItems
                const sub = kids[0].id
                const subsub = t.backend.addSubtask(sub, "Call DMV")
                const ds = JSON.parse(t.backend.taskDetail(sub))
                t.check(ds.parentId === top.id && ds.subtasks === 1, "subtask has its own subtask and knows its parent")
                // the list shows subtasks under their task; the arrow folds them
                t.backend.saveItem(top.id, top.title, "<p>Bring the old plates</p><p>more</p>", "")
                t.backend.saveItem(sub, kids[0].title, "<p>In the glove box</p>", "")
                tp.refresh()
                const at = tp.rows.findIndex(r => r.task.id === top.id)
                t.check(tp.rows.slice(at, at + 4).map(r => r.depth).join() === "0,1,2,1", "subtasks listed under their task")
                t.check(tp.rows[at].task.noteLine === "Bring the old plates" && tp.rows[at + 1].task.noteLine === "In the glove box",
                        "first note line on the task and its subtask")
                const n = tp.rows.length
                tp.setCollapsed(tp.rows[at].task, true)
                t.check(tp.rows.length === n - 3, "folding hides the subtasks")
                tp.setCollapsed(tp.rows[at].task, false)
                t.check(tp.rows.length === n, "unfolding shows them again")
                tp.open(top.id)
                break
            }
            case 41: {
                const dp = t.app.pageStack.get(1)
                const kids = dp.t.subtaskItems
                dp.openTask(kids[0].id)
                // (opened a step early so it is on screen for its screenshot)
                t.backend.updateTask(dp.itemId, JSON.stringify({ due: { date: "2026-12-29", time: "17:00" } }))
                dp.reload()
                dp.pickDue()
                break
            }
            case 42: {
                const dp = t.app.pageStack.get(1)
                t.check(!!dp.t.parentId && dp.t.subtaskItems.length === 1, "subtask opened in the pane with its own subtasks")
                t.shot("18b-date-picker")
                // due-date calendar: any month and year; a set time is kept
                t.check(dp.duePicker.year === 2026 && dp.duePicker.month === 11 && dp.duePicker.shortcuts.length === 4, "date picker opens on the due month")
                dp.duePicker.shift(1)
                t.check(dp.duePicker.year === 2027 && dp.duePicker.month === 0, "next month rolls into the next year")
                dp.duePicker.year = 2028
                dp.duePicker.month = 1
                t.check(dp.duePicker.iso(new Date(dp.duePicker.gridStart)) <= "2028-02-01", "grid covers the picked month")
                dp.duePicker.choose("2028-02-29")
                t.check(dp.t.due.date === "2028-02-29" && dp.t.due.time === "17:00", "picked day saved, time kept: " + JSON.stringify(dp.t.due))
                t.shot("18-subtask")
                t.shotLight("18-subtask-light")
                // calendar hides completed
                const tp = t.app.pageStack.get(0)
                const water = JSON.parse(t.backend.listTasks("view:all", "")).find(x => x.title === "Water plants")
                t.backend.setTaskDone(water.id, true)
                const today = new Date(); const iso = today.getFullYear() + "-" + String(today.getMonth() + 1).padStart(2, "0") + "-" + String(today.getDate()).padStart(2, "0")
                const cal = JSON.parse(t.backend.tasksCalendar(iso, iso))
                t.check(!(cal[iso] || []).some(x => x.id === water.id), "calendar hides completed tasks")
                // trash the parent: subtasks go with it and come back with it
                const top = JSON.parse(t.backend.taskDetail(dp.t.parentId))
                t.backend.deleteItem(top.id)
                const trash = JSON.parse(t.backend.trashItems())
                t.check(trash.some(x => x.id === top.id) && !trash.some(x => x.id === dp.itemId), "subtasks go to the trash with their task")
                t.backend.restoreItem(top.id)
                t.check(!JSON.parse(t.backend.taskDetail(dp.itemId)).deleted && JSON.parse(t.backend.taskDetail(top.id)).subtasks === 2,
                        "restoring brings the subtasks back")
                tp.open("")
                break
            }
            case 43: {
                t.check(t.app.pageStack.depth === 1, "task pane closes")
                // OpenTodo import, end to end through the backend
                const ex = {
                    format: "opentodo-export",
                    projects: [{ id: "p1", name: "Tech" }, { id: "p2", name: "Computer", parent_id: "p1" }],
                    labels: [{ id: "11111111-1111-1111-1111-111111111111", name: "maintenance" }],
                    tasks: [
                        { id: "o1", title: "Homelab updates", project_id: "p2", priority: 2, due: { date: "2027-01-02" },
                          recurrence: "every 1st saturday", labels: ["11111111-1111-1111-1111-111111111111"], description: "All **hosts**" },
                        { id: "o2", title: "Reboot pi", parent_id: "o1", project_id: "p2" },
                        { id: "o3", title: "Drink water", habit: true, recurrence: "every day" }
                    ],
                    reminders: [{ id: "m1", task_id: "o1", kind: "relative", offset_minutes: 60 }]
                }
                const file = t.outDir + "/opentodo-export.json"
                t.check(t.devtools.writeText(file, JSON.stringify(ex)), "sample OpenTodo export written")
                const msg = t.backend.importFrom("opentodo", file, "")
                t.check(msg.indexOf("Imported 2 to-dos and 1 habit.") === 0, "OpenTodo import: " + msg)
                const tp = t.app.pageStack.get(0)
                tp.scope = "list:Tech/Computer"
                tp.refresh()
                const hl = tp.tasks.find(x => x.title === "Homelab updates")
                t.check(!!hl && hl.repeat === "every 1st saturday" && hl.tags.indexOf("maintenance") >= 0 && hl.subtasks === 1,
                        "imported task keeps its list, repeat, label and subtask")
                t.check(t.backend.importFrom("opentodo", file, "").indexOf("already imported") > 0, "importing it again adds nothing")
                if (hl) tp.open(hl.id)
                break
            }
            case 44:
                t.shot("19-opentodo-import")
                // ── Habits ──
                t.app.showSection("habit")
                break
            case 45: {
                const hp = t.app.pageStack.get(0)
                t.check(!!hp && hp.title === "Today", "habits page opens on Today")
                hp.scope = "all"
                const water = hp.habits.find(x => x.title === "Drink water")
                t.check(!!water && water.scheduleText === "every day" && water.goal === "check", "imported OpenTodo habit is listed")
                t.habitId = t.backend.createHabit("Stretch")
                t.check(t.habitId !== "", "create a habit")
                t.check(t.backend.createHabit("   ") === "", "a blank habit is refused")
                hp.refresh()
                const st = hp.habits.find(x => x.id === t.habitId)
                t.check(!!st && st.dueToday && !st.doneToday && st.week.length === 7 && st.week[6].state === "pending",
                        "new habit is due today with a 7-day strip")
                hp.check(t.habitId, "", "toggle", "")
                const st2 = hp.habits.find(x => x.id === t.habitId)
                t.check(st2 && st2.doneToday && st2.streak === 1 && st2.week[6].state === "done", "check off today: streak 1")
                t.check(!t.backend.habitCheck(t.habitId, "2999-01-01", "toggle", ""), "future days can't be checked")
                hp.scope = "today"
                hp.open(t.habitId)
                break
            }
            case 46: {
                const dp = t.page()
                t.check(!!dp && dp.itemId === t.habitId && dp.h.title === "Stretch", "habit pane opens")
                t.check(dp.h.history.length === 18 * 7, "history grid has 18 weeks")
                // a yesterday check-in makes it a 2-day streak
                const y = new Date(Date.now() - 86400000)
                const ys = y.getFullYear() + "-" + String(y.getMonth() + 1).padStart(2, "0") + "-" + String(y.getDate()).padStart(2, "0")
                dp.check(ys, "toggle", "")
                t.check(dp.h.stats.current === 2, "yesterday + today = streak 2 (got " + dp.h.stats.current + ")")
                // count goal with a unit, 3 times a week, a reminder
                dp.patch({ goal: "count", target: 8, unit: "glasses", schedule: { kind: "per_week", times: 3 }, reminders: ["8:00", "25:00", "20:30"] })
                t.check(dp.h.goal === "count" && dp.h.target === 8 && dp.h.unit === "glasses", "goal becomes 8 glasses a day")
                t.check(dp.h.scheduleText === "3 times a week" && dp.h.stats.unit === "weeks", "schedule: 3 times a week, streak in weeks")
                t.check(JSON.stringify(dp.h.reminders) === JSON.stringify(["08:00", "20:30"]), "reminder times cleaned up: " + JSON.stringify(dp.h.reminders))
                dp.check("", "set", "3")
                t.check(dp.h.progressText === "3 / 8 glasses" && !dp.h.doneToday, "partial count today: " + dp.h.progressText)
                dp.check("", "note", "after lunch")
                t.check(dp.h.noteToday === "after lunch" && dp.h.notesLog.length === 1, "check-in note saved")
                dp.patch({ schedule: { kind: "weekdays", days: [1, 3, 5] } })
                t.check(dp.h.scheduleText === "Mon, Wed, Fri", "weekday schedule: " + dp.h.scheduleText)
                t.shot("20-habit-detail")
                t.checkHeader(t.app.pageStack.get(1), "habit")
                t.checkPanes("habits")
                t.shotLight("20-habit-detail-light")
                break
            }
            case 47: {
                const dp = t.page()
                dp.patch({ archived: true })
                const hp = t.app.pageStack.get(0)
                hp.scope = "archived"
                t.check(hp.habits.some(x => x.id === t.habitId), "archived habit shows under Archived")
                hp.scope = "all"
                t.check(!hp.habits.some(x => x.id === t.habitId), "and not under All habits")
                dp.patch({ archived: false, schedule: { kind: "daily" }, goal: "check" })
                hp.scope = "today"
                hp.open("")
                // every other day, and today is a day off: still listed, last, with its next day
                const off = t.backend.createHabit("Strength")
                t.check(t.backend.updateHabit(off, JSON.stringify({ start: t.isoDay(-1), schedule: { kind: "every_n_days", n: 2 } })), "strength every other day, since yesterday")
                hp.refresh()
                const s = hp.habits[hp.habits.length - 1]
                t.check(s.id === off && s.offToday && !s.dueToday && s.nextText === "tomorrow", "a day off keeps the habit in Today: " + s.title + ", next " + s.nextText)
                break
            }
            case 48: {
                const hp = t.app.pageStack.get(0)
                t.check(hp.habits.every(h => (t.findRow(hp, h.id) || {}).overhang === 0), "the days of every habit fit in its row, lined up")
                t.shot("21-habits-today")
                t.shotLight("21-habits-today-light")
                // ── Journal ──
                t.app.showSection("journal")
                break
            }
            case 49: {
                const jp = t.app.pageStack.get(0)
                t.check(!!jp && jp.title === "Timeline" && jp.entries.length === 0, "journal opens on an empty timeline")
                jp.write()
                t.check(jp.entries.length === 1 && jp.overview.wroteToday && jp.overview.streak === 1, "write today: 1 entry, streak 1")
                t.journalId = jp.currentId
                break
            }
            case 50: {
                const ep = t.page()
                t.check(!!ep && ep.itemId === t.journalId && ep.e.date === t.isoDay(0), "entry pane opens on today")
                t.check(t.findEditor(ep).textArea.activeFocus, "typing goes to a new entry's text")
                const rich = t.findEditor(ep), column = rich.columnWidth
                for (const room of [200, 201]) {
                    rich.columnWidth = Math.floor(rich.textArea.width) - room
                    t.check(rich.textArea.leftPadding === 100, "text starts on a whole pixel, or its cursor isn't drawn: " + rich.textArea.leftPadding)
                }
                rich.columnWidth = column
                t.check(rich.textArea.bottomPadding <= 12, "long text runs to the window's edge, no empty strip: " + rich.textArea.bottomPadding)
                t.check(/^\d\d:\d\d$/.test(ep.e.time), "new entry gets the current time: " + ep.e.time)
                t.check(ep.setDay("yesterday") && ep.e.date === t.isoDay(-1), "type “yesterday” to move it: " + ep.e.date)
                t.check(!ep.setDay("someday"), "nonsense dates are refused")
                ep.patch({ mood: 4, location: "Denver", weather: "Snow, 28°F", time: "21:15", tags: ["winter"] })
                t.check(ep.e.mood === 4 && ep.e.moodLabel === "Good" && ep.e.location === "Denver" && ep.e.time === "21:15",
                        "mood, place, weather, time saved")
                t.check(!t.backend.updateJournal(t.journalId, JSON.stringify({ time: "25:00" })), "bad time refused")
                ep.editor_title_for_test = "Snow day"
                break
            }
            case 51: {
                const ep = t.page()
                const jp = t.app.pageStack.get(0)
                jp.refresh()
                const row = jp.entries.find(x => x.id === t.journalId)
                t.check(!!row && row.title === "Snow day" && row.words === 4 && row.preview[0].indexOf("Shoveled") === 0,
                        "title and text saved: " + JSON.stringify(row && { title: row.title, words: row.words }))
                t.check(jp.overview.streak === 1 && !jp.overview.wroteToday, "moved to yesterday: streak still 1 (today can still be written)")
                // a year ago today → On this day
                const lastYear = new Date(); lastYear.setFullYear(lastYear.getFullYear() - 1)
                const old = t.backend.createJournalEntry(jp.isoDay(lastYear))
                t.check(old !== "", "entry on a past day")
                jp.scope = "onthisday"
                t.check(jp.entries.length === 1 && jp.entries[0].id === old && jp.entries[0].yearsAgo === 1, "On this day shows last year's entry")
                jp.scope = "all"
                t.check(jp.entries.length === 2 && jp.entries[0].id === t.journalId, "timeline is newest first")
                const days = JSON.parse(t.backend.journalDays(t.isoDay(-1).slice(0, 7)))
                t.check(days[t.isoDay(-1)] && days[t.isoDay(-1)].mood === 4, "calendar dot carries the mood")
                ep.patch({ starred: true })
                jp.scope = "starred"
                t.check(jp.entries.length === 1 && jp.entries[0].id === t.journalId, "starred view")
                jp.scope = "all"
                t.searchJournal("driveway")
                t.check(jp.entries.length === 1, "search finds the entry by its text")
                t.searchJournal("")
                t.shot("22-journal")
                t.checkHeader(t.app.pageStack.get(1), "journal entry")
                t.checkPanes("journal")
                t.shotLight("22-journal-light")
                const has = text => t.texts(t.app.contentItem, []).indexOf(text) >= 0
                const due = () => JSON.parse(t.backend.parseDue("jan 5 2031 5pm")).text
                t.check(has("9:15 PM") && !has("21:15") && due().endsWith(" 5:00 PM"), "12-hour times: " + due())
                Ink.control.setClock24(true, false)
                t.check(has("21:15") && due().endsWith(" 17:00"), "24-hour times: " + due())
                Ink.control.setClock24(false, false)
                t.check(has("9:15 PM") && due().endsWith(" 5:00 PM"), "and back")
                t.check(t.backend.parseTime("9:15 pm") === "21:15" && t.backend.parseTime("nope") === "", "typed times are read")
                Ink.control.setTextScale(1.5, false)
                break
            }
            case 52:
                t.shot("22-journal-big")
                Ink.control.setTextScale(1, false)
                // Sync to a folder target (no server needed): setup uploads everything.
                app.showSection("settings")
                t.lastSync = null
                t.backend.syncSetup(t.outDir + "/sync-target", "", "", "")
                break
            case 53: {
                if (t.backend.syncBusy || t.lastSync === null) { if (++t.waits < 50) t.step--; break }
                t.waits = 0
                const info = JSON.parse(t.backend.syncInfo())
                t.check(t.lastSync.ok && info.configured && info.kind === "folder", "folder sync set up: " + JSON.stringify(t.lastSync))
                t.check(info.pending === 0 && /^Sent \d+ changes/.test(info.lastMessage), "everything sent: " + info.lastMessage)
                t.check(!t.backend.syncHasPending(), "nothing waiting after setup")
                const other = t.app.pageStack.get(0).otherWaysNote
                t.check(!!other && other.visible && other.text.includes("WebDAV"), "says how else it could sync: " + (other ? other.text : ""))
                t.page().flickable.contentY = 420 // the sync part
                t.shot("23-settings-sync")
                Ink.control.setTextScale(1.5, false)
                t.backend.quickAddTask("Synced task", "view:inbox")
                t.check(t.backend.syncHasPending(), "a new to-do waits to be sent")
                t.lastSync = null
                t.backend.syncNow()
                break
            }
            case 54: {
                if (Ink.scale > 1) { t.shot("23-settings-big"); Ink.control.setTextScale(1, false) }
                if (t.backend.syncBusy || t.lastSync === null) { if (++t.waits < 50) t.step--; break }
                t.waits = 0
                t.check(t.lastSync.ok && t.lastSync.message === "Sent 1 change", "second round sends just the change: " + t.lastSync.message)
                t.check(!t.backend.syncHasPending(), "nothing waiting after the round")
                t.lastSync = null
                t.backend.syncNow()
                break
            }
            case 55: {
                if (t.backend.syncBusy || t.lastSync === null) { if (++t.waits < 50) t.step--; break }
                t.waits = 0
                t.check(t.lastSync.ok && t.lastSync.message === "Up to date", "third round has nothing to do: " + t.lastSync.message)
                // Setting up again on another vault's target is refused.
                t.backend.syncDisable()
                t.check(!JSON.parse(t.backend.syncInfo()).configured, "sync can be turned off")
                t.lastSync = null
                t.backend.syncSetup(t.outDir + "/sync-target", "", "", "")
                break
            }
            case 56: {
                // phases: sync again, then change the password there and back
                if (t.pwPhase === 0) {
                    if (t.backend.syncBusy || t.lastSync === null) { if (++t.waits < 50) t.step--; break }
                    t.waits = 0
                    t.check(t.lastSync.ok, "same vault can set up the same folder again: " + t.lastSync.message)
                    t.check(!t.backend.syncHasPending(), "re-setup sent everything again")
                    t.notesBefore = t.backend.listItems("note", "", false)
                    t.check(!t.backend.changePassword("not the password", "synced password 3"), "synced: wrong current password refused")
                    t.pwDone = null
                    t.lastSync = null
                    t.check(t.backend.changePassword("new password 2", "synced password 3"), "synced password change starts")
                    t.pwPhase = 1; t.step--; break
                }
                if (t.pwDone === null || t.backend.syncBusy || t.lastSync === null) { if (++t.waits < 80) { t.step--; break } }
                t.waits = 0
                t.check(t.pwDone !== null && t.pwDone.ok, "synced password change finished: " + JSON.stringify(t.pwDone))
                t.check(t.lastSync !== null && t.lastSync.ok && !t.backend.syncHasPending(), "sync goes on after it: " + JSON.stringify(t.lastSync))
                const was = t.pwPhase === 1 ? "new password 2" : "synced password 3", now = t.pwPhase === 1 ? "synced password 3" : "new password 2"
                t.backend.lock()
                t.check(!t.backend.unlock(was), "synced: old password refused")
                t.check(t.backend.unlock(now), "synced: new password unlocks")
                t.check(t.backend.listItems("note", "", false) === t.notesBefore, "synced: notes unchanged")
                if (t.pwPhase === 1) {
                    t.pwPhase = 2
                    t.pwDone = null
                    t.lastSync = null
                    t.check(t.backend.changePassword("synced password 3", "new password 2"), "changed back")
                    t.step--
                }
                break
            }
            case 57: {
                // quick memo window
                const q = t.app.quickMemoWindow
                t.app.quickMemo()
                t.check(q.visible, "quick memo window opens")
                q.text = "Call <Bob> & Ann\nabout the boat"
                const id = q.save()
                const m = JSON.parse(t.backend.loadItem(id || "x"))
                t.check(!!id && !q.visible && q.text === "", "quick memo saved and closed")
                t.check(JSON.stringify(m.preview).indexOf("Call <Bob> & Ann") >= 0, "quick memo text kept as typed: " + JSON.stringify(m.preview))
                const before = JSON.parse(t.backend.listItems("memo", "", false)).length
                t.app.quickMemo()
                q.text = "  "
                q.save()
                t.check(JSON.parse(t.backend.listItems("memo", "", false)).length === before, "an empty quick memo makes nothing")
                // on time, missed, and many missed
                const now = Date.now(), old = now - 3600000
                const r = (id, at) => ({ id: id, title: "T" + id, body: "Due x", at: at })
                let n = t.app.reminderNotices([r("a", now - 1000)], now)
                t.check(n.length === 1 && n[0].body === "Due x" && n[0].key === "a", "on-time reminder shown as usual")
                n = t.app.reminderNotices([r("a", old - 1), r("a", old), r("b", old), r("c", now)], now)
                t.check(n.length === 3 && n[0].body.indexOf("Missed reminder") === 0 && n[2].key === "c", "missed reminders, once per task")
                n = t.app.reminderNotices([1, 2, 3, 4, 5, 6, 7].map(i => r("t" + i, old + i)), now)
                t.check(n.length === 1 && n[0].key === "missed" && n[0].title === "7 missed reminders" && n[0].body.indexOf("and 2 more") > 0,
                        "many missed become one summary: " + JSON.stringify(n))
                // leave four missed reminders behind for the background check
                const d = new Date(now - 86400000)
                const day = d.getFullYear() + "-" + String(d.getMonth() + 1).padStart(2, "0") + "-" + String(d.getDate()).padStart(2, "0")
                for (const name of ["Missed one", "Missed two", "Missed three", "Missed four"]) {
                    const tid = t.backend.quickAddTask(name, "view:inbox")
                    t.check(t.backend.updateTask(tid, JSON.stringify({ due: { date: day, time: "10:00" }, reminders: [0] })), "past reminder set: " + name)
                }
                t.backend.setRemindersSeen(now - 3 * 86400000)
                t.check(t.backend.remindersSeen() === now - 3 * 86400000, "last-shown time stored")
                // start at login: on for one step (never touches a real choice)
                // (in a Flatpak the desktop answers a moment later)
                t.hadAutostart = t.app.desktopControl.autostart
                if (!t.hadAutostart) {
                    t.app.desktopControl.autostart = true
                    if (!t.app.desktopControl.flatpak)
                        t.check(t.app.desktopControl.autostart, "start at login can be turned on")
                }
                t.app.showSection("settings")
                break
            }
            case 58:
                if (!t.hadAutostart) {
                    if (t.app.desktopControl.flatpak)
                        t.check(t.app.desktopControl.autostart, "start at login can be turned on")
                    t.app.desktopControl.autostart = false
                    if (!t.app.desktopControl.flatpak)
                        t.check(!t.app.desktopControl.autostart, "and off again")
                }
                t.shot("58-settings-background")
                t.checkHeader(t.app.sectionPage, "settings")
                t.app.showSection("about")
                t.check(/^\d+\.\d+\.\d+$/.test(t.app.sectionPage.about.version), "About shows the version: " + t.app.sectionPage.about.version)
                t.check(t.app.sectionPage.about.summary.indexOf("important dates") > 0, "About names every section")
                break
            case 59:
                if (!t.hadAutostart && t.app.desktopControl.flatpak)
                    t.check(!t.app.desktopControl.autostart, "and off again")
                t.shot("59-about")
                t.checkHeader(t.app.sectionPage, "about")
                break
            case 60: {
                t.app.showSection("task")
                const tp = t.app.pageStack.get(0)
                for (const n of ["Groceries", "Household", "Computer"]) {
                    t.backend.addTaskList(n)
                    t.backend.setShoppingList(n, true)
                }
                tp.scope = "list:Groceries"
                for (const x of ["Sun dried tomatoes", "Eggs", "Milk", "Bread"]) t.backend.quickAddTask(x, tp.scope)
                t.backend.quickAddTask("Paper towels ~Household", "view:today")
                tp.refresh()
                t.check(tp.shopping && tp.tasks.length === 4 && tp.tasks.every(x => !x.dueText), "shopping list takes items as typed")
                tp.toggleDone(tp.tasks[1])
                t.check(tp.tasks.length === 4 && tp.tasks[3].title === "Eggs" && tp.ticked === 1, "ticked item stays, at the bottom")
                t.check(tp.sidebarLists.filter(l => l.heading).length === 1 && tp.sidebarLists.find(l => l.heading).name === "Computer", "one Shopping heading")
                t.check(!JSON.parse(t.backend.listTasks("view:all", "")).some(x => x.title === "Milk"), "not in All")
                break
            }
            case 61: {
                t.shot("60-shopping")
                t.shotLight("60-shopping-light")
                const tp = t.app.pageStack.get(0)
                tp.toggleDone(tp.tasks[3])
                t.check(tp.ticked === 0 && tp.tasks.length === 4, "tapped again: back on the list")
                tp.toggleDone(tp.tasks[0])
                tp.clearTicked()
                t.check(tp.tasks.length === 3 && tp.ticked === 0, "ticked items cleared")
                tp.setShopping("Groceries", false)
                t.check(!tp.shopping && tp.tasks.length === 3, "an ordinary list again")
                break
            }
            case 62: {
                // a ticked repeat stays in Today, crossed out
                const tp = t.app.pageStack.get(0)
                tp.scope = "view:today"
                const id = t.backend.quickAddTask("Change furnace filter every month", tp.scope)
                tp.refresh()
                tp.toggleDone(tp.tasks.find(x => x.id === id))
                const k = tp.tasks[tp.tasks.length - 1]
                t.check(k.id === id && k.done && k.dueText.indexOf("Next: ") === 0, "ticked repeat stays in Today: " + k.dueText)
                break
            }
            case 63: {
                t.shot("62-ticked-repeat")
                const tp = t.app.pageStack.get(0)
                const k = tp.tasks[tp.tasks.length - 1]
                tp.toggleDone(k)
                const again = tp.tasks.find(x => x.id === k.id)
                t.check(again && !again.done && again.dueToday, "ticked by mistake: the date is back")
                // locks by itself; the last words typed are kept
                t.app.showSection("note")
                t.lockNote = t.backend.createItem("note", "Half typed")
                t.app.showSection("note", t.lockNote)
                const at = new Date(Date.now() + 3 * 86400000)
                t.lockTask = t.backend.quickAddTask("Dentist", "view:inbox")
                t.backend.updateTask(t.lockTask, JSON.stringify({ due: { date: t.isoDay(3), time: "09:00" }, reminders: [0] }))
                break
            }
            case 64: {
                const ed = t.findEditor(t.app.pageStack.currentItem)
                t.check(ed && ed.itemId === t.lockNote, "note open")
                ed.textArea.insert(0, "Last words")
                const d = t.app.desktopControl
                d.autoLockMinutes = 5
                d.pretendIdle(4 * 60000)
                t.waits = 0
                break
            }
            case 65:
                // the check runs every 5 s
                if (t.waits++ < 12) { t.step--; break }
                t.check(t.backend.unlocked, "4 of 5 minutes: still open")
                t.app.desktopControl.pretendIdle(61000)
                // typed just before it locks
                t.findEditor(t.app.pageStack.currentItem).textArea.insert(0, "Very ")
                t.waits = 0
                break
            case 66: {
                if (t.backend.unlocked && t.waits++ < 14) { t.step--; break }
                t.check(!t.backend.unlocked, "5 minutes unused: locked")
                t.check((t.app.lockedPlan || []).some(r => r.id === t.lockTask && r.title === "Dentist"), "its reminders are kept")
                break
            }
            case 67: {
                t.check(t.backend.unlock("new password 2"), "unlock after auto-lock")
                t.check(t.backend.loadItem(t.lockNote).indexOf("Very Last words") >= 0, "last words saved before locking")
                t.app.startReminders()
                t.check(t.app.lockedPlan === null, "kept reminders dropped once unlocked")
                t.app.desktopControl.pretendIdle(0)
                t.check(t.backend.unlocked, "unlocking starts the count again")
                // by hand: no reminders kept
                t.backend.lock()
                t.check(t.app.lockedPlan === null, "locked by hand keeps nothing")
                t.backend.unlock("new password 2")
                t.app.showSection("settings")
                break
            }
            case 68:
                t.shot("66-settings-lock")
                t.app.desktopControl.autoLockMinutes = 0
                break
            case 69: {
                // web clipper: off, turned on, a clip, a wrong code
                const sp = t.app.pageStack.currentItem
                t.check(!sp.clipper.enabled && !sp.clipper.running, "web clipper is off at first")
                t.backend.clipperEnable(true)
                sp.newClipCode()
                t.clipCode = sp.clipCode
                t.check(sp.clipper.running && t.clipCode.length === 39, "web clipper on, with a pairing code " + sp.clipper.error)
                t.sendClip("clip-selftest-0001", "Clipped page", t.clipCode)
                t.sendClip("clip-selftest-0002", "Wrong code", "AAAA-BBBB")
                break
            }
            case 70:
                if (t.clipAnswers.length < 2 && t.waits++ < 20) { t.step--; break }
                t.check(t.clipAnswers.some(a => a === "Clipped page 200") && t.clipAnswers.some(a => a === "Wrong code 401"), "clip saved, wrong code refused: " + t.clipAnswers)
                t.check(JSON.parse(t.backend.listNotes("Web clips", "")).length === 1, "the clip is a note in its folder")
                t.shot("70-settings-clipper")
                t.shotLight("70-settings-clipper-light")
                t.backend.lock()
                t.clipAnswers = []; t.waits = 0
                t.sendClip("clip-selftest-0003", "While locked", t.clipCode)
                t.sendClip("clip-selftest-0003", "While locked", t.clipCode)
                break
            case 71:
                if (t.clipAnswers.length < 2 && t.waits++ < 20) { t.step--; break }
                t.check(t.clipAnswers.every(a => a === "While locked 202"), "locked: the clip waits: " + t.clipAnswers)
                t.backend.unlock("new password 2")
                t.waits = 0
                break
            case 72: {
                const clips = JSON.parse(t.backend.listNotes("Web clips", ""))
                if (clips.length < 2 && t.waits++ < 10) { t.step--; break }
                t.check(clips.length === 2, "saved once after unlocking: " + clips.length)
                const late = clips.find(c => c.title === "While locked")
                t.check(t.backend.loadItem(late.id).includes('<img'), "a clip that waited keeps its picture")
                t.app.showSection("note", late.id)
                t.backend.clipperEnable(false)
                t.check(!JSON.parse(t.backend.clipperInfo()).running, "web clipper off again")
                break
            }
            case 73: {
                t.shot("73-clipped-note")
                const ago = n => { const x = new Date(); x.setDate(x.getDate() - n); return (x.getMonth() + 1) + "/" + x.getDate() + "/" + x.getFullYear() }
                t.app.showSection("date")
                for (const l of ["Mom's birthday 3/14/1958", "Our wedding 6/12/1999", "Vacation in 12 days", "Quit smoking " + ago(400), "Ann's birthday March 3"])
                    t.check(!!t.backend.createDate(l), "date added: " + l)
                t.dateId = t.backend.createDate("Dad passed away " + ago(1000))
                t.app.showSection("date", t.dateId)
                break
            }
            case 74: {
                const lp = t.app.pageStack.get(0), dp = t.app.pageStack.get(1)
                // which one that is depends on the run date
                const until = (m, d) => { const n = new Date(), day = new Date(n.getFullYear(), n.getMonth(), n.getDate()), x = new Date(n.getFullYear(), m, d)
                                          if (x < day) x.setFullYear(x.getFullYear() + 1); return Math.round((x - day) / 86400000) }
                const gone = new Date(); gone.setDate(gone.getDate() - 1000)
                const left = { "Vacation": 12, "Mom's birthday": until(2, 14), "Our wedding": until(5, 12), "Ann's birthday": until(2, 3),
                               "Dad passed away": until(gone.getMonth(), gone.getDate()) }
                const soonest = Math.min(...Object.values(left))
                t.check(lp.dates.length === 6 && left[lp.dates[0].title] === soonest, "what comes next is first: " + lp.dates.map(x => x.title))
                t.check(dp.d.since.daysText === "1,000 days" && dp.d.kind === "death" && !!dp.d.next, "counts since and until: " + dp.d.since.calendar)
                dp.toggleAhead(1)
                t.check(dp.d.reminders.join() === "0,1,7", "a reminder the day before: " + dp.d.reminders)
                t.check(t.backend.updateDate(t.dateId, JSON.stringify({ description: "He loved fishing." })), "description saved")
                dp.setDay("someday")
                t.check(dp.d.since.days === 1000, "an unreadable day changes nothing")
                dp.reload()
                lp.refresh()
                break
            }
            case 75:
                t.check(t.texts(t.app.pageStack.get(1), []).includes("142 weeks, 6 days") && t.texts(t.app.pageStack.get(1), []).includes("1,000 days"), "days and weeks are on the page")
                t.shot("75-dates")
                t.checkHeader(t.app.pageStack.get(1), "date")
                t.checkPanes("dates")
                t.shotLight("75-dates-light")
                t.app.pageStack.get(0).open(t.app.pageStack.get(0).dates.find(x => x.title === "Ann's birthday").id)
                break
            case 76: {
                const dp = t.app.pageStack.get(1)
                t.check(dp.d.noYear && !dp.d.since && dp.d.dateText === "March 3", "a birthday without a year")
                t.shot("76-date-no-year")
                t.app.showSection("note")
                t.backend.addFolder("Diary")
                t.moveIds = ["December 20, 2024", "Rough day 12/21/2024 9:15 PM", "Snowed in"].map(x => {
                    const id = t.backend.createItem("note", x)
                    t.backend.setFolder(id, "Diary")
                    return id
                })
                break
            }
            case 77: {
                const np = t.app.pageStack.get(0)
                np.folder = "Diary"
                np.open(t.moveIds[0])
                np.openMove("Diary")
                break
            }
            case 78: {
                const dl = t.app.pageStack.get(0).moveDialog
                t.check(dl.notes.length === 3 && dl.notes.filter(n => n.from === "title").length === 2, "notes to move, with their days: " + dl.notes.map(n => n.date + " " + n.from))
                dl.pickShown(true)
                t.check(dl.count === 3, "select all")
                dl.toggle(t.moveIds[2])
                t.check(dl.count === 2, "leave one out")
                t.shot("78-move-to-journal")
                t.shotLight("78-move-to-journal-light")
                dl.move()
                break
            }
            case 79: {
                const np = t.app.pageStack.get(0)
                t.check(np.notes.length === 1 && np.currentId === "" && t.backend.sectionOf(t.moveIds[0]) === "journal", "two moved; the open one is closed")
                t.check(np.canUndoMove && np.undoMove() === 2 && np.notes.length === 3, "undo puts them back")
                t.check(np.moveToJournal(t.moveIds.slice(0, 2)) === 2, "moved again")
                t.app.openLink("pim://note/" + t.moveIds[0])
                break
            }
            case 80: {
                t.check(t.app.section === "journal", "an old link to a moved note opens the journal")
                t.shot("80-moved")
                // ── folder colors ──
                const put = (folder, title, text) => {
                    const id = t.backend.createItem("note", title)
                    t.backend.saveItem(id, title, "<p>" + text + "</p>", "")
                    if (folder) t.backend.setFolder(id, folder)
                }
                put("Recipes", "Chili for a crowd", "Brown two pounds of beef, then add beans and tomatoes.")
                put("Computer/NixOS", "Rebuild notes", "Run the rebuild, then check that the old generation still boots.")
                put("House", "Paint colors", "Living room: warm white. Trim: semi-gloss.")
                put("Computer/Network", "Router ports", "Port 1 goes to the switch in the closet.")
                put("Recipes/Desserts", "Apple crisp", "Six apples, oats, butter and brown sugar.")
                put("", "Loose thought", "Something not filed anywhere yet.")
                t.app.showSection("note")
                break
            }
            case 81: {
                const np = t.app.pageStack.get(0)
                const c = np.folderColors
                const names = Object.keys(c)
                t.check(names.indexOf("Computer") >= 0 && names.every(n => n.indexOf("/") < 0) && new Set(names.map(n => c[n])).size === names.length,
                        "every main folder has its own color: " + JSON.stringify(c))
                t.check(np.colorOf("Computer/NixOS") === np.colorOf("Computer") && np.colorOf("Computer") !== np.colorOf("Recipes"), "subfolders share it")
                np.revealFolder("Computer/NixOS")
                np.open(np.notes.find(n => n.title === "Router ports").id)
                break
            }
            case 82: {
                const np = t.app.pageStack.get(0)
                t.shot("82-note-colors")
                t.shotLight("82-note-colors-light")
                np.setColor("Recipes", 9)
                t.check(np.folderColors.Recipes === 9, "a color can be picked")
                np.pickColor("Computer/NixOS")
                break
            }
            case 83: {
                const np = t.app.pageStack.get(0)
                t.check(np.colorDialog.name === "Computer", "the color belongs to the main folder")
                t.shot("83-pick-color")
                np.colorDialog.close()
                // ── to-do lists as folders ──
                t.app.height = 1150
                t.app.showSection("task")
                for (const n of ["Home", "Home/Garden", "Home/Garden/Beds", "Tech/Network", "Work/Invoices"]) t.backend.addTaskList(n)
                t.backend.quickAddTask("Order seeds ~Home/Garden/Beds", "view:today")
                break
            }
            case 84: {
                const tp = t.app.pageStack.get(0)
                const row = l => tp.sidebarLists.find(x => x.path === l && !(x.name && tp.isShopping(x.name)))
                // the page may still be loading the new lists
                if (!row("Home/Garden/Beds") && ++t.waits < 10) { t.step--; break }
                t.waits = 0
                t.check(!!row("Tech") && row("Tech").hasChildren && row("Work").name === "" && row("Work").hasChildren && row("Tech/Computer").label === "Computer" && row("Tech/Computer").depth === 1,
                        "lists shown as folders: " + tp.sidebarLists.map(x => x.depth + x.label).join(", "))
                t.check(row("Home").name === "Home" && row("Home").hasChildren && row("Home/Garden/Beds").depth === 2, "a list can hold lists")
                tp.setFolded("Home", true)
                t.check(!row("Home/Garden") && row("Home").folded && row("Home").count === 1, "folded: hidden and counted")
                tp.refresh()
                t.check(row("Home").folded, "stays folded")
                tp.scope = "list:Home/Garden/Beds"
                t.check(!row("Home").folded && tp.title === "Beds" && tp.parentFolder === "Home › Garden" && tp.tasks.length === 1, "opening a list opens its folders")
                break
            }
            case 85:
                t.shot("85-list-folders")
                t.shotLight("85-list-folders-light")
                t.app.pageStack.get(0).scope = "view:all"
                break
            case 86: {
                t.shot("86-all-tasks")
                const tp = t.app.pageStack.get(0)
                t.check(tp.listsIn("Work", false).join() === "Work/Invoices", "lists in a folder")
                const id = t.backend.quickAddTask("Bill the client ~Work/Invoices", "view:inbox")
                tp.deleteListFolder("Work", false)
                t.check(!tp.sidebarLists.some(l => l.path.startsWith("Work")) && JSON.parse(t.backend.taskDetail(id)).list === "", "folder deleted, its task is in the Inbox")
                break
            }
            // ── right-click → Move to trash, in every section ──
            case 87: {
                const tp = t.app.pageStack.get(0)
                const top = tp.tasks.find(x => (x.subtaskItems || []).length > 0)
                tp.open(top.subtaskItems[0].id)
                t.menuItem = top
                break
            }
            case 88: t.rightClickOn("task"); break
            case 89: t.shot("89-task-menu"); t.trashFromMenu("task"); t.app.showSection("note"); break
            case 90: {
                const np = t.app.pageStack.get(0)
                np.open(np.notes[1].id); np.open(np.notes[0].id, true)
                t.menuItem = np.notes[0]
                break
            }
            case 91: t.rightClickOn("note"); break
            case 92: t.shot("92-note-menu"); t.trashFromMenu("note"); break
            case 93: {
                const np = t.app.pageStack.get(0)
                t.check(np.tabs.length === 1 && t.app.pageStack.depth === 2, "the other tab stays open")
                t.app.showSection("memo")
                break
            }
            case 94: t.menuItem = t.app.pageStack.get(0).memos[0]; t.rightClickOn("memo"); break
            case 95: t.shot("95-memo-menu"); t.trashFromMenu("memo"); t.app.showSection("habit"); break
            case 96: t.app.pageStack.get(0).scope = "all"; break
            case 97: t.menuItem = t.app.pageStack.get(0).habits[0]; t.rightClickOn("habit"); break
            case 98: t.shot("98-habit-menu"); t.trashFromMenu("habit"); t.app.showSection("journal"); break
            case 99: t.menuItem = t.app.pageStack.get(0).entries[0]; t.app.pageStack.get(0).open(t.menuItem.id); break
            case 100: t.rightClickOn("journal"); break
            case 101: t.trashFromMenu("journal"); t.app.showSection("date"); break
            case 102: t.menuItem = t.app.pageStack.get(0).dates[0]; t.app.pageStack.get(0).open(t.menuItem.id); break
            case 103: t.rightClickOn("date"); break
            case 104: t.trashFromMenu("date"); t.app.showSection("task"); t.app.pageStack.get(0).scope = "view:calendar"; break
            case 105: {
                const items = JSON.parse(t.backend.listTasks("view:today", ""))
                t.menuItem = items.find(x => t.findRow(t.app.pageStack.get(0), x.id)) || items[0]
                t.rightClickOn("calendar")
                break
            }
            case 106: {
                t.trashFromMenu("calendar")
                t.app.showSection("note")
                break
            }
            // ── Move to… ──
            case 107: {
                const np = t.app.pageStack.get(0)
                t.menuItem = np.notes.find(n => n.title === "Router ports")
                np.open(t.menuItem.id)
                np.itemMenu.moveDialog.openFor(t.menuItem)
                break
            }
            case 108: {
                const np = t.app.pageStack.get(0), dl = np.itemMenu.moveDialog
                t.shot("108-move-to")
                t.shotLight("108-move-to-light")
                t.check(dl.places[0].section === "note" && dl.places.filter(p => p.depth === 0).length === 6, "folders first, every section offered")
                t.check(dl.places.filter(p => p.depth === 0).map(p => p.section).join() === "note,memo,task,habit,journal,date", "sections in their usual order")
                t.check(dl.places.filter(p => dl.isHere(p)).map(p => p.place).join() === "Computer/Network", "knows where it is")
                dl.choose(dl.places.find(p => p.place === "House"))
                t.check(JSON.parse(t.backend.loadItem(t.menuItem.id)).folder === "House" && np.currentId === t.menuItem.id, "to another folder; it stays open")
                t.app.undoMoveItem(t.menuItem.id)
                t.check(JSON.parse(t.backend.loadItem(t.menuItem.id)).folder === "Computer/Network", "undone")
                dl.openFor(np.notes.find(n => n.id === t.menuItem.id))
                dl.choose(dl.places.find(p => p.section === "memo"))
                t.check(t.backend.sectionOf(t.menuItem.id) === "memo" && np.currentId === "" && !np.notes.some(n => n.id === t.menuItem.id), "a note becomes a memo; its pane closes")
                t.app.showSection("memo")
                break
            }
            case 109: {
                const mp = t.app.pageStack.get(0), dl = mp.itemMenu.moveDialog
                const m = mp.memos.find(x => x.id === t.menuItem.id)
                t.check(!!m && m.title === "Router ports", "and is on the memo board")
                dl.openFor(m)
                dl.choose(dl.places.find(p => p.section === "note" && p.place === "Recipes"))
                t.check(JSON.parse(t.backend.loadItem(m.id)).folder === "Recipes", "a memo becomes a note in a folder")
                t.app.showSection("habit")
                t.app.pageStack.get(0).scope = "all"
                break
            }
            case 110: {
                const hp = t.app.pageStack.get(0), dl = hp.itemMenu.moveDialog
                const h = hp.habits.find(x => t.backend.moveWarning(x.id, "task") !== "")
                t.check(!!h, "a habit with a history asks first")
                t.menuItem = h
                hp.open(h.id)
                dl.openFor(h)
                dl.choose(dl.places.find(p => p.section === "task" && p.place === ""))
                t.check(dl.warning.visible && t.backend.sectionOf(h.id) === "habit", "nothing moved yet")
                break
            }
            case 111: {
                const hp = t.app.pageStack.get(0), dl = hp.itemMenu.moveDialog
                t.shot("111-move-warning")
                dl.warning.close()
                dl.move(dl.warning.target)
                t.check(t.backend.sectionOf(t.menuItem.id) === "task" && t.app.pageStack.depth === 1, "moved after asking")
                t.app.showSection("task")
                break
            }
            case 112: {
                t.check(t.backend.loadItem(t.menuItem.id).toLowerCase().indexOf("done on 2 days") > 0, "closing its pane didn't touch the text: " + JSON.parse(t.backend.loadItem(t.menuItem.id)).preview.join(" / "))
                t.app.undoMoveItem(t.menuItem.id)
                t.check(t.backend.sectionOf(t.menuItem.id) === "habit", "undo works from another section")
                // ── long titles show their beginning ──
                t.openLongTitle()
                break
            }
            case 113: {
                t.checkTitleStart(t.titleSections[0])
                t.shot("113-long-title-" + t.titleSections[0])
                t.titleSections = t.titleSections.slice(1)
                if (t.titleSections.length) { t.openLongTitle(); t.step--; break }
                // and in a pane that's already open, after typing at the end
                t.app.showSection("note")
                const np = t.app.pageStack.get(0)
                np.open(np.notes.find(n => n.title === t.longTitle).id)
                break
            }
            case 114: {
                const f = t.findTitle(t.app.pageStack.get(1))
                f.forceActiveFocus()
                f.cursorPosition = f.length
                t.check(f.positionToRectangle(0).x < 0, "typing at the end of a long title scrolls to it")
                t.app.pageStack.get(0).open(t.backend.createItem("note", "Another " + t.longTitle))
                break
            }
            case 115: {
                t.checkTitleStart("the next note")
                // ── attached files ──
                t.fileNote = t.backend.createItem("note", "Recorder")
                t.app.openLink("pim://note/" + t.fileNote)
                t.app.requestActivate() // or typing goes nowhere
                break
            }
            case 116: {
                const e = t.findEditor(t.app.pageStack.get(1))
                t.devtools.writeText(t.outDir + "/Trip plan (final).pdf", "%PDF-1.4 plan")
                t.check(e.attach(t.outDir + "/Trip plan (final).pdf"), "a file is attached")
                t.check(e.textArea.getText(0, e.textArea.length).indexOf("📎 Trip plan (final).pdf") === 0, "it shows with a paperclip")
                t.check(e.handler.linkText(4) === "📎 Trip plan (final).pdf", "the whole name is the link")
                t.devtools.type(t.app, "Next line")
                // behind the name: typed text is not part of it
                e.textArea.cursorPosition = e.handler.linkText(4).length
                t.devtools.type(t.app, " see p. 4\nand 5")
                e.save()
                const b = JSON.parse(t.backend.loadItem(t.fileNote)).html
                t.check(/">📎 Trip plan \(final\)\.pdf<\/a><\/p>/.test(b), "typing behind a file leaves its name alone: " + b)
                t.check(b.indexOf("see p. 4") > 0 && b.indexOf("and 5") > 0 && b.indexOf("Next line") > 0, "and the typed text is kept")
                e.load()
                t.shot("116-attached-file")
                break
            }
            case 117: {
                const e = t.findEditor(t.app.pageStack.get(1)), r = e.textArea.positionToRectangle(6)
                const p = e.textArea.mapToItem(null, r.x + 2, r.y + r.height / 2)
                const end = e.textArea.positionToRectangle(e.handler.linkText(4).length)
                const beside = e.textArea.mapToItem(null, end.x + 30, end.y + end.height / 2)
                t.devtools.click(t.app, beside.x, beside.y)
                t.check(!e.linkBox.visible, "a click beside a file does nothing")
                t.devtools.click(t.app, p.x, p.y)
                break
            }
            case 118: {
                const e = t.findEditor(t.app.pageStack.get(1))
                t.check(e.linkBox.visible && e.linkBox.isFile && e.linkBox.name === "Trip plan (final).pdf", "a click on the file offers what to do")
                t.check(e.linkBox.info.here && e.linkBox.info.size === 13 && !e.linkBox.info.program, "with its size")
                t.check(e.textArea.selectedText === "" && e.textArea.cursorPosition === e.handler.linkText(4).length, "and selects nothing that typing could replace")
                t.shot("118-file-box")
                e.openClicked()
                t.check(e.opened.endsWith("/Trip plan (final).pdf") && !e.linkBox.opened, "Open makes a readable copy: " + e.opened)
                t.check(e.fileUrl("/a b/c#1%.pdf") === "file:///a%20b/c%231%25.pdf", "odd names make a good address")
                e.saveClicked(t.outDir + "/copy.pdf")
                e.textArea.select(0, e.textArea.length)
                t.check(e.attach(t.outDir + "/copy.pdf"), "the saved copy is a file")
                t.check(e.handler.linkText(e.handler.plainText().indexOf("copy.pdf")) === "📎 copy.pdf", "and can be attached")
                t.devtools.writeText(t.outDir + "/setup.sh", "echo")
                t.check(e.attach(t.outDir + "/setup.sh"), "a script can be attached")
                e.linkClicked(e.handler.linkAt(e.handler.plainText().indexOf("setup.sh")), "📎 setup.sh", 40, 60, true)
                t.check(e.linkBox.visible && e.linkBox.info.program, "but is never opened, not even with Ctrl")
                e.linkBox.close()
                t.check(["Trip plan (final).pdf", "copy.pdf", "setup.sh", "see p. 4", "and 5", "Next line"].every(x => e.handler.plainText().indexOf(x) >= 0),
                        "nothing was replaced, not even selected text: " + JSON.stringify(e.handler.plainText()))
                t.check(!e.attach(t.outDir), "a folder is refused: " + t.backend.lastError)
                e.linkClicked("https://example.com/a", "a page", 40, 60, false)
                t.check(e.linkBox.visible && !e.linkBox.isFile, "a web link shows its address")
                break
            }
            case 119: {
                const e = t.findEditor(t.app.pageStack.get(1))
                t.shot("119-web-box")
                e.linkBox.close()
                e.linkClicked(e.handler.linkAt(e.handler.plainText().indexOf("setup.sh")), "📎 setup.sh", 40, 60, true)
                break
            }
            case 120: {
                const e = t.findEditor(t.app.pageStack.get(1))
                t.shotLight("120-script-box-light")
                e.linkBox.close()
                // enough of everything that each list needs its scroll bar
                for (let i = 1; i <= 30; i++) {
                    t.backend.createJournalEntry(t.isoDay(-20 - i))
                    t.backend.createItem("habit", "Long list habit " + i)
                    t.backend.createDate("Long list day " + i + " " + (1 + i % 12) + "/" + (1 + i % 28) + "/1990")
                    t.backend.quickAddTask("Long list task " + i, "view:today")
                    t.backend.createItem("note", "Long list note " + i)
                }
                t.app.showSection("journal")
                break
            }
            // (each page gets a step to settle: rows still being measured stop a scroll)
            case 122: t.checkScrollBar("122-long-journal"); break
            case 123: t.checkWheel("journal"); t.app.showSection("date"); break
            case 125: t.checkScrollBar("125-long-dates"); break
            case 126: t.checkWheel("dates"); t.app.showSection("habit"); break
            case 128: t.checkScrollBar("128-long-habits"); break
            case 129: t.checkWheel("habits"); t.app.showSection("task"); t.app.pageStack.get(0).scope = "view:today"; break
            case 131: t.checkScrollBar("131-long-tasks"); break
            case 132: t.checkWheel("to-dos"); t.app.showSection("note"); break
            case 134: t.checkScrollBar("134-long-notes"); break
            case 135: {
                t.checkWheel("notes")
                Ink.control.setWidth("list", 0)
                t.app.pageStack.get(0).open(t.fileNote)
                break
            }
            // ── drag the edges between the panes ──
            case 137: {
                const list = t.app.pageStack.get(0), was = list.width, bar = t.app.globalDrawer.width
                t.checkPanes("before dragging")
                t.dragEdge(list.width, 70)
                t.check(Math.abs(list.width - was - 70) < 3 || list.width === list.paneWidth.most, "the list follows the drag: " + was + " → " + list.width)
                t.check(Math.abs(t.app.globalDrawer.width - bar) < 1, "the sidebar stays")
                break
            }
            case 138: {
                t.checkDragged("after widening")
                t.shot("138-list-wider")
                t.dragEdge(t.app.pageStack.get(0).width, -900)
                break
            }
            case 139: {
                const list = t.app.pageStack.get(0)
                t.check(list.width === list.paneWidth.least, "the list has a least width: " + list.width)
                t.checkDragged("narrowest")
                t.shot("139-list-narrowest")
                t.app.showSection("journal", t.journalId)
                break
            }
            case 141: {
                const list = t.app.pageStack.get(0)
                t.check(list.width === list.paneWidth.least, "other sections take the width too, as far as they can: " + list.width)
                t.checkDragged("journal, narrowest")
                t.shot("141-journal-narrowest")
                t.app.showSection("task", t.lockTask)
                break
            }
            case 143:
                t.checkDragged("to-dos, narrowest")
                t.shot("143-tasks-narrowest")
                t.app.showSection("date", t.dateId)
                break
            case 145:
                t.checkDragged("dates, narrowest")
                t.shot("145-dates-narrowest")
                t.dragEdge(t.app.pageStack.get(0).width, 3000)
                break
            case 146: {
                const list = t.app.pageStack.get(0), beside = t.app.pageStack.get(1)
                t.check(list.width === list.paneWidth.most && beside.width >= 399, "the page beside keeps its room: " + beside.width)
                t.checkDragged("widest")
                t.shot("146-list-widest")
                const x = list.width, h = t.app.height / 2, o = t.app.pageStack.mapToItem(null, 0, 0).x
                t.devtools.doubleClick(t.app, o + x, h)
                break
            }
            case 147: {
                const list = t.app.pageStack.get(0)
                t.check(Ink.control.widths.list === 0 && list.width !== list.paneWidth.most, "a double-click brings the normal width back: " + list.width)
                t.checkPanes("normal again")
                // the sidebar, from its own side of the edge and from the page's
                t.dragSidebar(-3, 60)
                t.check(Math.abs(t.app.globalDrawer.width - Ink.px(232) - 60) < 3, "the sidebar follows the drag: " + t.app.globalDrawer.width)
                break
            }
            case 148:
                t.checkPanes("wider sidebar")
                t.shot("148-sidebar-wider")
                t.dragSidebar(2, -900)
                t.check(t.app.globalDrawer.width === t.app.sidebarLeast, "the sidebar has a least width: " + t.app.globalDrawer.width)
                break
            case 149:
                t.checkPanes("narrow sidebar")
                t.shot("149-sidebar-narrowest")
                t.shotBig("149-sidebar-narrowest-big", 1.5)
                t.devtools.doubleClick(t.app, t.app.globalDrawer.width - 3, t.app.height / 2)
                t.check(Ink.control.widths.sidebar === 0 && t.app.globalDrawer.width === Ink.px(232), "and its normal width back")
                t.app.showSection("task")
                t.app.pageStack.get(0).scope = "view:calendar"
                t.app.pageStack.get(0).open(t.lockTask)
                break
            case 151: {
                const list = t.app.pageStack.get(0), was = list.width
                t.dragEdge(list.width, -40)
                t.check(t.app.pageStack.depth === 2 && Ink.control.widths.list === 0 && (Ink.control.widths.calendar > 0 || was === list.paneWidth.least), "the calendar has its own width: " + was + " → " + list.width)
                Ink.control.setWidth("calendar", 0)
                t.app.width = 700
                break
            }
            case 152: {
                t.shot("152-narrow-window")
                t.app.width = 1200
                Ink.control.setWidth("list", 5000)
                break
            }
            case 153: {
                Ink.control.setWidth("list", 0)
                t.log("DONE failures=" + t.failures)
                Qt.exit(t.failures === 0 ? 0 : 1)
            }
            }
        }
    }
    /// Drags the edge at the list's right side, with the real mouse.
    function dragEdge(x, by) {
        const o = app.pageStack.mapToItem(null, 0, 0).x
        check(app.listEdge.visible, "the edge beside the list can be dragged")
        devtools.drag(app, o + x, app.height / 2, o + x + by, app.height / 2 + 5)
    }
    function dragSidebar(at, by) {
        const x = app.globalDrawer.width + at
        devtools.drag(app, x, app.height / 2, x + by, app.height / 2 + 5)
    }
    function checkDragged(what) {
        const list = app.pageStack.get(0), beside = app.pageStack.get(1), e = app.listEdge
        const right = beside.mapToItem(app.pageStack, beside.width, 0).x
        check(Math.abs(right - app.pageStack.width) < 3 && Math.abs(e.x + e.width / 2 - list.width) < 2 && Ink.control.widths.list > 0,
              "panes fill the window, " + what + ": " + list.width + " + " + beside.width + " of " + app.pageStack.width + ", edge at " + (e.x + e.width / 2))
    }
    // the longest list on a page
    function findList(item) {
        let best = item.positionViewAtIndex !== undefined && item.count > 0 ? item : null
        for (const c of item.children || []) {
            const r = findList(c)
            if (r && (!best || r.count > best.count)) best = r
        }
        return best
    }
    // a list with a scroll bar keeps its rows clear of it
    function checkScrollBar(what) {
        shot(what)
        const list = findList(app.pageStack.get(0))
        const bar = list ? list.children.find(c => c.policy !== undefined && c.position !== undefined) : null
        check(!!bar && bar.size < 1, what + ": long enough to scroll" + (list ? " (" + list.count + ")" : ""))
        if (!bar) return
        const right = Math.max(...list.contentItem.children.filter(c => c.visible && c.modelData !== undefined).map(c => c.x + c.width))
        check(right > 0 && right <= bar.x, what + ": the rows end before the scroll bar (" + Math.round(right) + " / " + Math.round(bar.x) + ")")
        const p = list.mapToItem(null, list.width / 2, list.height / 2)
        wheelList = list
        wheelFrom = list.contentY
        devtools.wheelDown(app, p.x, p.y, 3)
    }
    property var wheelList: null
    property real wheelFrom: 0
    // a step later: scrolling is animated
    function checkWheel(what) {
        check(!!wheelList && wheelList.contentY > wheelFrom + 20, what + ": the mouse wheel scrolls it (" + (wheelList ? Math.round(wheelList.contentY - wheelFrom) : "no list") + ")")
        wheelList = null
    }
    // the row or card showing an item: something that is as big as a row and
    // knows the item (as task, memo, habit, entry or modelData)
    function findRow(item, id) {
        for (const c of item.children || []) {
            const it = c.task || c.memo || c.habit || c.entry || c.modelData
            if (it && it.id === id && c.visible && c.background !== undefined || (it && it.id === id && c.color !== undefined && c.visible)) return c
            const r = findRow(c, id)
            if (r) return r
        }
        return null
    }
    property var menuItem: null
    function rightClickOn(what) {
        const page = app.pageStack.get(0), row = findRow(page, menuItem.id)
        check(!!row, what + ": row found")
        if (!row) return
        const p = row.mapToItem(null, Math.min(60, row.width / 2), row.height / 2)
        devtools.rightClick(app, p.x, p.y)
        check(page.itemMenu.visible && page.itemMenu.item.id === menuItem.id, what + ": right-click opens its menu")
    }
    function trashFromMenu(what) {
        const page = app.pageStack.get(0), id = menuItem.id
        const inTrash = () => JSON.parse(backend.trashItems()).some(x => x.id === id)
        const wasOpen = app.pageStack.depth > 1
        const more = page.tabs !== undefined && page.tabs.length > 1
        const last = page.itemMenu.itemAt(page.itemMenu.count - 1)
        check(last.text === "Move to trash", what + ": menu ends with Move to trash")
        check([0, 1, 2].some(i => page.itemMenu.itemAt(i).text === "Move to…"), what + ": menu offers Move to…")
        last.triggered()
        page.itemMenu.close()
        check(inTrash(), what + ": it went to the trash")
        check(more || app.pageStack.depth === 1, what + (wasOpen ? ": the open one closed" : ": nothing left open"))
        app.undoTrash(id)
        check(!inTrash(), what + ": undo brings it back")
    }
    readonly property string longTitle: "The very beginning " + "of a title that is much too long for one line ".repeat(8) + "and its end"
    property var titleSections: ["note", "memo", "task", "habit", "journal", "date"]
    function openLongTitle() {
        const sec = titleSections[0]
        let id
        if (sec === "date") {
            id = backend.createItem("note", longTitle)
            backend.moveItem(id, "date", "")
        } else id = backend.createItem(sec, longTitle)
        app.openLink("pim://" + sec + "/" + id)
    }
    // the one-line field with an item's title
    function findTitle(item) {
        if (!item) return null
        if (item.positionToRectangle !== undefined && item.echoMode !== undefined && String(item.text).endsWith(longTitle)) return item
        for (const c of item.children || []) {
            const r = findTitle(c)
            if (r) return r
        }
        return item.contentItem && item.contentItem !== item ? findTitle(item.contentItem) : null
    }
    function checkTitleStart(what) {
        const memo = app.pageStack.get(0).memoDialog
        const f = memo && memo.visible ? findTitle(memo.contentItem) : findTitle(app.pageStack.get(app.pageStack.depth - 1))
        check(!!f && f.contentWidth > f.width && f.positionToRectangle(0).x >= 0, "a long title shows its beginning: " + what + (f ? " (" + Math.round(f.positionToRectangle(0).x) + ")" : " (not found)"))
    }
    property string clipCode: ""
    property string dateId: ""
    property var moveIds: []
    property var clipAnswers: []
    function sendClip(id, title, code) {
        const x = new XMLHttpRequest()
        x.onreadystatechange = () => { if (x.readyState === XMLHttpRequest.DONE) t.clipAnswers = t.clipAnswers.concat([title + " " + x.status]) }
        x.open("POST", "http://127.0.0.1:" + JSON.parse(backend.clipperInfo()).port + "/v1/clip")
        x.setRequestHeader("Authorization", "Bearer " + code)
        x.send(JSON.stringify({ id: id, title: title, url: "https://example.com/trip", folder: "Web clips", tags: ["web"], comment: "For Saturday",
            html: "<h2>Packing</h2><p>Bring <strong>water</strong> and a <a href=\"https://example.com/map\">map</a>.</p><ul><li>Tent</li><li>Stove</li></ul><img src=\"clip-0\" alt=\"A dot\" width=\"200\">",
            images: [{ src: "clip-0", data: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==" }] }))
    }
    property var lastSync: null
    property int pwPhase: 0
    property var pwDone: null
    property string notesBefore: ""
    property Connections pwWatch: Connections {
        target: t.backend
        function onPasswordFinished(ok, message) { t.pwDone = { ok: ok, message: message } }
    }
    property string lockNote: ""
    property string fileNote: ""
    property string lockTask: ""
    property bool hadAutostart: false
    property int waits: 0
    property Connections syncWatch: Connections {
        target: t.backend
        function onSyncFinished(ok, message, conflicts) { t.lastSync = { ok: ok, message: message, conflicts: conflicts } }
    }
    property var lastKey: ({ ok: null, message: "" })
    property Connections keyWatch: Connections {
        target: t.backend
        function onKeyFinished(ok, message) { t.lastKey = { ok: ok, message: message } }
    }
    property string memoA: ""
    property string habitId: ""
    property string journalId: ""
    function isoDay(offset) {
        const d = new Date(Date.now() + offset * 86400000)
        return d.getFullYear() + "-" + String(d.getMonth() + 1).padStart(2, "0") + "-" + String(d.getDate()).padStart(2, "0")
    }
    function searchJournal(q) {
        const jp = app.pageStack.get(0)
        // the page's search field is reachable through its refresh(): set via the backend directly
        jp.entries = JSON.parse(backend.listJournal(jp.scope, q))
    }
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
