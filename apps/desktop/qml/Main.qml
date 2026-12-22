// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import org.pim.desktop

Kirigami.ApplicationWindow {
    id: root
    title: "Tenebrary"
    width: 1200
    height: 800
    minimumWidth: Kirigami.Units.gridUnit * 24
    color: Ink.app

    // Ink: no title bar per page (each pane draws its own header), and no
    // lines between the columns.
    pageStack.globalToolBar.style: Kirigami.ApplicationHeaderStyle.None
    pageStack.columnView.separatorVisible: false

    property string section: "note"

    Backend { id: backend }
    // Children that declare their own `backend` property must not write
    // `backend: backend` (that refers to themselves); they use this instead.
    readonly property var appBackend: backend

    // Pages ask the window to open links, so cross-section links work anywhere.
    function openLink(href) {
        const m = /^pim:\/\/(note|memo|task|habit|journal)\/([0-9a-f-]{36})$/.exec(href)
        if (m) {
            showSection(m[1], m[2])
        } else if (/^(https?|mailto):/.test(href)) {
            Qt.openUrlExternally(href)
        }
    }

    function showSection(name, openId) {
        section = name
        sectionPage = null
        pageStack.clear()
        switch (name) {
        case "note":
            sectionPage = pageStack.push(Qt.resolvedUrl("NotesPage.qml"), { backend: backend, window: root, openId: openId || "" })
            break
        case "memo":
            sectionPage = pageStack.push(Qt.resolvedUrl("MemosPage.qml"), { backend: backend, window: root, openId: openId || "" })
            break
        case "task":
            sectionPage = pageStack.push(Qt.resolvedUrl("TasksPage.qml"), { backend: backend, window: root, openId: openId || "" })
            break
        case "habit":
            sectionPage = pageStack.push(Qt.resolvedUrl("HabitsPage.qml"), { backend: backend, window: root, openId: openId || "" })
            break
        case "journal":
            sectionPage = pageStack.push(Qt.resolvedUrl("JournalPage.qml"), { backend: backend, window: root, openId: openId || "" })
            break
        case "trash":
            sectionPage = pageStack.push(Qt.resolvedUrl("TrashPage.qml"), { backend: backend })
            break
        case "settings":
            sectionPage = pageStack.push(Qt.resolvedUrl("SettingsPage.qml"), { backend: backend })
            break
        default:
            sectionPage = pageStack.push(Qt.resolvedUrl("ComingSoonPage.qml"), { sectionName: name })
        }
    }

    Connections {
        target: backend
        function onUnlockedChanged() {
            // Set explicitly: Kirigami assigns drawerOpen itself, which
            // breaks a binding, so the sidebar could stay after a lock.
            root.globalDrawer.drawerOpen = backend.unlocked
            if (backend.unlocked) {
                root.showSection("note")
                Qt.callLater(root.autoSync, true)
            } else {
                root.pageStack.clear()
                root.pageStack.push(unlockPage)
            }
        }
    }

    // Task and habit reminders: checked every 20 s while the vault is unlocked.
    // Reminders that fell due while pim was closed or locked are not
    // replayed (a background service for that comes with packaging).
    Notifier {
        id: notifier
        onActivated: key => {
            root.raise(); root.requestActivate()
            if (key.startsWith("habit:")) root.showSection("habit", key.slice(6))
            else root.showSection("task", key)
        }
    }
    property real remindersSince: 0
    Timer {
        interval: 20000
        repeat: true
        running: backend.unlocked
        triggeredOnStart: true
        onRunningChanged: if (running) root.remindersSince = Date.now() - 60000
        onTriggered: {
            const now = Date.now()
            // the self-test must never pop up notifications on the real desktop
            if (Qt.application.arguments.indexOf("--selftest") < 0)
                for (const r of JSON.parse(backend.dueReminders(root.remindersSince, now)))
                    notifier.notify(r.title, r.body, r.id)
            root.remindersSince = now
        }
    }

    // Background sync: every 20 s send local changes if there are any, and
    // pull at least every 5 minutes. Only conflict copies and new errors are
    // announced; the rest shows in Settings → Sync.
    readonly property bool selfTesting: Qt.application.arguments.indexOf("--selftest") >= 0
    property real lastSyncStart: 0
    property string lastSyncError: ""
    function autoSync(force) {
        if (selfTesting || !backend.unlocked || backend.syncBusy) return
        const info = JSON.parse(backend.syncInfo())
        if (!info.configured || info.needsSignIn) return
        const now = Date.now()
        if (force === true || backend.syncHasPending() || now - lastSyncStart > 300000) {
            lastSyncStart = now
            backend.syncNow()
        }
    }
    Timer {
        interval: 20000
        repeat: true
        running: backend.unlocked && !root.selfTesting
        onTriggered: root.autoSync(false)
    }
    Connections {
        target: backend
        function onSyncFinished(ok, message, conflicts) {
            if (!backend.unlocked || root.section === "settings") return
            if (ok) {
                root.lastSyncError = ""
                if (conflicts > 0)
                    root.showPassiveNotification(qsTr("Sync: %1. Both versions are kept; search for “conflict copy”.").arg(message), "long")
            } else if (message !== root.lastSyncError) {
                root.lastSyncError = message
                root.showPassiveNotification(qsTr("Sync: %1").arg(message), "long")
            }
        }
    }

    Component {
        id: unlockPage
        UnlockPage { backend: root.appBackend }
    }

    // The sidebar, always open next to the pages while unlocked. The
    // current section fills in its middle part (`sidebarContent`).
    property var sectionPage: null
    globalDrawer: Kirigami.OverlayDrawer {
        edge: Qt.LeftEdge
        modal: false
        handleVisible: false
        drawerOpen: backend.unlocked
        interactive: false
        width: 232
        leftPadding: 0
        rightPadding: 0
        topPadding: 0
        bottomPadding: 0
        background: Rectangle { color: Ink.sidebar }
        contentItem: Sidebar {
            extra: root.sectionPage && root.sectionPage.sidebarContent ? root.sectionPage.sidebarContent : null
        }
    }

    // Section shortcuts
    Shortcut { sequence: "Ctrl+1"; enabled: backend.unlocked; onActivated: root.showSection("note") }
    Shortcut { sequence: "Ctrl+2"; enabled: backend.unlocked; onActivated: root.showSection("memo") }
    Shortcut { sequence: "Ctrl+3"; enabled: backend.unlocked; onActivated: root.showSection("task") }
    Shortcut { sequence: "Ctrl+4"; enabled: backend.unlocked; onActivated: root.showSection("habit") }
    Shortcut { sequence: "Ctrl+5"; enabled: backend.unlocked; onActivated: root.showSection("journal") }
    Shortcut { sequence: "Ctrl+L"; enabled: backend.unlocked; onActivated: backend.lock() }

    // `tenebrary --selftest <dir>` (development / CI only)
    Loader {
        active: Qt.application.arguments.indexOf("--selftest") >= 0
        sourceComponent: Component {
            SelfTest {
                app: root
                backend: root.appBackend
                outDir: Qt.application.arguments[Qt.application.arguments.indexOf("--selftest") + 1] || "/tmp"
            }
        }
    }

    pageStack.initialPage: unlockPage
    pageStack.columnView.columnResizeMode: Kirigami.ColumnView.DynamicColumns
}
