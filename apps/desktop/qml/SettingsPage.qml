// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.ScrollablePage {
    id: page
    required property var backend
    title: qsTr("Settings")

    Kirigami.FormLayout {
        Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: qsTr("Vault") }
        Controls.Label {
            Kirigami.FormData.label: qsTr("Location:")
            text: page.backend.vaultPath
        }
        Controls.Label {
            Kirigami.FormData.label: qsTr("Encryption:")
            text: qsTr("XChaCha20-Poly1305, Argon2id password key, SQLCipher database")
            wrapMode: Text.Wrap
        }

        Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: qsTr("Export and import") }
        Controls.Button {
            Kirigami.FormData.label: qsTr("Whole vault:")
            icon.name: "document-export"
            text: qsTr("Back up everything…")
            onClicked: exportDialog.open()
        }
        Controls.Button {
            Kirigami.FormData.label: qsTr("Other apps:")
            icon.name: "document-import"
            text: qsTr("Import…")
            onClicked: importDialog.open()
        }

        Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: qsTr("Change password") }
        Kirigami.PasswordField { id: cur; Kirigami.FormData.label: qsTr("Current:") }
        Kirigami.PasswordField { id: next; Kirigami.FormData.label: qsTr("New:") }
        Kirigami.PasswordField { id: again; Kirigami.FormData.label: qsTr("Repeat new:") }
        Controls.Button {
            text: qsTr("Change password")
            enabled: cur.text.length > 0 && next.text.length > 0
            onClicked: {
                if (next.text !== again.text) {
                    msg.type = Kirigami.MessageType.Error
                    msg.text = qsTr("The new passwords don't match.")
                } else if (page.backend.changePassword(cur.text, next.text)) {
                    msg.type = Kirigami.MessageType.Positive
                    msg.text = qsTr("Password changed.")
                    cur.text = ""; next.text = ""; again.text = ""
                } else {
                    msg.type = Kirigami.MessageType.Error
                    msg.text = page.backend.lastError
                }
            }
        }
        Kirigami.InlineMessage {
            id: msg
            Layout.fillWidth: true
            visible: text.length > 0
        }
    }

    ImportDialog {
        id: importDialog
        backend: page.backend
        onFinished: message => applicationWindow().showPassiveNotification(message, "long")
    }

    ExportDialog {
        id: exportDialog
        backend: page.backend
        section: ""
        onFinished: message => applicationWindow().showPassiveNotification(message, "long")
    }
}
