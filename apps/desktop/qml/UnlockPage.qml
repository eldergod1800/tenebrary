// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.Page {
    // Ink: own header row and background
    header: null
    background: Rectangle { color: Ink.app }
    id: page
    required property var backend
    // joining: no vault here yet, fetch it from a sync server instead.
    property bool joining: false
    readonly property alias column: col // for the self-test
    readonly property bool fromStorage: joining && joinWay.currentIndex === 1
    // recovering: the password is forgotten, the recovery key's words open it.
    property bool recovering: false
    property bool hasRecovery: false
    property bool syncRefused: false
    title: recovering ? qsTr("Set a new password") : backend.vaultExists ? qsTr("Unlock") : joining ? qsTr("Sign in to sync") : qsTr("Create your vault")
    globalToolBarStyle: Kirigami.ApplicationHeaderStyle.None

    // Security keys enrolled for this vault: the key is the default way in,
    // the password stays as the fallback (like a LUKS disk with FIDO2).
    property var keySlots: []
    property bool useKey: keySlots.length > 0
    readonly property alias recoveryFields: recoveryForm // for the self-test
    function refreshKeys() {
        keySlots = backend.vaultExists ? JSON.parse(backend.keySlots()) : []
        hasRecovery = backend.vaultExists && JSON.parse(backend.recoveryInfo()).on
    }
    onVisibleChanged: { stopRecovering(); if (visible) { refreshKeys(); focusField() } }
    function stopRecovering() {
        recovering = false
        syncRefused = false
        recWords.text = ""
        recPw.text = ""
        recAgain.text = ""
    }
    function submitRecovery(stopSync) {
        if (backend.syncBusy) return
        if (recPw.text !== recAgain.text) { backend.lastError = qsTr("The passwords don't match."); return }
        backend.lastError = ""
        syncRefused = false
        backend.recover(recWords.text, recPw.text, stopSync)
    }
    function focusField() { (recovering ? recWords : useKey ? pin : pw).forceActiveFocus() }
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
        function onRecoveryFinished(ok, refused, message) {
            if (ok) return
            page.syncRefused = refused
            page.backend.lastError = message
        }
        function onSyncFinished(ok, message, conflicts) {
            if (!page.visible || !page.joining) return
            if (!ok) page.backend.lastError = message
            else { joinPw.text = ""; joinStoragePw.text = "" }
        }
    }

    function submitJoin() {
        if (backend.syncBusy || joinUrl.text.trim().length === 0) return
        backend.lastError = ""
        if (fromStorage) backend.joinFromStorage(joinUrl.text, joinAccount.text, joinStoragePw.text, joinPw.text)
        else backend.joinFromServer(joinUrl.text, joinAccount.text, joinPw.text)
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

    Rectangle {
      anchors.centerIn: parent
      width: Math.min(parent.width - 32, Math.max(Ink.px(336), 300) + 64)
      height: col.implicitHeight + 64
      radius: 16
      color: Ink.surface
      border.width: 1
      border.color: Ink.line
      ColumnLayout {
        id: col
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: 32
        spacing: 12

        Rectangle {
            Layout.alignment: Qt.AlignHCenter
            implicitWidth: Ink.px(48)
            implicitHeight: Ink.px(48)
            radius: 14
            color: Ink.accent
            Kirigami.Icon {
                anchors.centerIn: parent
                source: "object-locked"
                isMask: true
                color: Ink.accentInk
                implicitWidth: Ink.px(24)
                implicitHeight: Ink.px(24)
            }
        }
        Controls.Label {
            Layout.alignment: Qt.AlignHCenter
            Layout.topMargin: 4
            text: page.title
            color: Ink.textStrong
            font.pointSize: Ink.sizeHeading
            font.weight: Font.Bold
        }
        Controls.Label {
            Layout.fillWidth: true
            visible: !backend.vaultExists
            wrapMode: Text.Wrap
            horizontalAlignment: Text.AlignHCenter
            color: Ink.textMuted
            text: page.joining
                  ? qsTr("Already using Tenebrary on another device? Sign in where it syncs to bring the vault here.")
                  : qsTr("Everything you write is encrypted with this password. Nobody can reset it for you, so store it in your password manager. Afterwards you can make a recovery key in Settings, in case you forget it.")
        }
        // --- join from a sync server or storage ---
        Controls.ComboBox {
            id: joinWay
            Layout.fillWidth: true
            visible: page.joining
            enabled: !page.backend.syncBusy
            model: [qsTr("Tenebrary server or folder"), qsTr("WebDAV storage (Nextcloud, NAS…)")]
        }
        Controls.TextField {
            id: joinUrl
            Layout.fillWidth: true
            visible: page.joining
            enabled: !page.backend.syncBusy
            placeholderText: page.fromStorage ? qsTr("Address (https://…)") : qsTr("Server (https://…) or folder")
            onAccepted: joinAccount.visible ? joinAccount.forceActiveFocus() : joinPw.forceActiveFocus()
        }
        Controls.TextField {
            id: joinAccount
            Layout.fillWidth: true
            visible: page.joining && (page.fromStorage || !/^(\/|~\/)/.test(joinUrl.text.trim()))
            enabled: !page.backend.syncBusy
            placeholderText: page.fromStorage ? qsTr("User name") : qsTr("Account")
            onAccepted: (page.fromStorage ? joinStoragePw : joinPw).forceActiveFocus()
        }
        Kirigami.PasswordField {
            id: joinStoragePw
            Layout.fillWidth: true
            visible: page.fromStorage
            enabled: !page.backend.syncBusy
            placeholderText: qsTr("Storage password (or app password)")
            onAccepted: joinPw.forceActiveFocus()
            KeyNavigation.tab: joinPw
        }
        Kirigami.PasswordField {
            id: joinPw
            Layout.fillWidth: true
            visible: page.joining
            enabled: !page.backend.syncBusy
            placeholderText: qsTr("Vault password")
            onAccepted: page.submitJoin()
        }
        Controls.BusyIndicator {
            Layout.alignment: Qt.AlignHCenter
            visible: page.joining && page.backend.syncBusy
            running: visible
        }
        // --- forgotten password ---
        ColumnLayout {
            id: recoveryForm
            readonly property var fields: [recWords, recPw, recAgain]
            Layout.fillWidth: true
            visible: page.recovering
            enabled: !page.backend.syncBusy
            spacing: 12
            Controls.Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                horizontalAlignment: Text.AlignHCenter
                color: Ink.textMuted
                text: qsTr("Enter the 24 words of your recovery key, in order, and choose a new password.")
            }
            Controls.TextArea {
                id: recWords
                Layout.fillWidth: true
                Layout.minimumHeight: Ink.px(84)
                wrapMode: TextEdit.Wrap
                textFormat: TextEdit.PlainText
                inputMethodHints: Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase | Qt.ImhSensitiveData
                placeholderText: qsTr("Recovery key")
                KeyNavigation.priority: KeyNavigation.BeforeItem
                KeyNavigation.tab: recPw
            }
            Kirigami.PasswordField {
                id: recPw
                Layout.fillWidth: true
                placeholderText: qsTr("New password")
                onAccepted: recAgain.forceActiveFocus()
                KeyNavigation.tab: recAgain
            }
            Kirigami.PasswordField {
                id: recAgain
                Layout.fillWidth: true
                placeholderText: qsTr("Repeat new password")
                onAccepted: page.submitRecovery(false)
            }
            Controls.BusyIndicator {
                Layout.alignment: Qt.AlignHCenter
                visible: page.backend.syncBusy
                running: visible
            }
        }
        // --- security key ---
        Controls.Label {
            Layout.fillWidth: true
            visible: page.useKey
            wrapMode: Text.Wrap
            horizontalAlignment: Text.AlignHCenter
            color: Ink.textMuted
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
            visible: !page.useKey && !page.joining && !page.recovering
            placeholderText: qsTr("Password")
            focus: true
            onAccepted: backend.vaultExists ? page.submit() : confirm.forceActiveFocus()
            KeyNavigation.tab: confirm.visible ? confirm : null // not to the eye button
        }
        Kirigami.PasswordField {
            id: confirm
            Layout.fillWidth: true
            visible: !backend.vaultExists && !page.joining
            placeholderText: qsTr("Repeat password")
            onAccepted: page.submit()
        }
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            type: Kirigami.MessageType.Error
            text: backend.lastError
            visible: text.length > 0
        }
        Controls.Label {
            Layout.fillWidth: true
            visible: page.recovering && page.syncRefused
            wrapMode: Text.Wrap
            color: Ink.textMuted
            text: qsTr("Nothing has changed. You can try again later, or set the password on this device only. Then it stops syncing, and you set sync up again with a new account.")
        }
        InkButton {
            Layout.fillWidth: true
            visible: page.recovering && page.syncRefused
            text: qsTr("Stop syncing and set it here")
            enabled: !page.backend.syncBusy
            onClicked: page.submitRecovery(true)
        }
        InkButton {
            Layout.fillWidth: true
            Layout.topMargin: 4
            accent: true
            visible: page.recovering
            text: qsTr("Set password and unlock")
            icon.name: "unlock"
            enabled: !page.backend.syncBusy && recWords.text.trim().length > 0 && recPw.text.length > 0 && recAgain.text.length > 0
            onClicked: page.submitRecovery(false)
        }
        InkButton {
            Layout.fillWidth: true
            Layout.topMargin: 4
            accent: true
            visible: page.useKey
            text: qsTr("Unlock with security key")
            icon.name: "auth-sim-symbolic"
            enabled: pin.text.length > 0 && !page.backend.keyBusy
            onClicked: page.submitKey()
        }
        InkButton {
            Layout.fillWidth: true
            Layout.topMargin: 4
            accent: true
            visible: !page.useKey && !page.joining && !page.recovering
            text: backend.vaultExists ? qsTr("Unlock") : qsTr("Create vault")
            icon.name: backend.vaultExists ? "unlock" : "document-new"
            enabled: pw.text.length > 0
            onClicked: page.submit()
        }
        InkButton {
            Layout.fillWidth: true
            Layout.topMargin: 4
            accent: true
            visible: page.joining
            text: qsTr("Sign in and download")
            icon.name: "folder-sync"
            enabled: !page.backend.syncBusy && joinUrl.text.trim().length > 0 && joinPw.text.length > 0
                     && (!joinAccount.visible || joinAccount.text.trim().length > 0)
            onClicked: page.submitJoin()
        }
        Controls.ToolButton {
            Layout.alignment: Qt.AlignHCenter
            Layout.maximumWidth: col.width
            visible: !backend.vaultExists && !page.backend.syncBusy
            text: page.joining ? qsTr("Create a new vault instead") : qsTr("Use Tenebrary on another device? Sign in to sync")
            onClicked: { page.joining = !page.joining; page.backend.lastError = ""; (page.joining ? joinUrl : pw).forceActiveFocus() }
        }
        Controls.ToolButton {
            Layout.alignment: Qt.AlignHCenter
            Layout.maximumWidth: col.width
            visible: page.hasRecovery && !page.useKey && !page.backend.syncBusy
            text: page.recovering ? qsTr("Use password instead") : qsTr("Forgot your password?")
            onClicked: {
                page.backend.lastError = ""
                if (page.recovering) page.stopRecovering()
                else page.recovering = true
                page.focusField()
            }
        }
        Controls.ToolButton {
            Layout.alignment: Qt.AlignHCenter
            Layout.maximumWidth: col.width
            visible: page.keySlots.length > 0 && !page.backend.keyBusy && !page.recovering
            text: page.useKey ? qsTr("Use password instead") : qsTr("Use security key")
            onClicked: page.useKey = !page.useKey
        }
        Controls.Label {
            Layout.alignment: Qt.AlignHCenter
            Layout.maximumWidth: col.width
            text: backend.vaultPath
            elide: Text.ElideMiddle
            font.pointSize: Ink.sizeSmall
            color: Ink.textFaint
        }
      }
    }
    Component.onCompleted: { refreshKeys(); focusField() }
}
