// SPDX-License-Identifier: GPL-3.0-or-later
// Import from Anchor, Google Keep, Notesnook, OpenTodo, Markdown/HTML files, or a pim backup.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import QtQuick.Dialogs as Dialogs
import QtCore
import org.kde.kirigami as Kirigami

Kirigami.Dialog {
    id: dlg
    required property var backend
    property string kind: "anchor"
    signal finished(string message)

    title: qsTr("Import")
    padding: Kirigami.Units.largeSpacing
    preferredWidth: Kirigami.Units.gridUnit * 28
    standardButtons: Kirigami.Dialog.Cancel

    readonly property var kinds: [
        { key: "anchor", label: qsTr("Anchor"), folder: false,
          hint: qsTr("In Anchor: Settings → Import and export → Export → “Anchor backup (.zip)”. Notes become memos with their colors, pins, archive, tags and pictures.") },
        { key: "keep", label: qsTr("Google Keep"), folder: true,
          hint: qsTr("At takeout.google.com: “Deselect all”, tick Keep, and choose .zip as the file type. Download it and choose the .zip here. Notes and lists become memos with their colors, pins, archive, labels and pictures. Reminders aren't in Google's export.") },
        { key: "notesnook", label: qsTr("Notesnook"), folder: false,
          hint: qsTr("In Notesnook: Settings → Backup & export → “Export all notes”, format “Markdown + Frontmatter” (or HTML). Choose the .zip. Unlock locked notes first, or they're left out.") },
        { key: "opentodo", label: qsTr("OpenTodo"), folder: false,
          hint: qsTr("In OpenTodo: Settings → Data → Export → “Download export (JSON)”. Projects become lists; tasks keep their subtasks, dates, repeats, priorities, labels, reminders and notes. Habits come across with their check-ins.") },
        { key: "markdown", label: qsTr("Markdown or HTML files"), folder: true,
          hint: qsTr("A .zip or a folder of .md, .html or .txt files (Obsidian, Joplin, Bear TextBundles, Tenebrary's own Markdown export). Folders become tags.") },
        { key: "backup", label: qsTr("Tenebrary backup"), folder: false,
          hint: qsTr("A backup made with “Back up everything…”. Restores everything exactly; items already in this vault are left alone.") }
    ]
    readonly property var current: kinds.find(k => k.key === kind) || kinds[0]

    customFooterActions: [
        Kirigami.Action {
            text: qsTr("Choose folder…")
            icon.name: "folder-open"
            visible: dlg.current.folder
            onTriggered: folderDialog.open()
        },
        Kirigami.Action {
            text: dlg.current.folder ? qsTr("Choose .zip…") : qsTr("Choose file…")
            icon.name: "document-import"
            onTriggered: fileDialog.open()
        }
    ]

    property string lastPath: ""
    property bool needsPassword: false
    onClosed: { importPw.text = ""; needsPassword = false }

    function run(url) {
        start(decodeURIComponent(url.toString().replace(/^file:\/\//, "")), "")
    }
    function start(path, password) {
        lastPath = path
        busy.visible = true
        // Let the busy indicator paint before the (blocking) import runs.
        Qt.callLater(() => {
            const msg = dlg.backend.importFrom(dlg.kind, path, password)
            busy.visible = false
            if (msg.length > 0) {
                err.text = ""
                needsPassword = false
                importPw.text = ""
                dlg.close()
                dlg.finished(msg)
            } else if (dlg.backend.lastError === "needs-password") {
                err.text = ""
                needsPassword = true
                importPw.forceActiveFocus()
            } else {
                err.text = dlg.backend.lastError
            }
        })
    }

    ColumnLayout {
        spacing: Kirigami.Units.smallSpacing
        Controls.ButtonGroup { id: group }
        Repeater {
            model: dlg.kinds
            delegate: ColumnLayout {
                required property var modelData
                Layout.fillWidth: true
                spacing: 0
                Controls.RadioButton {
                    text: modelData.label
                    checked: dlg.kind === modelData.key
                    Controls.ButtonGroup.group: group
                    onToggled: if (checked) dlg.kind = modelData.key
                }
                Controls.Label {
                    Layout.fillWidth: true
                    Layout.leftMargin: Kirigami.Units.gridUnit * 1.6
                    Layout.bottomMargin: Kirigami.Units.smallSpacing
                    text: modelData.hint
                    wrapMode: Text.Wrap
                    opacity: 0.7
                    font.pointSize: Ink.sizeSmall
                }
            }
        }
        Controls.Label {
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            text: qsTr("Importing twice is safe: anything already imported is skipped. Delete an unencrypted export file afterwards.")
            wrapMode: Text.Wrap
            opacity: 0.7
        }
        // an encrypted (.age) export: ask for its password
        ColumnLayout {
            visible: dlg.needsPassword
            Layout.fillWidth: true
            Controls.Label {
                Layout.fillWidth: true
                text: qsTr("This file is encrypted. Enter the password it was exported with.")
                wrapMode: Text.Wrap
            }
            RowLayout {
                Kirigami.PasswordField {
                    id: importPw
                    Layout.fillWidth: true
                    onAccepted: dlg.start(dlg.lastPath, text)
                }
                Controls.Button {
                    text: qsTr("Open")
                    icon.name: "unlock"
                    enabled: importPw.text.length > 0
                    onClicked: dlg.start(dlg.lastPath, importPw.text)
                }
            }
        }
        RowLayout {
            id: busy
            visible: false
            Controls.BusyIndicator { running: busy.visible }
            Controls.Label { text: qsTr("Importing…") }
        }
        Kirigami.InlineMessage {
            id: err
            Layout.fillWidth: true
            visible: text.length > 0
            type: Kirigami.MessageType.Error
        }
    }

    Dialogs.FileDialog {
        id: fileDialog
        title: qsTr("Import from %1").arg(dlg.current.label)
        currentFolder: StandardPaths.writableLocation(StandardPaths.DownloadLocation)
        nameFilters: dlg.kind === "opentodo"
            ? [qsTr("OpenTodo export (*.json *.zip)"), qsTr("All files (*)")]
            : [qsTr("Zip archives (*.zip *.age)"), qsTr("All files (*)")]
        onAccepted: dlg.run(selectedFile)
    }
    Dialogs.FolderDialog {
        id: folderDialog
        title: qsTr("Import a folder of notes")
        currentFolder: StandardPaths.writableLocation(dlg.kind === "keep" ? StandardPaths.DownloadLocation : StandardPaths.DocumentsLocation)
        onAccepted: dlg.run(selectedFolder)
    }
}
