// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.ScrollablePage {
    // Ink: own header row and background
    header: InkHeader { forPage: page }
    background: Rectangle { color: Ink.list }
    id: page
    required property var backend
    required property var desktop
    title: qsTr("Settings")

    property var keySlots: []
    function refreshKeys() { keySlots = JSON.parse(backend.keySlots()) }
    property var recovery: ({ on: false })
    function refreshRecovery() { recovery = JSON.parse(backend.recoveryInfo()) }
    readonly property alias recoveryDialog: recoveryDialog
    function showRecovery() { flickable.contentY = Math.max(0, recoverySection.mapToItem(flickable.contentItem, 0, 0).y - 40) }
    property var sync: ({ configured: false })
    function refreshSync() { sync = JSON.parse(backend.syncInfo()) }
    readonly property bool syncToStorage: syncWay.currentIndex === 1
    readonly property alias otherWaysNote: otherWays
    readonly property bool syncToFolder: !syncToStorage && /^(\/|~\/)/.test(syncUrl.text.trim())
    property var clipper: ({ enabled: false })
    property string clipCode: "" // shown once, right after it's made
    function refreshClipper() { clipper = JSON.parse(backend.clipperInfo()) }
    function newClipCode() { clipCode = backend.clipperNewCode(); refreshClipper() }
    Component.onCompleted: { refreshKeys(); refreshRecovery(); refreshSync(); refreshClipper() }
    onVisibleChanged: if (visible) { refreshKeys(); refreshRecovery(); refreshSync(); refreshClipper() } else clipCode = ""

    function ago(ms) {
        if (!ms) return qsTr("never")
        const s = Math.max(0, Math.round((Date.now() - ms) / 1000))
        if (s < 60) return qsTr("just now")
        if (s < 3600) return Math.round(s / 60) === 1 ? qsTr("1 minute ago") : qsTr("%1 minutes ago").arg(Math.round(s / 60))
        return Ink.dateTime(ms)
    }

    Connections {
        target: page.backend
        function onSyncFinished(ok, message, conflicts) {
            page.refreshSync()
            // Success shows in "Last synced"; only errors get a message box.
            syncMsg.type = Kirigami.MessageType.Error
            syncMsg.text = ok ? "" : message
            if (ok) { syncPw.text = ""; syncInvite.text = ""; reauthPw.text = "" }
        }
        function onRevisionChanged() { page.refreshSync(); page.refreshRecovery() }
        function onSyncBusyChanged() { if (!page.backend.syncBusy) page.refreshSync() }
    }
    property bool hadKeys: false
    property bool hadRecovery: false
    Connections {
        target: page.backend
        function onPasswordFinished(ok, message) {
            msg.type = ok ? Kirigami.MessageType.Positive : Kirigami.MessageType.Error
            msg.text = !ok ? message
                     : page.hadKeys && page.hadRecovery ? qsTr("Password changed. Now add your security key again above, and make a new recovery key: the words you wrote down no longer work.")
                     : page.hadRecovery ? qsTr("Password changed. Now make a new recovery key above: the words you wrote down no longer work.")
                     : page.hadKeys ? qsTr("Password changed. Now add your security key again above.") : qsTr("Password changed.")
            if (ok) { cur.text = ""; next.text = ""; again.text = "" }
            page.refreshKeys()
            page.refreshRecovery()
        }
    }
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
        subtitle: qsTr("“%1” will no longer unlock this vault. Your password and any other keys keep working. If the key was lost or stolen, also change your password, so it can't open a copy of the vault either.").arg(slot.label || "")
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

    Kirigami.PromptDialog {
        id: stopSyncDialog
        title: qsTr("Stop syncing on this device?")
        subtitle: qsTr("Everything stays in this vault, and your other devices keep syncing. Changes made here from now on stay on this device until you set up sync again.")
        standardButtons: Kirigami.Dialog.Cancel
        customFooterActions: Kirigami.Action {
            text: qsTr("Stop syncing")
            icon.name: "process-stop"
            onTriggered: {
                page.backend.syncDisable()
                syncMsg.type = Kirigami.MessageType.Information
                syncMsg.text = qsTr("Sync is off on this device.")
                stopSyncDialog.close()
                page.refreshSync()
            }
        }
    }

    Kirigami.FormLayout {
        Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: qsTr("Appearance") }
        Controls.ComboBox {
            id: themeBox
            Layout.preferredWidth: Ink.px(190)
            Kirigami.FormData.label: qsTr("Theme:")
            readonly property var modes: ["system", "light", "dark"]
            model: [qsTr("Match my desktop"), qsTr("Light"), qsTr("Dark")]
            currentIndex: Math.max(0, modes.indexOf(Ink.control.mode))
            onActivated: index => Ink.control.setMode(modes[index])
        }
        Controls.ComboBox {
            id: textSizeBox
            Layout.preferredWidth: Ink.px(190)
            Kirigami.FormData.label: qsTr("Text size:")
            readonly property var scales: [0.9, 1, 1.15, 1.3, 1.5]
            model: [qsTr("Small"), qsTr("Normal"), qsTr("Large"), qsTr("Larger"), qsTr("Largest")]
            currentIndex: Math.max(0, scales.findIndex(s => Math.abs(s - Ink.scale) < 0.01))
            onActivated: index => Ink.control.setTextScale(scales[index])
        }
        Controls.ComboBox {
            id: clockBox
            Layout.preferredWidth: Ink.px(190)
            Kirigami.FormData.label: qsTr("Times:")
            model: [qsTr("12-hour (5:00 PM)"), qsTr("24-hour (17:00)")]
            currentIndex: Ink.clock24 ? 1 : 0
            onActivated: index => Ink.control.setClock24(index === 1)
        }

        Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: qsTr("Reminders and background") }
        Controls.CheckBox {
            text: qsTr("Start when I log in")
            checked: page.desktop.autostart
            onToggled: {
                page.desktop.autostart = checked
                checked = Qt.binding(() => page.desktop.autostart)
            }
        }
        Controls.CheckBox {
            text: qsTr("Keep running in the system tray when I close the window")
            checked: page.desktop.keepRunning
            onToggled: {
                page.desktop.keepRunning = checked
                checked = Qt.binding(() => page.desktop.keepRunning)
            }
        }
        Controls.Label {
            Layout.fillWidth: true
            Layout.maximumWidth: Kirigami.Units.gridUnit * 30
            wrapMode: Text.Wrap
            color: Ink.textMuted
            visible: !page.desktop.trayShown && page.desktop.active
            text: qsTr("This desktop doesn't show tray icons, so closing the window quits Tenebrary, and reminders stop until you open it again. Minimize it instead, or add tray icons (on GNOME: the AppIndicator extension).")
        }
        Controls.Label {
            Layout.fillWidth: true
            Layout.maximumWidth: Kirigami.Units.gridUnit * 30
            wrapMode: Text.Wrap
            color: Ink.textMuted
            text: qsTr("Reminders come while Tenebrary is running and unlocked. After you log in it tells you it's locked; once you unlock it, it shows any you missed. While it runs in the tray the vault stays unlocked until you lock it, or until it locks itself (see Vault).")
        }

        Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: qsTr("Web clipper") }
        Controls.CheckBox {
            text: qsTr("Let my browser send clips to Tenebrary")
            checked: page.clipper.enabled
            onToggled: {
                page.backend.clipperEnable(checked)
                page.refreshClipper()
                if (page.clipper.enabled && !page.clipper.paired) page.newClipCode()
                if (!page.clipper.enabled) page.clipCode = ""
                checked = Qt.binding(() => page.clipper.enabled)
            }
        }
        RowLayout {
            Kirigami.FormData.label: qsTr("Pairing code:")
            visible: page.clipper.enabled
            Layout.fillWidth: true
            Controls.TextField {
                id: clipCodeField
                visible: page.clipCode !== ""
                Layout.fillWidth: true
                Layout.minimumWidth: Kirigami.Units.gridUnit * 20
                readOnly: true
                font.family: "monospace"
                text: page.clipCode
            }
            Controls.Button {
                visible: page.clipCode !== ""
                text: qsTr("Copy")
                icon.name: "edit-copy"
                onClicked: { clipCodeField.selectAll(); clipCodeField.copy(); clipCodeField.deselect() }
            }
            Controls.Button {
                visible: page.clipCode === ""
                text: qsTr("Make a new code")
                onClicked: page.newClipCode()
            }
        }
        Controls.Label {
            Layout.fillWidth: true
            Layout.maximumWidth: Kirigami.Units.gridUnit * 30
            wrapMode: Text.Wrap
            color: Ink.textMuted
            text: page.clipCode !== ""
                  ? qsTr("Paste this into the options of the Tenebrary Clipper extension now: it's shown only once. Codes made earlier no longer work.")
                  : page.clipper.enabled
                    ? qsTr("The extension can only add clips; it can't read anything here. A new code replaces the old one.")
                    : qsTr("Save web pages as notes with the Tenebrary Clipper extension. Only programs on this computer that have the pairing code can add clips, and none can read your notes this way.")
        }
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.maximumWidth: Kirigami.Units.gridUnit * 30
            type: Kirigami.MessageType.Error
            visible: (page.clipper.error || "") !== ""
            text: page.clipper.error || ""
        }

        Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: qsTr("Vault") }
        Controls.ComboBox {
            Kirigami.FormData.label: qsTr("Lock by itself:")
            readonly property var minutes: [0, 1, 5, 15, 30, 60, 240]
            model: [qsTr("Never"), qsTr("After 1 minute"), qsTr("After 5 minutes"), qsTr("After 15 minutes"), qsTr("After 30 minutes"), qsTr("After 1 hour"), qsTr("After 4 hours")]
            currentIndex: Math.max(0, minutes.indexOf(page.desktop.autoLockMinutes))
            onActivated: index => page.desktop.autoLockMinutes = minutes[index]
        }
        Controls.Label {
            Layout.fillWidth: true
            Layout.maximumWidth: Kirigami.Units.gridUnit * 30
            visible: page.desktop.autoLockMinutes > 0
            wrapMode: Text.Wrap
            color: Ink.textMuted
            text: qsTr("Counted from when you last used Tenebrary. Reminders it already knows about still come while it's locked like this, with their titles; changes from your other devices wait until you unlock. If you lock it yourself, reminders wait too.")
        }
        Controls.Label {
            Kirigami.FormData.label: qsTr("Location:")
            text: page.backend.vaultPath
        }
        Controls.Label {
            Kirigami.FormData.label: qsTr("Encryption:")
            text: qsTr("XChaCha20-Poly1305, Argon2id password key, SQLCipher database")
            wrapMode: Text.Wrap
        }

        Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: qsTr("Sync") }
        Controls.Label {
            Layout.fillWidth: true
            Layout.maximumWidth: Kirigami.Units.gridUnit * 30
            wrapMode: Text.Wrap
            text: page.sync.configured
                  ? qsTr("Everything is encrypted on this device before it leaves; the server only stores ciphertext.")
                  : page.syncToStorage
                  ? qsTr("Keep this vault the same on all your devices through storage you already have, if it offers WebDAV: Nextcloud, ownCloud, a NAS and many online services. Everything is encrypted here first; the storage can't read it. If your storage offers app passwords, make one for Tenebrary.")
                  : qsTr("Keep this vault the same on all your devices through your own sync server, or through a folder (a mounted share or USB drive). Everything is encrypted here first; the server can't read it.")
        }
        // ── not set up ──
        Controls.ComboBox {
            id: syncWay
            visible: !page.sync.configured
            Kirigami.FormData.label: qsTr("Sync through:")
            Layout.minimumWidth: Kirigami.Units.gridUnit * 18
            model: [qsTr("Tenebrary server or folder"), qsTr("WebDAV storage (Nextcloud, NAS…)")]
            enabled: !page.backend.syncBusy
            onActivated: { syncPw.text = ""; syncMsg.text = "" }
        }
        Controls.TextField {
            id: syncUrl
            visible: !page.sync.configured
            Kirigami.FormData.label: page.syncToStorage ? qsTr("Address:") : qsTr("Server or folder:")
            Layout.minimumWidth: Kirigami.Units.gridUnit * 18
            placeholderText: page.syncToStorage ? qsTr("https://cloud.example.com") : qsTr("https://… or /path/to/folder")
            enabled: !page.backend.syncBusy
        }
        Controls.TextField {
            id: syncAccount
            visible: !page.sync.configured && !page.syncToFolder
            Kirigami.FormData.label: page.syncToStorage ? qsTr("User name:") : qsTr("Account:")
            placeholderText: page.syncToStorage ? qsTr("Your user name there") : qsTr("Account name on the server")
            enabled: !page.backend.syncBusy
        }
        Kirigami.PasswordField {
            id: syncPw
            visible: !page.sync.configured && !page.syncToFolder
            Kirigami.FormData.label: page.syncToStorage ? qsTr("Storage password:") : qsTr("Vault password:")
            placeholderText: page.syncToStorage ? qsTr("App password, not your vault password") : qsTr("The password of this vault")
            enabled: !page.backend.syncBusy
        }
        Controls.TextField {
            id: syncInvite
            visible: !page.sync.configured && !page.syncToFolder && !page.syncToStorage
            Kirigami.FormData.label: qsTr("Invite code:")
            placeholderText: qsTr("First device only (from the server admin)")
            enabled: !page.backend.syncBusy
        }
        RowLayout {
            visible: !page.sync.configured
            Controls.Button {
                id: startSync
                icon.name: "folder-sync"
                text: qsTr("Start syncing")
                enabled: !page.backend.syncBusy && syncUrl.text.trim().length > 0
                         && (page.syncToFolder || (syncAccount.text.trim().length > 0 && syncPw.text.length > 0))
                onClicked: {
                    syncMsg.text = ""
                    if (page.syncToStorage) page.backend.syncSetupStorage(syncUrl.text, syncAccount.text, syncPw.text)
                    else page.backend.syncSetup(syncUrl.text, syncAccount.text, syncPw.text, syncInvite.text)
                }
            }
            Controls.BusyIndicator { visible: page.backend.syncBusy && !page.sync.configured; running: visible; implicitHeight: startSync.height }
        }
        // ── set up ──
        Controls.Label {
            visible: !!page.sync.configured
            Kirigami.FormData.label: page.sync.kind === "folder" ? qsTr("Folder:") : page.sync.kind === "webdav" ? qsTr("Storage:") : qsTr("Server:")
            text: page.sync.kind === "folder" ? (page.sync.url || "") : (page.sync.account || "") + "  @  " + (page.sync.url || "")
            elide: Text.ElideMiddle
            Layout.maximumWidth: Kirigami.Units.gridUnit * 26
        }
        Controls.Label {
            visible: !!page.sync.configured
            Kirigami.FormData.label: qsTr("Last synced:")
            text: page.backend.syncBusy ? qsTr("Syncing…")
                  : page.ago(page.sync.lastOk) + (page.sync.lastMessage ? "  ·  " + page.sync.lastMessage : "")
            wrapMode: Text.Wrap
            Layout.maximumWidth: Kirigami.Units.gridUnit * 26
        }
        Controls.Label {
            visible: !!page.sync.configured && page.sync.pending > 0 && !page.backend.syncBusy
            Kirigami.FormData.label: qsTr("Waiting to send:")
            text: page.sync.pending === 1 ? qsTr("1 change") : qsTr("%1 changes").arg(page.sync.pending)
        }
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: !!page.sync.configured && !!page.sync.lastError && !page.backend.syncBusy && syncMsg.text.length === 0
            type: Kirigami.MessageType.Warning
            text: page.sync.lastError || ""
        }
        Kirigami.PasswordField {
            id: reauthPw
            visible: !!page.sync.needsSignIn
            Kirigami.FormData.label: qsTr("Sign in again:")
            placeholderText: page.sync.signInWith === "storage" ? qsTr("Storage password") : qsTr("Vault password")
            onAccepted: if (text.length > 0) page.backend.syncSignIn(text)
        }
        RowLayout {
            visible: !!page.sync.configured
            Controls.Button {
                id: syncNowBtn
                icon.name: "view-refresh"
                text: page.sync.needsSignIn ? qsTr("Sign in") : qsTr("Sync now")
                enabled: !page.backend.syncBusy && (!page.sync.needsSignIn || reauthPw.text.length > 0)
                onClicked: {
                    syncMsg.text = ""
                    if (page.sync.needsSignIn) page.backend.syncSignIn(reauthPw.text)
                    else page.backend.syncNow()
                }
            }
            Controls.Button {
                icon.name: "process-stop"
                text: qsTr("Stop syncing here")
                enabled: !page.backend.syncBusy
                onClicked: stopSyncDialog.open()
            }
            Controls.BusyIndicator { visible: page.backend.syncBusy && !!page.sync.configured; running: visible; implicitHeight: syncNowBtn.height }
        }
        Controls.Label {
            id: otherWays
            Layout.fillWidth: true
            Layout.maximumWidth: Kirigami.Units.gridUnit * 30
            wrapMode: Text.Wrap
            color: Ink.textMuted
            visible: !!page.sync.configured
            text: (page.sync.kind === "folder" ? qsTr("You can also sync through a Tenebrary server or WebDAV storage (Nextcloud, a NAS…).")
                   : page.sync.kind === "webdav" ? qsTr("You can also sync through a Tenebrary server or a folder.")
                   : qsTr("You can also sync through WebDAV storage (Nextcloud, a NAS…) or a folder."))
                  + " " + qsTr("A vault syncs through one place at a time: to change it, stop syncing on each device, then set up the new place on each.")
        }
        Kirigami.InlineMessage {
            id: syncMsg
            Layout.fillWidth: true
            visible: text.length > 0
            showCloseButton: true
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

        Kirigami.Separator { id: recoverySection; Kirigami.FormData.isSection: true; Kirigami.FormData.label: qsTr("Recovery key") }
        Controls.Label {
            Layout.fillWidth: true
            Layout.maximumWidth: Kirigami.Units.gridUnit * 30
            wrapMode: Text.Wrap
            text: qsTr("24 words on paper that open your vault if you forget your password. Without them, a forgotten password means everything is lost. They work on a computer or phone that already has your vault.")
        }
        Controls.Label {
            Kirigami.FormData.label: qsTr("Recovery key:")
            text: page.recovery.on ? qsTr("Made on %1").arg(new Date(page.recovery.created).toLocaleDateString(Qt.locale(), Locale.LongFormat)) : qsTr("None")
        }
        RowLayout {
            Controls.Button {
                icon.name: "password-generate"
                text: page.recovery.on ? qsTr("Make a new one…") : qsTr("Make a recovery key…")
                onClicked: { recoveryMsg.text = ""; recoveryDialog.replacing = page.recovery.on; recoveryDialog.open() }
            }
            Controls.Button {
                visible: page.recovery.on
                icon.name: "edit-delete-remove"
                text: qsTr("Remove…")
                onClicked: removeRecoveryDialog.open()
            }
        }
        Kirigami.InlineMessage {
            id: recoveryMsg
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
        Controls.Label {
            Layout.fillWidth: true
            Layout.maximumWidth: Kirigami.Units.gridUnit * 28
            wrapMode: Text.WordWrap
            text: page.sync.configured
                ? qsTr("Also changes the key your data is encrypted with, so an old password or a removed security key opens nothing new. Your other devices ask for the new password, and security keys and the recovery key have to be set up again.")
                : qsTr("Also changes the key your data is encrypted with, so an old password or a removed security key opens nothing new. Security keys and the recovery key have to be set up again.")
        }
        Kirigami.PasswordField { id: cur; Kirigami.FormData.label: qsTr("Current:") }
        Kirigami.PasswordField { id: next; Kirigami.FormData.label: qsTr("New:") }
        Kirigami.PasswordField { id: again; Kirigami.FormData.label: qsTr("Repeat new:") }
        Controls.Button {
            text: qsTr("Change password")
            enabled: cur.text.length > 0 && next.text.length > 0 && !page.backend.syncBusy
            onClicked: {
                if (next.text !== again.text) {
                    msg.type = Kirigami.MessageType.Error
                    msg.text = qsTr("The new passwords don't match.")
                    return
                }
                page.hadKeys = page.keySlots.length > 0
                page.hadRecovery = page.recovery.on
                msg.text = ""
                if (!page.backend.changePassword(cur.text, next.text)) {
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

    RecoveryDialog {
        id: recoveryDialog
        backend: page.backend
        onMade: {
            page.refreshRecovery()
            recoveryMsg.type = Kirigami.MessageType.Positive
            recoveryMsg.text = qsTr("Your recovery key works now. Keep the paper somewhere safe.")
        }
    }

    Kirigami.PromptDialog {
        id: removeRecoveryDialog
        title: qsTr("Remove the recovery key?")
        subtitle: qsTr("The words you wrote down will no longer open this vault. If someone else may have them, also change your password, so they can't open a copy of the vault either.")
        standardButtons: Kirigami.Dialog.Cancel
        customFooterActions: Kirigami.Action {
            text: qsTr("Remove")
            icon.name: "edit-delete-remove"
            onTriggered: {
                const ok = page.backend.removeRecoveryKey()
                recoveryMsg.type = ok ? Kirigami.MessageType.Information : Kirigami.MessageType.Error
                recoveryMsg.text = ok ? qsTr("Recovery key removed.") : page.backend.lastError
                removeRecoveryDialog.close()
                page.refreshRecovery()
            }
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
