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
         : section === "journal" ? qsTr("Export journal")
         : section === "date" ? qsTr("Export important dates")
         : qsTr("Back up everything")
    padding: Kirigami.Units.largeSpacing
    preferredWidth: Kirigami.Units.gridUnit * 26
    standardButtons: Kirigami.Dialog.Cancel

    customFooterActions: [
        Kirigami.Action {
            text: qsTr("Export…")
            icon.name: "document-export"
            onTriggered: {
                if (encrypt.checked) {
                    if (pw1.text.length < 12) { err.text = qsTr("Use at least 12 characters for the backup password."); return }
                    if (pw1.text !== pw2.text) { err.text = qsTr("The two passwords don't match."); return }
                }
                err.text = ""
                saveDialog.open()
            }
        }
    ]

    onOpened: { format = section === "" ? "backup" : "markdown"; pw1.text = ""; pw2.text = ""; err.text = "" }
    onClosed: { pw1.text = ""; pw2.text = "" }

    ColumnLayout {
        spacing: Kirigami.Units.smallSpacing

        Controls.ButtonGroup { id: group }
        Repeater {
            model: [
                { key: "markdown", label: qsTr("Markdown (TextBundle)"),
                  hint: qsTr("For other apps: Obsidian, Bear, Notesnook, any text editor. Pictures and attachments included. Text colors and fonts are left out.") },
                { key: "html", label: qsTr("Web page (HTML)"),
                  hint: qsTr("One file to read in a browser or print. Pictures are inside the file.") },
                { key: "backup", label: qsTr("Tenebrary backup"),
                  hint: qsTr("Everything, exactly as stored, so Tenebrary can import it again.") }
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
        Controls.CheckBox {
            id: encrypt
            Layout.topMargin: Kirigami.Units.smallSpacing
            text: qsTr("Encrypt with a password")
        }
        ColumnLayout {
            visible: encrypt.checked
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.gridUnit * 1.6
            spacing: Kirigami.Units.smallSpacing
            Kirigami.PasswordField {
                id: pw1
                Layout.fillWidth: true
                placeholderText: qsTr("Backup password (at least 12 characters)")
            }
            Kirigami.PasswordField {
                id: pw2
                Layout.fillWidth: true
                placeholderText: qsTr("Type it again")
            }
            Controls.Label {
                Layout.fillWidth: true
                text: qsTr("Saved as an age file (.age): Tenebrary imports it with this password, and any age tool can open it too (for example “age -d file.zip.age > file.zip”). The password can't be recovered: without it, the backup can't be opened.")
                wrapMode: Text.Wrap
                opacity: 0.7
                font: Kirigami.Theme.smallFont
            }
        }
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            visible: true
            type: encrypt.checked ? Kirigami.MessageType.Positive : Kirigami.MessageType.Warning
            text: encrypt.checked
                ? qsTr("The file will be encrypted. Nothing in it, not even note titles, can be read without the password.")
                : qsTr("Exported files are not encrypted. Keep them somewhere safe and delete them when you no longer need them, or tick “Encrypt with a password”.")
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
        selectedFile: currentFolder + "/" + dlg.backend.exportFileName(dlg.section, dlg.format) + (encrypt.checked ? ".age" : "")
        nameFilters: encrypt.checked ? [qsTr("Encrypted file (*.age)")]
                   : dlg.format === "html" ? [qsTr("Web page (*.html)")] : [qsTr("Zip archive (*.zip)")]
        onAccepted: {
            const path = decodeURIComponent(selectedFile.toString().replace(/^file:\/\//, ""))
            const msg = dlg.backend.exportTo(dlg.section, dlg.format, path, encrypt.checked ? pw1.text : "")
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
