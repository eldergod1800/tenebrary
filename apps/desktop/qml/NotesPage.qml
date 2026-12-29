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
    // each main folder has a color; its subfolders and notes share it
    property var folderColors: ({})
    function colorOf(path) {
        const c = path && path !== "*" ? folderColors[path.split("/")[0]] : undefined
        return c === undefined ? Ink.textFaint : Ink.folderColors[c % Ink.folderColors.length]
    }
    // "*" = all notes, "" = notes not in a folder, else a folder path
    property string folder: "*"
    property var expanded: ({})
    readonly property bool hasPinned: notes.length > 0 && notes[0].pinned

    title: folder === "*" ? qsTr("All notes") : folder === "" ? qsTr("Not in a folder") : folder.split("/").pop()
    padding: 0
    readonly property PaneWidth paneWidth: PaneWidth {
        of: page
        minimum: 300
        maximum: 440
        preferred: 340
        least: 240
    }

    function refresh() {
        const y = list.contentY
        folders = JSON.parse(backend.noteFolders())
        folderColors = JSON.parse(backend.folderColors(Ink.folderColors.length))
        notesTotal = backend.notesTotal()
        canUndoMove = backend.canUndoMove()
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
        Qt.callLater(() => { if (pageStack.depth > 1) pageStack.get(1).startWriting() })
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
            displayHint: Kirigami.DisplayHint.AlwaysHide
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
        },
        Kirigami.Action {
            icon.name: "view-pim-journal"
            text: qsTr("Move notes to Journal…")
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: page.openMove(page.folder)
        },
        Kirigami.Action {
            id: undoMoveAction
            icon.name: "edit-undo"
            text: qsTr("Undo move to Journal")
            visible: page.canUndoMove
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: page.undoMove()
        }
    ]

    // ── moving notes to the journal ──
    property bool canUndoMove: false
    property alias moveDialog: moveDialog
    function openMove(path) { moveDialog.folder = path; moveDialog.open() }
    function moveToJournal(ids) {
        // save what's being typed in an open one, then close it
        const ed = pageStack.depth > 1 ? pageStack.get(1) : null
        if (ed && ed.editor_save) ed.editor_save()
        const n = backend.moveToJournal(JSON.stringify(ids))
        if (n < 0) { applicationWindow().showPassiveNotification(backend.lastError); return n }
        for (const id of tabs.slice()) if (ids.indexOf(id) >= 0) closeTab(id)
        refresh()
        applicationWindow().showPassiveNotification(n === 1 ? qsTr("Moved 1 note to the journal") : qsTr("Moved %1 notes to the journal").arg(n), "long", qsTr("Undo"), () => root.undo())
        return n
    }
    QtObject { id: root; function undo() { page.undoMove() } }
    function undoMove() {
        const n = backend.undoMoveToJournal()
        applicationWindow().showPassiveNotification(n < 0 ? backend.lastError : n === 1 ? qsTr("1 note is back in Notes") : qsTr("%1 notes are back in Notes").arg(n))
        refresh()
        return n
    }

    MoveToJournalDialog {
        id: moveDialog
        backend: page.backend
        onChosen: ids => page.moveToJournal(ids)
    }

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

    // "Today", "Yesterday", "Dec 18", "Dec 18, 2025"
    function when(ms) {
        const d = new Date(ms), now = new Date()
        const day = x => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime()
        const diff = Math.round((day(now) - day(d)) / 86400000)
        if (diff === 0) return Ink.timeOf(d)
        if (diff === 1) return qsTr("Yesterday")
        return d.toLocaleDateString(Qt.locale(), d.getFullYear() === now.getFullYear() ? "MMM d" : "MMM d, yyyy")
    }

    // shown in the window's sidebar under the sections
    property var folderList: null
    property Component sidebarContent: Component {
        ColumnLayout {
            spacing: 2
            SectionLabel {
                text: qsTr("Folders")
                addLabel: qsTr("New folder")
                onAddClicked: page.newFolder(page.folder === "*" ? "" : page.folder)
            }
            ListView {
                Component.onCompleted: page.folderList = this
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.minimumHeight: Math.min(contentHeight, Ink.px(34) * 5)
                clip: true
                spacing: 2
                interactive: Kirigami.Settings.isMobile || contentHeight > height
                boundsBehavior: Flickable.StopAtBounds
                model: page.visibleFolders()
                header: ColumnLayout {
                    width: ListView.view.width
                    spacing: 2
                    FolderRow { path: "*"; label: qsTr("All notes"); iconName: "view-pim-notes"; n: page.totalCount() }
                    FolderRow { path: ""; label: qsTr("Not in a folder"); iconName: "folder-open-recent"; n: page.unfiledCount() }
                    Item { implicitHeight: 4 }
                }
                delegate: FolderRow {
                    required property var modelData
                    path: modelData.path
                    label: modelData.name
                    depth: modelData.depth
                    n: modelData.count
                    hasChildren: modelData.hasChildren
                }
            }
        }
    }

    RowLayout {
        anchors.fill: parent
        spacing: 0

        // ── notes in the folder ──
        Rectangle {
            Layout.fillWidth: true
            Layout.fillHeight: true
            color: Ink.list
            HeaderBand {}
            ColumnLayout {
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 12
                spacing: 8
                PaneHeader {
                    Layout.leftMargin: 6
                    title: page.title
                    subtitle: page.notes.length === 1 ? qsTr("1 note") : qsTr("%1 notes").arg(page.notes.length)
                    primaryText: qsTr("New")
                    primaryIcon: "list-add"
                    onPrimaryClicked: page.newNote()
                    actions: page.actions.slice(1)
                }
                Kirigami.SearchField {
                    id: search
                    Layout.fillWidth: true
                    placeholderText: page.folder === "*" ? qsTr("Search notes…") : qsTr("Search in %1…").arg(page.title)
                    onTextChanged: page.refresh()
                }
                ListView {
                    id: list
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    // the mouse drags notes into folders instead of moving the list,
                    // which also turns off its own wheel scrolling
                    interactive: Kirigami.Settings.isMobile
                    Kirigami.WheelHandler { target: list }
                    boundsBehavior: Flickable.StopAtBounds
                    model: page.notes
                    reuseItems: true
                    Controls.ScrollBar.vertical: Controls.ScrollBar { id: notesBar }
                    delegate: ColumnLayout {
                      id: rowBox
                      required property var modelData
                      required property int index
                      width: ListView.view.width - (notesBar.size < 1 ? notesBar.width + 4 : 0)
                      spacing: 0
                      // "Pinned" above the first pinned note, "Recent" above the
                      // first unpinned one (only when something is pinned).
                      readonly property string heading: !page.hasPinned ? ""
                          : index === 0 ? qsTr("Pinned")
                          : (!modelData.pinned && page.notes[index - 1].pinned) ? qsTr("Recent") : ""
                      readonly property bool selected: modelData.id === page.currentId
                      SectionLabel {
                        visible: rowBox.heading !== ""
                        text: rowBox.heading
                        Layout.topMargin: index === 0 ? 4 : 12
                      }
                      Controls.ItemDelegate {
                        id: row
                        readonly property var modelData: rowBox.modelData
                        Layout.fillWidth: true
                        highlighted: rowBox.selected
                        hoverEnabled: true
                        // (the desktop style insets backgrounds)
                        leftInset: 0
                        rightInset: 0
                        topInset: 0
                        bottomInset: 0
                        leftPadding: 20
                        rightPadding: 12
                        topPadding: 10
                        bottomPadding: 10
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
                            onTapped: noteMenu.popupFor(row.modelData)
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
                        // a card in its main folder's color, with a bar at the left
                        readonly property color tint: page.colorOf(modelData.folder)
                        readonly property bool filed: !!modelData.folder
                        background: Rectangle {
                            radius: Ink.radius
                            color: Qt.tint(Ink.surface, Qt.alpha(row.tint, (row.filed ? 0.09 : 0) + (rowBox.selected ? 0.13 : row.hovered ? 0.06 : 0)))
                            border.width: rowBox.selected ? 2 : 1
                            border.color: rowBox.selected ? row.tint : row.filed ? Qt.alpha(row.tint, 0.3) : Ink.line
                            Rectangle {
                                x: 6
                                y: 8
                                width: 4
                                height: parent.height - 16
                                radius: 2
                                color: row.tint
                                opacity: row.filed ? 1 : 0.4
                            }
                        }
                        contentItem: ColumnLayout {
                            spacing: 3
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 6
                                Kirigami.Icon {
                                    visible: row.modelData.pinned
                                    source: "pin"
                                    isMask: true
                                    color: Ink.accent
                                    implicitWidth: 14
                                    implicitHeight: 14
                                }
                                Controls.Label {
                                    Layout.fillWidth: true
                                    text: row.modelData.title || row.modelData.preview[0] || qsTr("Untitled")
                                    color: Ink.textStrong
                                    font.weight: Font.DemiBold
                                    elide: Text.ElideRight
                                }
                                Kirigami.Icon {
                                    visible: row.modelData.favorite
                                    source: "starred-symbolic"
                                    isMask: true
                                    color: Ink.warning
                                    implicitWidth: 14
                                    implicitHeight: 14
                                }
                                Controls.Label {
                                    text: page.when(row.modelData.updated)
                                    color: Ink.textFaint
                                    font.pointSize: Ink.sizeSmall
                                }
                            }
                            Controls.Label {
                                Layout.fillWidth: true
                                text: (row.modelData.title ? row.modelData.preview.slice(0, 3) : row.modelData.preview.slice(1, 4)).join(" ")
                                visible: text.length > 0
                                color: Ink.textMuted
                                wrapMode: Text.Wrap
                                maximumLineCount: 2
                                elide: Text.ElideRight
                            }
                            Flow {
                                Layout.fillWidth: true
                                Layout.topMargin: 4
                                spacing: 6
                                visible: (page.folder === "*" && !!row.modelData.folder) || (row.modelData.tags || []).length > 0
                                Chip { visible: page.folder === "*" && !!row.modelData.folder; text: (row.modelData.folder || "").split("/").join(" › "); iconName: "folder"; tint: row.tint }
                                Repeater {
                                    model: row.modelData.tags || []
                                    delegate: Chip { required property string modelData; text: modelData }
                                }
                            }
                        }
                    }
                      Item { implicitHeight: 8 }   // space between cards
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

    component Chip: Rectangle {
        property alias text: chipLabel.text
        property string iconName: ""
        property color tint: "transparent"   // a folder's color
        implicitWidth: Math.min(chipRow.implicitWidth + 14, parent ? parent.width : 1000)
        implicitHeight: chipRow.implicitHeight + 4
        radius: 6
        color: tint.a > 0 ? Qt.alpha(tint, 0.18) : Ink.selectedNav
        RowLayout {
            id: chipRow
            anchors.centerIn: parent
            width: Math.min(implicitWidth, parent.width - 14)
            spacing: 4
            Kirigami.Icon {
                visible: parent.parent.iconName !== ""
                source: parent.parent.iconName
                isMask: true
                color: parent.parent.tint.a > 0 ? parent.parent.tint : Ink.accentSoft
                implicitWidth: 11
                implicitHeight: 11
            }
            Controls.Label { id: chipLabel; Layout.fillWidth: true; elide: Text.ElideMiddle; color: chipRow.parent.tint.a > 0 ? Ink.textSecondary : Ink.accentSoft; font.pointSize: Ink.sizeSmall }
        }
    }

    component FolderRow: NavItem {
        id: frow
        property string path
        property string label
        property int depth: 0
        property int n: 0          // notes in it
        property bool hasChildren: false
        text: label
        width: ListView.view ? ListView.view.width : implicitWidth
        iconName: path === "*" ? "view-pim-notes" : path === "" ? "folder-open-recent" : (page.expanded[path] && hasChildren ? "folder-open" : "folder")
        iconColor: path === "*" || path === "" ? "transparent" : page.colorOf(path)
        // real folders sit one step in, leaving room for the expand arrow
        indent: path === "*" || path === "" ? 0 : 14 + depth * 16
        selected: page.folder === path
        count: frow.n >= 0 ? String(frow.n) : ""
        onClicked: page.folder = path
        onDoubleClicked: if (hasChildren) page.toggle(path)
        // expand / collapse arrow, left of the icon
        Controls.ToolButton {
            visible: frow.hasChildren
            x: frow.leftPadding - 19
            anchors.verticalCenter: parent.verticalCenter
            icon.name: page.expanded[frow.path] ? "arrow-down" : "arrow-right"
            icon.color: Ink.textFaint
            icon.width: 12
            icon.height: 12
            implicitWidth: Ink.px(18)
            implicitHeight: Ink.px(18)
            padding: 0
            flat: true
            display: Controls.AbstractButton.IconOnly
            text: page.expanded[frow.path] ? qsTr("Collapse") : qsTr("Expand")
            onClicked: page.toggle(frow.path)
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
        // drop target highlight
        Rectangle {
            anchors.fill: parent
            radius: Ink.radiusSmall + 1
            visible: ghost.active && ghost.over === frow.path && frow.dropOk
            color: Qt.alpha(Ink.accent, 0.18)
            border.color: Ink.accent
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
        const fl = page.folderList
        fl.forceLayout()
        const rows = [fl.headerItem].concat(Array.from({ length: fl.count }, (_, i) => fl.itemAtIndex(i)))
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
        radius: Ink.radiusSmall
        color: Ink.accent
        opacity: 0.95
        Drag.active: active
        Drag.keys: [kind === "note" ? "pim-note" : "pim-folder"]
        Drag.hotSpot.x: Kirigami.Units.smallSpacing
        Drag.hotSpot.y: height / 2
        RowLayout {
            id: ghostRow
            anchors.centerIn: parent
            Kirigami.Icon { id: ghostIcon; implicitWidth: Kirigami.Units.iconSizes.small; implicitHeight: implicitWidth; isMask: true; color: Ink.accentInk }
            Controls.Label { id: ghostLabel; color: Ink.accentInk; font.weight: Font.DemiBold; elide: Text.ElideRight; Layout.maximumWidth: Kirigami.Units.gridUnit * 14 }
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

    property alias itemMenu: noteMenu
    ItemMenu {
        id: noteMenu
        host: page
        readonly property string noteId: item.id || ""
        // added after the shared ones; it belongs right under Open
        Component.onCompleted: moveItem(4, 1)
        Controls.MenuItem { icon.name: "tab-new"; text: qsTr("Open in new tab"); onTriggered: page.open(noteMenu.noteId, true) }
    }

    Controls.Menu {
        id: folderMenu
        property string path: ""
        function popupFor(p) { path = p; popup() }
        Controls.MenuItem { icon.name: "folder-new"; text: qsTr("New folder inside…"); onTriggered: page.newFolder(folderMenu.path) }
        Controls.MenuItem { icon.name: "edit-rename"; text: qsTr("Rename…"); onTriggered: page.renameFolder(folderMenu.path) }
        Controls.MenuItem { icon.name: "color-picker"; text: qsTr("Color…"); onTriggered: page.pickColor(folderMenu.path) }
        Controls.MenuItem { icon.name: "view-pim-journal"; text: qsTr("Move notes to Journal…"); onTriggered: page.openMove(folderMenu.path) }
        Controls.MenuItem {
            icon.name: "edit-delete"
            text: qsTr("Delete folder…")
            onTriggered: { deleteFolderDialog.path = folderMenu.path; deleteFolderDialog.open() }
        }
    }

    property alias colorDialog: colorDialog
    function pickColor(path) { colorDialog.name = path.split("/")[0]; colorDialog.open() }
    function setColor(name, i) {
        if (!backend.setFolderColor(name, i)) applicationWindow().showPassiveNotification(backend.lastError)
        refresh()
    }
    Kirigami.PromptDialog {
        id: colorDialog
        property string name: ""     // a main folder
        title: qsTr("Color for “%1”").arg(name)
        standardButtons: Kirigami.Dialog.Cancel
        GridLayout {
            columns: 6
            columnSpacing: 10
            rowSpacing: 10
            Repeater {
                model: Ink.folderColors.length
                delegate: Controls.AbstractButton {
                    id: dot
                    required property int index
                    readonly property bool on: page.folderColors[colorDialog.name] === index
                    implicitWidth: Ink.px(38)
                    implicitHeight: Ink.px(38)
                    hoverEnabled: true
                    Accessible.name: qsTr("Color %1").arg(index + 1)
                    background: Rectangle {
                        radius: 19
                        color: "transparent"
                        border.width: dot.on || dot.hovered || dot.visualFocus ? 2 : 0
                        border.color: dot.on ? Ink.textStrong : Ink.textFaint
                        Rectangle { anchors.centerIn: parent; width: 28; height: 28; radius: 14; color: Ink.folderColors[dot.index] }
                    }
                    onClicked: { page.setColor(colorDialog.name, index); colorDialog.close() }
                }
            }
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
