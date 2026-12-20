// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

// Three panes: folders | notes in the folder | the open note (the editor is
// the next column in the window's page stack).
Kirigami.Page {
    id: page
    required property var backend
    required property var window
    property string openId: ""
    property string currentId: ""
    property var notes: []
    property var folders: []
    // "*" = all notes, "" = notes not in a folder, else a folder path
    property string folder: "*"
    property var expanded: ({})
    readonly property bool hasPinned: notes.length > 0 && notes[0].pinned

    title: folder === "*" ? qsTr("All notes") : folder === "" ? qsTr("Not in a folder") : folder.split("/").pop()
    padding: 0
    readonly property real folderPaneWidth: Kirigami.Units.gridUnit * 12
    Kirigami.ColumnView.minimumWidth: Kirigami.Units.gridUnit * 26
    Kirigami.ColumnView.maximumWidth: Kirigami.Units.gridUnit * 34
    Kirigami.ColumnView.preferredWidth: Kirigami.Units.gridUnit * 30

    function refresh() {
        const y = list.contentY
        folders = JSON.parse(backend.noteFolders())
        notesTotal = backend.notesTotal()
        if (folder !== "*" && folder !== "" && !folders.some(f => f.path === folder))
            folder = "*"
        notes = JSON.parse(backend.listNotes(folder, search.text))
        list.contentY = y
    }
    onFolderChanged: { revealFolder(folder); refresh() }

    // Rows shown in the folder tree: a folder is visible when all its
    // parents are expanded.
    function visibleFolders() {
        return folders.filter(f => {
            const parts = f.path.split("/")
            for (let i = 1; i < parts.length; i++)
                if (!expanded[parts.slice(0, i).join("/")]) return false
            return true
        })
    }
    function toggle(path) {
        const e = Object.assign({}, expanded)
        e[path] = !e[path]
        expanded = e
    }
    function revealFolder(path) {
        if (!path || path === "*") return
        const parts = path.split("/")
        const e = Object.assign({}, expanded)
        for (let i = 1; i < parts.length; i++) e[parts.slice(0, i).join("/")] = true
        expanded = e
    }
    property int notesTotal: 0
    function totalCount() { return notesTotal }
    function unfiledCount() { return notesTotal - folders.reduce((n, f) => n + f.count, 0) }

    function newFolder(parentPath) {
        folderDialog.mode = "new"
        folderDialog.target = parentPath
        folderDialog.open()
    }
    function renameFolder(path) {
        folderDialog.mode = "rename"
        folderDialog.target = path
        folderDialog.open()
    }

    // Open notes, as tabs in the right pane (like Obsidian). A plain click
    // replaces the current tab; Ctrl+click, middle-click or "Open in new
    // tab" adds one.
    property var tabs: []
    function open(id, newTab) {
        if (!id) { closeAll(); return }
        const t = tabs.slice()
        if (t.indexOf(id) < 0) {
            const cur = t.indexOf(currentId)
            if (newTab || cur < 0) t.splice(cur < 0 ? t.length : cur + 1, 0, id)
            else t[cur] = id
        }
        tabs = t
        showTab(id)
    }
    function showTab(id) {
        currentId = id
        const ed = pageStack.depth > 1 ? pageStack.get(1) : null
        if (ed && ed.switchTo) {
            ed.switchTo(id)
        } else {
            while (pageStack.depth > 1)
                pageStack.pop()
            pageStack.push(Qt.resolvedUrl("NoteEditorPage.qml"), { backend: backend, window: window, itemId: id, notesPage: page })
        }
    }
    function closeTab(id) {
        const i = tabs.indexOf(id)
        if (i < 0) return
        const t = tabs.slice()
        t.splice(i, 1)
        tabs = t
        if (id === currentId) {
            if (t.length) showTab(t[Math.min(i, t.length - 1)])
            else closeAll()
        }
    }
    function closeAll() {
        tabs = []
        currentId = ""
        while (pageStack.depth > 1)
            pageStack.pop()
    }

    function openExport() { exportDialog.open() }
    function openImport(kind) { importDialog.kind = kind; importDialog.open() }
    function closeImport() { importDialog.close() }

    function newNote() {
        const id = backend.createItem("note", "")
        if (folder !== "*" && folder !== "")
            backend.setFolder(id, folder)
        refresh()
        open(id)
    }

    Connections {
        target: page.backend
        function onRevisionChanged() { refreshTimer.restart() }
    }
    Timer { id: refreshTimer; interval: 150; onTriggered: page.refresh() }

    Component.onCompleted: {
        refresh()
        if (openId)
            open(openId)
    }

    actions: [
        Kirigami.Action {
            icon.name: "document-new"
            text: qsTr("New note")
            shortcut: StandardKey.New
            onTriggered: page.newNote()
        },
        Kirigami.Action {
            icon.name: "folder-new"
            text: qsTr("New folder…")
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: page.newFolder(page.folder === "*" ? "" : page.folder)
        },
        Kirigami.Action {
            icon.name: "document-export"
            text: qsTr("Export…")
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: exportDialog.open()
        },
        Kirigami.Action {
            icon.name: "document-import"
            text: qsTr("Import…")
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: { importDialog.kind = "notesnook"; importDialog.open() }
        }
    ]

    ImportDialog {
        id: importDialog
        backend: page.backend
        onFinished: message => applicationWindow().showPassiveNotification(message, "long")
    }

    ExportDialog {
        id: exportDialog
        backend: page.backend
        section: "note"
        onFinished: message => applicationWindow().showPassiveNotification(message, "long")
    }

    RowLayout {
        anchors.fill: parent
        spacing: 0

        // ── folders ──
        Controls.ScrollView {
            Layout.preferredWidth: page.folderPaneWidth
            Layout.fillHeight: true
            ListView {
                id: folderList
                clip: true
                interactive: Kirigami.Settings.isMobile
                model: page.visibleFolders()
                header: ColumnLayout {
                    width: ListView.view.width
                    spacing: 0
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.margins: Kirigami.Units.smallSpacing
                        Kirigami.Heading {
                            Layout.fillWidth: true
                            level: 5
                            text: qsTr("Folders")
                            opacity: 0.7
                        }
                        Controls.ToolButton {
                            icon.name: "folder-new"
                            display: Controls.AbstractButton.IconOnly
                            text: qsTr("New folder")
                            Controls.ToolTip.text: text
                            Controls.ToolTip.visible: hovered
                            onClicked: page.newFolder(page.folder === "*" ? "" : page.folder)
                        }
                    }
                    FolderRow { path: "*"; label: qsTr("All notes"); iconName: "view-pim-notes"; count: page.totalCount() }
                    FolderRow { path: ""; label: qsTr("Not in a folder"); iconName: "folder-open-recent"; count: page.unfiledCount() }
                    Kirigami.Separator { Layout.fillWidth: true }
                }
                delegate: FolderRow {
                    required property var modelData
                    path: modelData.path
                    label: modelData.name
                    depth: modelData.depth
                    count: modelData.count
                    hasChildren: modelData.hasChildren
                }
            }
        }
        Kirigami.Separator { Layout.fillHeight: true }

        // ── notes in the folder ──
        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0
            Kirigami.SearchField {
                id: search
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing
                placeholderText: page.folder === "*" ? qsTr("Search notes…") : qsTr("Search in %1…").arg(page.title)
                onTextChanged: page.refresh()
            }
            Controls.ScrollView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                ListView {
                    id: list
                    clip: true
                    interactive: Kirigami.Settings.isMobile
                    model: page.notes
                    reuseItems: true
                    delegate: ColumnLayout {
                      id: rowBox
                      required property var modelData
                      required property int index
                      width: ListView.view.width
                      spacing: 0
                      // "Pinned" above the first pinned note, "Others" above the
                      // first unpinned one (only when something is pinned).
                      readonly property string heading: !page.hasPinned ? ""
                          : index === 0 ? qsTr("Pinned")
                          : (!modelData.pinned && page.notes[index - 1].pinned) ? qsTr("Others") : ""
                      Controls.Label {
                        visible: rowBox.heading !== ""
                        Layout.fillWidth: true
                        leftPadding: Kirigami.Units.largeSpacing
                        topPadding: Kirigami.Units.smallSpacing
                        bottomPadding: Kirigami.Units.smallSpacing
                        text: rowBox.heading.toUpperCase()
                        font.pointSize: Math.max(7, Kirigami.Theme.defaultFont.pointSize * 0.8)
                        font.bold: true
                        opacity: 0.7
                      }
                      Controls.ItemDelegate {
                        id: row
                        readonly property var modelData: rowBox.modelData
                        Layout.fillWidth: true
                        highlighted: modelData.id === page.currentId
                        opacity: ghost.active && ghost.kind === "note" && ghost.payload === modelData.id ? 0.4 : 1
                        onClicked: page.open(modelData.id)
                        // Ctrl+click / middle-click: open in a new tab
                        TapHandler {
                            acceptedModifiers: Qt.ControlModifier
                            gesturePolicy: TapHandler.ReleaseWithinBounds
                            onTapped: page.open(row.modelData.id, true)
                        }
                        TapHandler {
                            acceptedButtons: Qt.MiddleButton
                            onTapped: page.open(row.modelData.id, true)
                        }
                        TapHandler {
                            acceptedButtons: Qt.RightButton
                            onTapped: { noteMenu.noteId = row.modelData.id; noteMenu.popup() }
                        }
                        DragHandler {
                            id: noteDrag
                            target: null
                            // keep the pointer once dragging (the list and the
                            // row's own click handling must not take it back)
                            grabPermissions: PointerHandler.CanTakeOverFromAnything | PointerHandler.TakeOverForbidden
                            onActiveChanged: active
                                ? ghost.begin("note", row.modelData.id, row.modelData.title || qsTr("Untitled"), "document-edit", noteDrag)
                                : ghost.end()
                            onCentroidChanged: if (active) ghost.follow()
                        }
                        contentItem: ColumnLayout {
                            spacing: 0
                            RowLayout {
                                Layout.fillWidth: true
                                Kirigami.Icon {
                                    visible: row.modelData.pinned
                                    source: "pin"
                                    implicitWidth: Kirigami.Units.iconSizes.small
                                    implicitHeight: implicitWidth
                                }
                                Controls.Label {
                                    Layout.fillWidth: true
                                    text: row.modelData.title || row.modelData.preview[0] || qsTr("Untitled")
                                    font.bold: true
                                    elide: Text.ElideRight
                                }
                                Kirigami.Icon {
                                    visible: row.modelData.favorite
                                    source: "starred-symbolic"
                                    implicitWidth: Kirigami.Units.iconSizes.small
                                    implicitHeight: implicitWidth
                                }
                            }
                            Controls.Label {
                                Layout.fillWidth: true
                                text: (row.modelData.title ? row.modelData.preview.slice(0, 3) : row.modelData.preview.slice(1, 4)).join(" ")
                                visible: text.length > 0
                                wrapMode: Text.Wrap
                                maximumLineCount: 2
                                elide: Text.ElideRight
                                opacity: 0.7
                            }
                            Controls.Label {
                                text: new Date(row.modelData.updated).toLocaleString(Qt.locale(), Locale.ShortFormat)
                                      + (page.folder === "*" && row.modelData.folder ? "  ·  " + row.modelData.folder : "")
                                font: Kirigami.Theme.smallFont
                                elide: Text.ElideRight
                                Layout.fillWidth: true
                                opacity: 0.5
                            }
                        }
                    }
                      // a thin line between notes
                      Kirigami.Separator {
                        Layout.fillWidth: true
                        Layout.leftMargin: Kirigami.Units.largeSpacing
                        Layout.rightMargin: Kirigami.Units.largeSpacing
                        opacity: 0.6
                      }
                    }

                    Kirigami.PlaceholderMessage {
                        anchors.centerIn: parent
                        width: parent.width - Kirigami.Units.gridUnit * 2
                        visible: list.count === 0
                        icon.name: "view-pim-notes"
                        text: search.text ? qsTr("No notes match") : (page.folder === "*" ? qsTr("No notes yet") : qsTr("No notes in this folder"))
                        helpfulAction: search.text ? null : newAction
                    }
                }
            }
        }
    }

    component FolderRow: Controls.ItemDelegate {
        id: frow
        property string path
        property string label
        property string iconName: page.expanded[path] && hasChildren ? "folder-open" : "folder"
        property int depth: 0
        property int count: 0
        property bool hasChildren: false
        Layout.fillWidth: true
        width: ListView.view ? ListView.view.width : implicitWidth
        highlighted: page.folder === path
        leftPadding: Kirigami.Units.smallSpacing + depth * Kirigami.Units.gridUnit
        onClicked: page.folder = path
        onDoubleClicked: if (hasChildren) page.toggle(path)
        contentItem: RowLayout {
            spacing: Kirigami.Units.smallSpacing
            Controls.ToolButton {
                // expand / collapse; keeps the column aligned when there is nothing to expand
                visible: frow.path !== "*" && frow.path !== ""
                opacity: frow.hasChildren ? 1 : 0
                enabled: frow.hasChildren
                icon.name: page.expanded[frow.path] ? "arrow-down" : "arrow-right"
                implicitWidth: Kirigami.Units.iconSizes.small + Kirigami.Units.smallSpacing * 2
                implicitHeight: implicitWidth
                padding: 0
                onClicked: page.toggle(frow.path)
            }
            Kirigami.Icon {
                source: frow.iconName
                implicitWidth: Kirigami.Units.iconSizes.small
                implicitHeight: implicitWidth
            }
            Controls.Label {
                Layout.fillWidth: true
                text: frow.label
                elide: Text.ElideRight
            }
            Controls.Label {
                visible: frow.count >= 0
                text: frow.count
                font: Kirigami.Theme.smallFont
                opacity: 0.6
            }
        }
        TapHandler {
            acceptedButtons: Qt.RightButton
            enabled: frow.path !== "*" && frow.path !== ""
            onTapped: folderMenu.popupFor(frow.path)
        }
        // Folders can be dragged onto other folders.
        DragHandler {
            id: folderDrag
            target: null
            grabPermissions: PointerHandler.CanTakeOverFromAnything | PointerHandler.TakeOverForbidden
            enabled: frow.path !== "*" && frow.path !== ""
            onActiveChanged: active ? ghost.begin("folder", frow.path, frow.label, "folder", folderDrag) : ghost.end()
            onCentroidChanged: if (active) ghost.follow()
        }
        readonly property bool dropOk: frow.path !== "*"
            && ghost.active && page.canDrop(ghost.kind, ghost.payload, frow.path)
        DropArea {
            anchors.fill: parent
            keys: ["pim-note", "pim-folder"]
            onEntered: drag => { if (!frow.dropOk) drag.accepted = false }
            onDropped: drop => page.dropOn(frow.path)
        }
        background: Rectangle {
            color: frow.highlighted ? Kirigami.Theme.highlightColor
                 : (ghost.active && ghost.over === frow.path && frow.dropOk) ? Qt.alpha(Kirigami.Theme.highlightColor, 0.35)
                 : frow.hovered ? Qt.alpha(Kirigami.Theme.highlightColor, 0.15) : "transparent"
            border.color: ghost.active && ghost.over === frow.path && frow.dropOk ? Kirigami.Theme.highlightColor : "transparent"
            radius: Kirigami.Units.cornerRadius
        }
    }

    // Self-test: scene position of a note row / folder row centre.
    function notePoint(id) {
        list.forceLayout()
        for (let i = 0; i < list.count; i++) {
            const it = list.itemAtIndex(i)
            if (it && it.modelData.id === id) {
                const r = it.children[1]   // the ItemDelegate under the optional heading
                return r.mapToItem(null, r.width / 2, r.height / 2)
            }
        }
        return null
    }
    function folderPoint(path) {
        folderList.forceLayout()
        const rows = [folderList.headerItem].concat(Array.from({ length: folderList.count }, (_, i) => folderList.itemAtIndex(i)))
        const stack = rows.slice()
        while (stack.length) {
            const it = stack.pop()
            if (!it) continue
            if (it.path !== undefined && it.label !== undefined && it.path === path)
                return it.mapToItem(null, it.width / 2, it.height / 2)
            for (const c of it.children) stack.push(c)
        }
        return null
    }

    // ── drag and drop ──
    function canDrop(kind, payload, target) {
        if (target === "*") return false
        if (kind === "note") {
            const n = notes.find(x => x.id === payload)
            return !n || n.folder !== target
        }
        // a folder can't go into itself, its own subfolder, or where it already is
        if (target === payload || target.startsWith(payload + "/")) return false
        return payload.split("/").slice(0, -1).join("/") !== target
    }
    function dropOn(target) {
        if (!canDrop(ghost.kind, ghost.payload, target)) return false
        if (ghost.kind === "note")
            return moveNote(ghost.payload, target)
        return moveFolder(ghost.payload, target)
    }
    function moveNote(id, target) {
        if (!backend.setFolder(id, target)) return false
        applicationWindow().showPassiveNotification(
            target ? qsTr("Moved to “%1”").arg(target.split("/").pop()) : qsTr("Moved out of its folder"))
        refresh()
        return true
    }
    function moveFolder(path, target) {
        const name = path.split("/").pop()
        const to = target ? target + "/" + name : name
        const result = backend.renameFolder(path, to)
        if (!result) {
            applicationWindow().showPassiveNotification(backend.lastError)
            return false
        }
        if (folder === path || folder.startsWith(path + "/"))
            folder = result + folder.slice(path.length)
        revealFolder(result)
        refresh()
        return true
    }

    // The thing being dragged: a small label that follows the pointer.
    Rectangle {
        id: ghost
        property bool active: false
        property string kind: ""      // note | folder
        property string payload: ""   // note id | folder path
        property string over: ""      // folder path under the pointer
        property var handler: null
        property alias label: ghostLabel.text
        property alias iconName: ghostIcon.source
        parent: page
        z: 1000
        visible: active
        width: ghostRow.implicitWidth + Kirigami.Units.largeSpacing * 2
        height: ghostRow.implicitHeight + Kirigami.Units.smallSpacing * 2
        radius: Kirigami.Units.cornerRadius
        color: Kirigami.Theme.highlightColor
        opacity: 0.9
        Drag.active: active
        Drag.keys: [kind === "note" ? "pim-note" : "pim-folder"]
        Drag.hotSpot.x: Kirigami.Units.smallSpacing
        Drag.hotSpot.y: height / 2
        RowLayout {
            id: ghostRow
            anchors.centerIn: parent
            Kirigami.Icon { id: ghostIcon; implicitWidth: Kirigami.Units.iconSizes.small; implicitHeight: implicitWidth; color: Kirigami.Theme.highlightedTextColor }
            Controls.Label { id: ghostLabel; color: Kirigami.Theme.highlightedTextColor; elide: Text.ElideRight; Layout.maximumWidth: Kirigami.Units.gridUnit * 14 }
        }
        function begin(k, p, text, icon, h) {
            kind = k; payload = p; label = text; iconName = icon; handler = h; over = ""
            follow()
            active = true
        }
        function follow() {
            if (!handler) return
            const pt = handler.parent.mapToItem(page, handler.centroid.position.x, handler.centroid.position.y)
            x = pt.x - Drag.hotSpot.x
            y = pt.y - Drag.hotSpot.y
        }
        function end() {
            if (!active) return
            Drag.drop()
            active = false
            handler = null
        }
        Drag.onTargetChanged: {
            // which folder row is under the pointer (for the highlight)
            const t = Drag.target
            over = t && t.parent && t.parent.path !== undefined ? t.parent.path : ""
        }
    }

    Controls.Menu {
        id: noteMenu
        property string noteId: ""
        Controls.MenuItem { icon.name: "document-open"; text: qsTr("Open"); onTriggered: page.open(noteMenu.noteId) }
        Controls.MenuItem { icon.name: "tab-new"; text: qsTr("Open in new tab"); onTriggered: page.open(noteMenu.noteId, true) }
    }

    Controls.Menu {
        id: folderMenu
        property string path: ""
        function popupFor(p) { path = p; popup() }
        Controls.MenuItem { icon.name: "folder-new"; text: qsTr("New folder inside…"); onTriggered: page.newFolder(folderMenu.path) }
        Controls.MenuItem { icon.name: "edit-rename"; text: qsTr("Rename…"); onTriggered: page.renameFolder(folderMenu.path) }
        Controls.MenuItem {
            icon.name: "edit-delete"
            text: qsTr("Delete folder…")
            onTriggered: { deleteFolderDialog.path = folderMenu.path; deleteFolderDialog.open() }
        }
    }

    Kirigami.PromptDialog {
        id: folderDialog
        property string mode: "new"      // new | rename
        property string target: ""       // parent (new) or the folder (rename)
        title: mode === "new" ? (target ? qsTr("New folder in “%1”").arg(target.split("/").pop()) : qsTr("New folder")) : qsTr("Rename folder")
        standardButtons: Kirigami.Dialog.Ok | Kirigami.Dialog.Cancel
        onOpened: {
            folderName.text = mode === "rename" ? target.split("/").pop() : ""
            folderName.selectAll()
            folderName.forceActiveFocus()
            folderError.text = ""
        }
        onAccepted: {
            const name = folderName.text.replace(/\//g, "-").trim()
            let result = ""
            if (mode === "new") {
                result = page.backend.addFolder(target ? target + "/" + name : name)
            } else {
                const parent = target.split("/").slice(0, -1).join("/")
                const to = parent ? parent + "/" + name : name
                result = to === target ? target : page.backend.renameFolder(target, to)
            }
            if (result) {
                page.revealFolder(result)
                page.folder = result
                page.refresh()
            } else {
                applicationWindow().showPassiveNotification(page.backend.lastError)
            }
        }
        ColumnLayout {
            Controls.TextField {
                id: folderName
                Layout.fillWidth: true
                Layout.preferredWidth: Kirigami.Units.gridUnit * 16
                placeholderText: qsTr("Folder name")
                onAccepted: folderDialog.accept()
            }
            Controls.Label { id: folderError; visible: text.length > 0 }
        }
    }

    Kirigami.PromptDialog {
        id: deleteFolderDialog
        property string path: ""
        title: qsTr("Delete folder “%1”?").arg(path.split("/").pop())
        subtitle: qsTr("The folder and its subfolders are removed. Their notes are kept and move to “%1”.")
                  .arg(path.indexOf("/") >= 0 ? path.split("/").slice(0, -1).join("/") : qsTr("Not in a folder"))
        standardButtons: Kirigami.Dialog.Cancel
        customFooterActions: Kirigami.Action {
            text: qsTr("Delete folder")
            icon.name: "edit-delete"
            onTriggered: {
                const up = deleteFolderDialog.path.split("/").slice(0, -1).join("/")
                if (page.backend.deleteFolder(deleteFolderDialog.path))
                    page.folder = up || "*"
                deleteFolderDialog.close()
                page.refresh()
            }
        }
    }

    Kirigami.Action {
        id: newAction
        icon.name: "document-new"
        text: qsTr("Write a note")
        onTriggered: page.newNote()
    }
}
