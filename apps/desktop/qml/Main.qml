// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import org.pim.desktop

Kirigami.ApplicationWindow {
    id: root
    title: "pim"
    width: 1200
    height: 800
    minimumWidth: Kirigami.Units.gridUnit * 24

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
        pageStack.clear()
        switch (name) {
        case "note":
            pageStack.push(Qt.resolvedUrl("NotesPage.qml"), { backend: backend, window: root, openId: openId || "" })
            break
        case "memo":
            pageStack.push(Qt.resolvedUrl("MemosPage.qml"), { backend: backend, window: root, openId: openId || "" })
            break
        case "task":
            pageStack.push(Qt.resolvedUrl("TasksPage.qml"), { backend: backend, window: root, openId: openId || "" })
            break
        case "trash":
            pageStack.push(Qt.resolvedUrl("TrashPage.qml"), { backend: backend })
            break
        case "settings":
            pageStack.push(Qt.resolvedUrl("SettingsPage.qml"), { backend: backend })
            break
        default:
            pageStack.push(Qt.resolvedUrl("ComingSoonPage.qml"), { sectionName: name })
        }
    }

    Connections {
        target: backend
        function onUnlockedChanged() {
            // Set explicitly: Kirigami assigns drawerOpen itself, which
            // breaks a binding, so the sidebar wouldn't return after a lock.
            root.globalDrawer.drawerOpen = backend.unlocked && root.wideScreen
            if (backend.unlocked) {
                root.showSection("note")
            } else {
                root.pageStack.clear()
                root.pageStack.push(unlockPage)
            }
        }
    }

    // Task reminders: checked every 20 s while the vault is unlocked.
    // Reminders that fell due while pim was closed or locked are not
    // replayed (a background service for that comes with packaging).
    Notifier {
        id: notifier
        onActivated: key => { root.raise(); root.requestActivate(); root.showSection("task", key) }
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

    Component {
        id: unlockPage
        UnlockPage { backend: root.appBackend }
    }

    globalDrawer: Kirigami.GlobalDrawer {
        enabled: backend.unlocked
        drawerOpen: false
        modal: !root.wideScreen || !backend.unlocked
        collapsible: true
        showHeaderWhenCollapsed: true
        isMenu: false
        actions: [
            Kirigami.Action {
                text: qsTr("Notes"); icon.name: "view-pim-notes"
                checkable: true; checked: root.section === "note"
                shortcut: "Ctrl+1"
                onTriggered: root.showSection("note")
            },
            Kirigami.Action {
                text: qsTr("Memos"); icon.name: "knotes"
                checkable: true; checked: root.section === "memo"
                shortcut: "Ctrl+2"
                onTriggered: root.showSection("memo")
            },
            Kirigami.Action {
                text: qsTr("To-dos"); icon.name: "view-task"
                checkable: true; checked: root.section === "task"
                onTriggered: root.showSection("task")
            },
            Kirigami.Action {
                text: qsTr("Habits"); icon.name: "view-calendar-day"
                checkable: true; checked: root.section === "habit"
                onTriggered: root.showSection("habit")
            },
            Kirigami.Action {
                text: qsTr("Journal"); icon.name: "view-pim-journal"
                checkable: true; checked: root.section === "journal"
                onTriggered: root.showSection("journal")
            },
            Kirigami.Action { separator: true },
            Kirigami.Action {
                text: qsTr("Trash"); icon.name: "user-trash"
                checkable: true; checked: root.section === "trash"
                onTriggered: root.showSection("trash")
            },
            Kirigami.Action {
                text: qsTr("Settings"); icon.name: "configure"
                checkable: true; checked: root.section === "settings"
                onTriggered: root.showSection("settings")
            },
            Kirigami.Action {
                text: qsTr("Lock"); icon.name: "object-locked"
                shortcut: "Ctrl+L"
                onTriggered: backend.lock()
            }
        ]
    }

    // `pim --selftest <dir>` (development / CI only)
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
    pageStack.globalToolBar.style: Kirigami.ApplicationHeaderStyle.ToolBar
    pageStack.columnView.columnResizeMode: Kirigami.ColumnView.DynamicColumns
}
