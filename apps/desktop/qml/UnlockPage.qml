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
        Kirigami.PasswordField {
            id: pw
            Layout.fillWidth: true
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
            text: backend.vaultExists ? qsTr("Unlock") : qsTr("Create vault")
            icon.name: backend.vaultExists ? "unlock" : "document-new"
            enabled: pw.text.length > 0
            onClicked: page.submit()
        }
        Controls.Label {
            Layout.alignment: Qt.AlignHCenter
            text: backend.vaultPath
            font: Kirigami.Theme.smallFont
            opacity: 0.6
        }
    }
    Component.onCompleted: pw.forceActiveFocus()
}
