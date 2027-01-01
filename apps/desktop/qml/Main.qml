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
    // Plasma has separate fonts for tool buttons and menus: ours for those too.
    font.family: Qt.application.font.family
    font.pointSize: Ink.pt(10)   // all controls take it from here, also when it's changed

    // Ink: no title bar per page (each pane draws its own header), and no
    // lines between the columns.
    pageStack.globalToolBar.style: Kirigami.ApplicationHeaderStyle.None
    pageStack.columnView.separatorVisible: false

    property string section: "note"

    Backend { id: backend }
    // texts made by the backend: again when the setting changes
    function applyDisplay() { backend.setDisplay(Ink.clock24, Ink.firstDay) }
    Connections {
        target: Ink
        function onClock24Changed() { root.applyDisplay() }
    }
    // Children that declare their own `backend` property must not write
    // `backend: backend` (that refers to themselves); they use this instead.
    readonly property var appBackend: backend

    // Pages ask the window to open links, so cross-section links work anywhere.
    function openLink(href) {
        const m = /^pim:\/\/(note|memo|task|habit|journal|date)\/([0-9a-f-]{36})$/.exec(href)
        if (m) {
            // it may have moved since the link was made
            showSection(backend.sectionOf(m[2]) || m[1], m[2])
        } else if (/^(https?|mailto):/.test(href)) {
            Qt.openUrlExternally(href)
        }
    }

    // Trashes an item, with a chance to undo. Here, not in the pages: the
    // Undo must still work after switching to another section.
    function moveToTrash(id, title) {
        if (!backend.deleteItem(id)) {
            showPassiveNotification(backend.lastError || qsTr("Couldn't move that to the trash."))
            return false
        }
        const short_ = title.length > 40 ? title.slice(0, 39) + "…" : title
        showPassiveNotification(qsTr("Moved “%1” to the trash").arg(short_), "long", qsTr("Undo"), () => root.undoTrash(id))
        return true
    }
    // place: {section, place, name} as MoveDialog lists them
    function moveItem(id, title, place) {
        if (!backend.moveItem(id, place.section, place.place)) {
            showPassiveNotification(backend.lastError || qsTr("Couldn't move that."))
            return false
        }
        showPassiveNotification(qsTr("Moved “%1” to %2").arg(title).arg(place.name), "long", qsTr("Undo"), () => root.undoMoveItem(id))
        return true
    }
    function undoMoveItem(id) {
        if (!backend.undoMoveItem(id)) showPassiveNotification(backend.lastError)
    }
    function undoTrash(id) {
        if (!backend.restoreItem(id)) showPassiveNotification(backend.lastError)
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
        case "date":
            sectionPage = pageStack.push(Qt.resolvedUrl("DatesPage.qml"), { backend: backend, window: root, openId: openId || "" })
            break
        case "trash":
            sectionPage = pageStack.push(Qt.resolvedUrl("TrashPage.qml"), { backend: backend })
            break
        case "settings":
            sectionPage = pageStack.push(Qt.resolvedUrl("SettingsPage.qml"), { backend: backend, desktop: desktop })
            break
        case "about":
            sectionPage = pageStack.push(Qt.resolvedUrl("AboutPage.qml"), { backend: backend })
            break
        default:
            sectionPage = pageStack.push(Qt.resolvedUrl("ComingSoonPage.qml"), { sectionName: name })
        }
    }

    Connections {
        target: backend
        // fields that save when left: leave the one being typed in
        function onClipWaiting() {
            if (!root.selfTesting)
                notifier.notify(qsTr("A web clip is waiting"), qsTr("Unlock Tenebrary to save it. It's lost if you quit first."), "clip", true)
        }
        function onAboutToLock() { if (root.activeFocusItem) root.contentItem.forceActiveFocus() }
        function onUnlockedChanged() {
            // Set explicitly: Kirigami assigns drawerOpen itself, which
            // breaks a binding, so the sidebar could stay after a lock.
            root.globalDrawer.drawerOpen = backend.unlocked
            if (backend.unlocked) {
                root.showSection("note")
                notifier.withdraw("unlock")
                Qt.callLater(root.afterUnlock)
            } else {
                root.remindersReady = false
                root.pageStack.clear()
                root.pageStack.push(unlockPage)
            }
        }
    }

    // Running in the background: closing the window leaves the app in the
    // system tray, so reminders keep coming. Starting it again, the tray
    // icon or a notification brings the window back.
    readonly property bool startHidden: Qt.application.arguments.indexOf("--background") >= 0
    visible: false
    Component.onCompleted: {
        applyDisplay()
        restoreWindow()
        if (!startHidden) showWindow()
        if (!selfTesting) backend.clipperStart()
    }

    // The window opens the way it was last: its size, and maximized or not.
    property bool wasMaximized: false
    property size normalSize: Qt.size(1200, 800)
    function restoreWindow() {
        const s = selfTesting ? {} : desktop.windowState()
        if (s.width > 0 && s.height > 0) {
            // it may have been on a bigger screen
            const fit = (want, most) => most > 0 ? Math.min(want, most) : want
            width = Math.max(minimumWidth, fit(s.width, Screen.desktopAvailableWidth))
            height = Math.max(400, fit(s.height, Screen.desktopAvailableHeight))
            wasMaximized = !!s.maximized
        }
        normalSize = Qt.size(width, height)
    }
    // Late, once the size and the state have settled: they change one by one.
    Timer { id: windowChanged; interval: 400; onTriggered: root.rememberWindow() }
    function rememberWindow() {
        windowChanged.stop()
        if (visibility === Window.Windowed) {
            wasMaximized = false
            normalSize = Qt.size(width, height)
        } else if (visibility === Window.Maximized) {
            wasMaximized = true
        } else {
            return
        }
        if (!selfTesting) desktop.saveWindowState(normalSize.width, normalSize.height, wasMaximized)
    }
    onVisibilityChanged: if (visible) windowChanged.restart()
    onWidthChanged: if (visible) windowChanged.restart()
    onHeightChanged: if (visible) windowChanged.restart()
    onClosing: close => {
        if (windowChanged.running) rememberWindow()
        if (!selfTesting && desktop.keepRunning && desktop.trayShown) {
            close.accepted = false
            root.hide()
            if (desktop.firstHide())
                notifier.notify(qsTr("Tenebrary is still running"),
                                qsTr("It stays in the system tray so reminders keep coming. Quit it from the tray icon, or change this in Settings."), "show")
        } else {
            Qt.quit()
        }
    }
    function showWindow() {
        // show() alone would forget that it was maximized
        if (!root.visible || root.visibility === Window.Minimized)
            wasMaximized ? root.showMaximized() : root.showNormal()
        root.raise()
        root.requestActivate()
    }
    Desktop {
        id: desktop
        active: !root.selfTesting
        locked: !backend.unlocked
        onShowRequested: root.showWindow()
        onQuickMemoRequested: root.quickMemo()
        onLockRequested: backend.lock()
        onAutoLockRequested: root.autoLock()
        onQuitRequested: Qt.quit()
    }
    readonly property var desktopControl: desktop

    // Quick memo: a small window of its own. With the vault locked, unlock
    // comes first and the memo window opens after it.
    property bool memoAfterUnlock: false
    readonly property var quickMemoWindow: quickMemoWin
    function quickMemo() {
        if (backend.unlocked) {
            quickMemoWin.present()
        } else {
            memoAfterUnlock = true
            showWindow()
        }
    }
    QuickMemo {
        id: quickMemoWin
        backend: root.appBackend
        transientParent: null       // must show while the main window is hidden
        onNeedsUnlock: root.quickMemo()
    }

    // Started at login the vault is locked, and reminders can't be read
    // until it's opened: say so instead of staying silent.
    Timer {
        property int tries: 0
        interval: 3000
        repeat: true
        running: root.startHidden && !root.selfTesting && backend.vaultExists && !backend.unlocked && tries < 40
        onTriggered: {
            // the notification service may start after us: try again until it's there
            tries = notifier.notify(qsTr("Tenebrary is locked"), qsTr("Unlock it to get your reminders."), "unlock", true) ? 40 : tries + 1
        }
    }

    // Task and habit reminders: checked every 20 s while the vault is
    // unlocked. What fell due while the app was closed or locked, or the
    // computer asleep, is shown as missed.
    Notifier {
        id: notifier
        onActivated: key => {
            root.showWindow()
            if (!backend.unlocked || key === "show" || key === "unlock" || key === "clip") return
            if (key === "missed") root.showSection("task")
            else if (key.startsWith("habit:")) root.showSection("habit", key.slice(6))
            else if (key.startsWith("date:")) root.showSection("date", key.slice(5))
            else root.showSection("task", key)
        }
    }
    property bool remindersReady: false
    property real remindersSince: 0
    property real remindersSaved: 0
    // Locked by itself (not by the user): the reminders known at that moment
    // stay in memory, so they still come. Locking by hand stops them.
    property var lockedPlan: null
    function autoLock() {
        if (!backend.unlocked) return
        const from = remindersReady ? remindersSince : Date.now()
        const plan = JSON.parse(backend.upcomingReminders(from)).items
        remindersSince = from
        backend.lock()
        lockedPlan = plan
    }
    function afterUnlock() {
        if (!backend.unlocked) return
        if (memoAfterUnlock) { memoAfterUnlock = false; quickMemoWin.present() }
        notifier.withdraw("clip")
        const clips = backend.saveWaitingClips()
        if (clips > 0) root.showPassiveNotification(clips === 1 ? qsTr("Saved 1 web clip") : qsTr("Saved %1 web clips").arg(clips))
        // Sync first, so tasks already done on another device don't come
        // up as missed. Offline or slow: go ahead after 15 s.
        autoSync(true)
        if (backend.syncBusy) reminderWait.restart()
        else startReminders()
    }
    function startReminders() {
        reminderWait.stop()
        if (!backend.unlocked || remindersReady) return
        const now = Date.now(), seen = backend.remindersSeen()
        const shown = lockedPlan ? remindersSince : 0 // while it was locked
        lockedPlan = null
        remindersSince = Math.max(shown, seen > 0 && seen <= now ? seen : now - 60000)
        remindersSaved = 0
        remindersReady = true
    }
    Timer { id: reminderWait; interval: 15000; onTriggered: root.startReminders() }

    /// What to show for reminders `list` at `now`: [{title, body, key}].
    /// More than 5 minutes late is "missed": the latest one per task, and a
    /// single summary when there are more than three.
    function reminderNotices(list, now) {
        const onTime = [], missed = new Map()
        for (const r of list) {
            if (r.at >= now - 300000) onTime.push({ title: r.title, body: r.body, key: r.id })
            else { missed.delete(r.id); missed.set(r.id, r) }
        }
        const late = Array.from(missed.values()).filter(r => !onTime.some(o => o.key === r.id))
        if (late.length > 3) {
            const names = late.slice(-5).reverse().map(r => r.title)
            if (late.length > 5) names.push(qsTr("and %1 more").arg(late.length - 5))
            return [{ title: qsTr("%1 missed reminders").arg(late.length), body: names.join("\n"), key: "missed" }].concat(onTime)
        }
        return late.map(r => ({ title: r.title, body: qsTr("Missed reminder") + " · " + r.body, key: r.id })).concat(onTime)
    }
    Timer {
        interval: 20000
        repeat: true
        running: backend.unlocked ? root.remindersReady : root.lockedPlan !== null
        triggeredOnStart: true
        onTriggered: {
            const now = Date.now()
            // the self-test must never pop up notifications on the real desktop
            if (root.selfTesting) return
            const due = backend.unlocked ? JSON.parse(backend.dueReminders(root.remindersSince, now))
                : root.lockedPlan.filter(r => r.at > root.remindersSince && r.at <= now)
            for (const n of root.reminderNotices(due, now))
                // They stay on screen until closed or clicked.
                // No notification service: leave the time where it is and
                // try them all again next round.
                if (!notifier.notify(n.title, n.body, n.key, true)) return
            root.remindersSince = now
            if (!backend.unlocked) return
            if (due.length > 0 || now - root.remindersSaved > 300000) {
                backend.setRemindersSeen(now)
                root.remindersSaved = now
            }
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
            root.startReminders()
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
        width: root.sidebarWidth
        leftPadding: 0
        rightPadding: 0
        topPadding: 0
        bottomPadding: 0
        background: Rectangle { color: Ink.sidebar }
        contentItem: Sidebar {
            extra: root.sectionPage && root.sectionPage.sidebarContent ? root.sectionPage.sidebarContent : null
            PaneDivider {
                anchors { top: parent.top; bottom: parent.bottom; right: parent.right }
                width: 6
                lineX: 4
                name: "sidebar"
                current: root.sidebarWidth
                least: root.sidebarLeast
                most: root.sidebarMost
            }
        }
    }

    // Drag the edges between the panes to change their widths.
    readonly property real sidebarLeast: Ink.px(180)
    readonly property real sidebarMost: Math.max(Ink.px(232), Math.min(Ink.px(420), width - 700))
    readonly property real sidebarWidth: Ink.control.widths.sidebar > 0
        ? Math.max(sidebarLeast, Math.min(sidebarMost, Ink.control.widths.sidebar)) : Ink.px(232)
    // the other half of the sidebar's edge, on the page's side
    PaneDivider {
        id: sidebarEdge
        parent: root.pageStack
        z: 100
        visible: backend.unlocked
        width: 5
        height: parent.height
        lineX: 0
        name: "sidebar"
        current: root.sidebarWidth
        least: root.sidebarLeast
        most: root.sidebarMost
    }
    readonly property Item listPane: pageStack.depth === 2 && pageStack.items[0].paneWidth ? pageStack.items[0] : null
    property alias listEdge: listEdge
    PaneDivider {
        id: listEdge
        parent: root.pageStack
        z: 100
        visible: backend.unlocked && root.listPane !== null && x > 0 && x + width < parent.width
        width: 10
        height: parent.height
        x: root.listPane ? root.listPane.x + root.listPane.width - root.pageStack.columnView.contentX - width / 2 : 0
        name: root.listPane ? root.listPane.paneWidth.name : "list"
        current: root.listPane ? root.listPane.width : 0
        least: root.listPane ? root.listPane.paneWidth.least : 0
        most: root.listPane ? root.listPane.paneWidth.most : 0
    }

    Connections {
        target: backend
        function onRecoveryFinished(ok, refused, message) {
            if (ok) root.showPassiveNotification(qsTr("Your new password is set. The recovery key you used no longer works, so make a new one."), 15000,
                                                 qsTr("Open Settings"), () => { root.showSection("settings"); Qt.callLater(() => root.pageStack.currentItem.showRecovery?.()) })
        }
    }

    // Section shortcuts
    Shortcut { sequence: "Ctrl+1"; enabled: backend.unlocked; onActivated: root.showSection("note") }
    Shortcut { sequence: "Ctrl+2"; enabled: backend.unlocked; onActivated: root.showSection("memo") }
    Shortcut { sequence: "Ctrl+3"; enabled: backend.unlocked; onActivated: root.showSection("task") }
    Shortcut { sequence: "Ctrl+4"; enabled: backend.unlocked; onActivated: root.showSection("habit") }
    Shortcut { sequence: "Ctrl+5"; enabled: backend.unlocked; onActivated: root.showSection("journal") }
    Shortcut { sequence: "Ctrl+6"; enabled: backend.unlocked; onActivated: root.showSection("date") }
    Shortcut { sequence: "Ctrl+L"; enabled: backend.unlocked; onActivated: backend.lock() }
    Shortcut { sequence: "Ctrl+Q"; onActivated: Qt.quit() }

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
