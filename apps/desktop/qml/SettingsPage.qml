// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.ScrollablePage {
    // Ink: own header row and background
    header: InkHeader { page: page }
    background: Rectangle { color: Ink.list }
    id: page
    required property var backend
    title: qsTr("Settings")

    property var keySlots: []
    function refreshKeys() { keySlots = JSON.parse(backend.keySlots()) }
    Component.onCompleted: refreshKeys()
    onVisibleChanged: if (visible) refreshKeys()

    Connections {
        target: page.backend
        function onKeyFinished(ok, message) {
            if (!page.backend.unlocked) return
            keyMsg.type = ok ? Kirigami.MessageType.Positive : Kirigami.MessageType.Error
            keyMsg.text = message
            if (ok) keyLabel.text = ""
            page.refreshKeys()
        }
    }

    Kirigami.PromptDialog {
        id: removeDialog
        property var slot: ({})
        title: qsTr("Remove security key?")
        subtitle: qsTr("“%1” will no longer unlock this vault. Your password and any other keys keep working.").arg(slot.label || "")
        standardButtons: Kirigami.Dialog.Cancel
        customFooterActions: Kirigami.Action {
            text: qsTr("Remove")
            icon.name: "edit-delete-remove"
            onTriggered: {
                if (page.backend.removeKey(removeDialog.slot.id)) {
                    keyMsg.type = Kirigami.MessageType.Information
                    keyMsg.text = qsTr("Removed “%1”.").arg(removeDialog.slot.label)
                } else {
                    keyMsg.type = Kirigami.MessageType.Error
                    keyMsg.text = page.backend.lastError
                }
                removeDialog.close()
                page.refreshKeys()
            }
        }
    }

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

        Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: qsTr("Security keys") }
        Controls.Label {
            Layout.fillWidth: true
            Layout.maximumWidth: Kirigami.Units.gridUnit * 30
            wrapMode: Text.Wrap
            text: qsTr("Unlock with a YubiKey or other FIDO2 key: its PIN and a touch instead of your password. Add your backup key too. Your password always keeps working.")
        }
        ColumnLayout {
            Kirigami.FormData.label: qsTr("Can unlock:")
            spacing: 0
            Repeater {
                model: page.keySlots
                delegate: RowLayout {
                    required property var modelData
                    Kirigami.Icon { source: "auth-sim-symbolic"; implicitWidth: Kirigami.Units.iconSizes.small; implicitHeight: implicitWidth }
                    Controls.Label {
                        text: modelData.label + "  ·  " + qsTr("added %1").arg(new Date(modelData.created).toLocaleDateString(Qt.locale(), Locale.ShortFormat))
                    }
                    Controls.ToolButton {
                        icon.name: "edit-delete-remove"
                        text: qsTr("Remove")
                        display: Controls.AbstractButton.IconOnly
                        Controls.ToolTip.text: qsTr("Remove this key")
                        Controls.ToolTip.visible: hovered
                        onClicked: { removeDialog.slot = modelData; removeDialog.open() }
                    }
                }
            }
            Controls.Label {
                visible: page.keySlots.length === 0
                text: qsTr("Your password only")
                opacity: 0.7
            }
        }
        Controls.TextField {
            id: keyLabel
            Kirigami.FormData.label: qsTr("Name for the key:")
            placeholderText: page.keySlots.length === 0 ? qsTr("e.g. YubiKey on keychain") : qsTr("e.g. Backup YubiKey")
            enabled: !page.backend.keyBusy
        }
        Kirigami.PasswordField {
            id: keyPin
            Kirigami.FormData.label: qsTr("Its PIN:")
            placeholderText: qsTr("Security key PIN")
            enabled: !page.backend.keyBusy
            onAccepted: addKey.clicked()
        }
        RowLayout {
            Controls.Button {
                id: addKey
                icon.name: "list-add"
                text: qsTr("Add security key")
                enabled: keyPin.text.length > 0 && !page.backend.keyBusy
                onClicked: {
                    keyMsg.text = ""
                    page.backend.addKey(keyLabel.text, keyPin.text)
                    keyPin.text = ""
                }
            }
            Controls.BusyIndicator { visible: page.backend.keyBusy; running: visible; implicitHeight: addKey.height }
            Controls.Label {
                visible: page.backend.keyBusy
                text: qsTr("Touch the key when it blinks (twice).")
            }
        }
        Kirigami.InlineMessage {
            id: keyMsg
            Layout.fillWidth: true
            visible: text.length > 0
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
