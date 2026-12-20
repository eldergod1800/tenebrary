// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.Page {
    id: page
    required property var backend
    title: backend.vaultExists ? qsTr("Unlock") : qsTr("Create your vault")
    globalToolBarStyle: Kirigami.ApplicationHeaderStyle.None

    // Security keys enrolled for this vault: the key is the default way in,
    // the password stays as the fallback (like a LUKS disk with FIDO2).
    property var keySlots: []
    property bool useKey: keySlots.length > 0
    function refreshKeys() {
        keySlots = backend.vaultExists ? JSON.parse(backend.keySlots()) : []
    }
    onVisibleChanged: if (visible) { refreshKeys(); focusField() }
    function focusField() { (useKey ? pin : pw).forceActiveFocus() }
    onUseKeyChanged: { backend.lastError = ""; focusField() }

    function submitKey() {
        if (backend.keyBusy || pin.text.length === 0) return
        backend.lastError = ""
        backend.unlockWithKey(pin.text)
        pin.text = ""
    }

    Connections {
        target: page.backend
        function onKeyFinished(ok, message) {
            if (!ok && page.visible) page.backend.lastError = message
        }
    }

    function submit() {
        if (backend.vaultExists) {
            backend.unlock(pw.text)
        } else if (pw.text !== confirm.text) {
            backend.lastError = qsTr("The passwords don't match.")
            return
        } else {
            backend.createVault(pw.text)
        }
        pw.text = ""
        confirm.text = ""
    }

    ColumnLayout {
        anchors.centerIn: parent
        width: Math.min(parent.width - Kirigami.Units.gridUnit * 2, Kirigami.Units.gridUnit * 22)
        spacing: Kirigami.Units.largeSpacing

        Kirigami.Icon {
            source: "object-locked"
            Layout.alignment: Qt.AlignHCenter
            implicitWidth: Kirigami.Units.iconSizes.enormous
            implicitHeight: implicitWidth
        }
        Kirigami.Heading {
            Layout.alignment: Qt.AlignHCenter
            text: page.title
        }
        Controls.Label {
            Layout.fillWidth: true
            visible: !backend.vaultExists
            wrapMode: Text.Wrap
            horizontalAlignment: Text.AlignHCenter
            text: qsTr("Everything you write is encrypted with this password. There is no way to recover it if you forget it, so store it in your password manager.")
        }
        // --- security key ---
        Controls.Label {
            Layout.fillWidth: true
            visible: page.useKey
            wrapMode: Text.Wrap
            horizontalAlignment: Text.AlignHCenter
            text: page.backend.keyBusy
                  ? qsTr("Touch your security key when it blinks.")
                  : qsTr("Plug in your security key and enter its PIN.")
        }
        Kirigami.PasswordField {
            id: pin
            Layout.fillWidth: true
            visible: page.useKey
            enabled: !page.backend.keyBusy
            placeholderText: qsTr("Security key PIN")
            onAccepted: page.submitKey()
        }
        Controls.BusyIndicator {
            Layout.alignment: Qt.AlignHCenter
            visible: page.useKey && page.backend.keyBusy
            running: visible
        }

        // --- password ---
        Kirigami.PasswordField {
            id: pw
            Layout.fillWidth: true
            visible: !page.useKey
            placeholderText: qsTr("Password")
            focus: true
            onAccepted: backend.vaultExists ? page.submit() : confirm.forceActiveFocus()
        }
        Kirigami.PasswordField {
            id: confirm
            Layout.fillWidth: true
            visible: !backend.vaultExists
            placeholderText: qsTr("Repeat password")
            onAccepted: page.submit()
        }
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            type: Kirigami.MessageType.Error
            text: backend.lastError
            visible: text.length > 0
        }
        Controls.Button {
            Layout.alignment: Qt.AlignHCenter
            visible: page.useKey
            text: qsTr("Unlock with security key")
            icon.name: "auth-sim-symbolic"
            enabled: pin.text.length > 0 && !page.backend.keyBusy
            onClicked: page.submitKey()
        }
        Controls.Button {
            Layout.alignment: Qt.AlignHCenter
            visible: !page.useKey
            text: backend.vaultExists ? qsTr("Unlock") : qsTr("Create vault")
            icon.name: backend.vaultExists ? "unlock" : "document-new"
            enabled: pw.text.length > 0
            onClicked: page.submit()
        }
        Controls.ToolButton {
            Layout.alignment: Qt.AlignHCenter
            visible: page.keySlots.length > 0 && !page.backend.keyBusy
            text: page.useKey ? qsTr("Use password instead") : qsTr("Use security key")
            onClicked: page.useKey = !page.useKey
        }
        Controls.Label {
            Layout.alignment: Qt.AlignHCenter
            text: backend.vaultPath
            font: Kirigami.Theme.smallFont
            opacity: 0.6
        }
    }
    Component.onCompleted: { refreshKeys(); focusField() }
}
