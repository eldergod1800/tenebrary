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
    function totalCount() { return folders.reduce((n, f) => n + f.count, 0) }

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

    function open(id) {
        currentId = id
        while (pageStack.depth > 1)
            pageStack.pop()
        if (id)
            pageStack.push(Qt.resolvedUrl("NoteEditorPage.qml"), { backend: backend, window: window, itemId: id })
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
                    FolderRow { path: ""; label: qsTr("Not in a folder"); iconName: "folder-open-recent"; count: -1 }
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
                        onClicked: page.open(modelData.id)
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
