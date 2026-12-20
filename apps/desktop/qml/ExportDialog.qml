// SPDX-License-Identifier: GPL-3.0-or-later
// Export a section (or everything) to Markdown, HTML or a pim backup.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import QtQuick.Dialogs as Dialogs
import QtCore
import org.kde.kirigami as Kirigami

Kirigami.Dialog {
    id: dlg
    required property var backend
    /// "note", "memo", or "" for the whole vault.
    property string section: ""
    property string format: "markdown"
    /// Set by the caller to report the result (e.g. a passive notification).
    signal finished(string message)

    title: section === "note" ? qsTr("Export notes")
         : section === "memo" ? qsTr("Export memos")
         : qsTr("Back up everything")
    padding: Kirigami.Units.largeSpacing
    preferredWidth: Kirigami.Units.gridUnit * 26
    standardButtons: Kirigami.Dialog.Cancel

    customFooterActions: [
        Kirigami.Action {
            text: qsTr("Export…")
            icon.name: "document-export"
            onTriggered: saveDialog.open()
        }
    ]

    onOpened: format = section === "" ? "backup" : "markdown"

    ColumnLayout {
        spacing: Kirigami.Units.smallSpacing

        Controls.ButtonGroup { id: group }
        Repeater {
            model: [
                { key: "markdown", label: qsTr("Markdown (TextBundle)"),
                  hint: qsTr("For other apps: Obsidian, Bear, Notesnook, any text editor. Pictures and attachments included. Text colors and fonts are left out.") },
                { key: "html", label: qsTr("Web page (HTML)"),
                  hint: qsTr("One file to read in a browser or print. Pictures are inside the file.") },
                { key: "backup", label: qsTr("pim backup"),
                  hint: qsTr("Everything, exactly as stored, so pim can import it again.") }
            ]
            delegate: ColumnLayout {
                required property var modelData
                Layout.fillWidth: true
                spacing: 0
                Controls.RadioButton {
                    text: modelData.label
                    checked: dlg.format === modelData.key
                    Controls.ButtonGroup.group: group
                    onToggled: if (checked) dlg.format = modelData.key
                }
                Controls.Label {
                    Layout.fillWidth: true
                    Layout.leftMargin: Kirigami.Units.gridUnit * 1.6
                    Layout.bottomMargin: Kirigami.Units.smallSpacing
                    text: modelData.hint
                    wrapMode: Text.Wrap
                    opacity: 0.7
                    font: Kirigami.Theme.smallFont
                }
            }
        }
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            visible: true
            type: Kirigami.MessageType.Warning
            text: qsTr("Exported files are not encrypted. Keep them somewhere safe and delete them when you no longer need them.")
        }
        Kirigami.InlineMessage {
            id: err
            Layout.fillWidth: true
            visible: text.length > 0
            type: Kirigami.MessageType.Error
        }
    }

    Dialogs.FileDialog {
        id: saveDialog
        fileMode: Dialogs.FileDialog.SaveFile
        title: dlg.title
        currentFolder: StandardPaths.writableLocation(StandardPaths.DocumentsLocation)
        selectedFile: currentFolder + "/" + dlg.backend.exportFileName(dlg.section, dlg.format)
        nameFilters: dlg.format === "html" ? [qsTr("Web page (*.html)")] : [qsTr("Zip archive (*.zip)")]
        onAccepted: {
            const path = decodeURIComponent(selectedFile.toString().replace(/^file:\/\//, ""))
            const msg = dlg.backend.exportTo(dlg.section, dlg.format, path)
            if (msg.length > 0) {
                err.text = ""
                dlg.close()
                dlg.finished(msg)
            } else {
                err.text = dlg.backend.lastError
            }
        }
    }
}
