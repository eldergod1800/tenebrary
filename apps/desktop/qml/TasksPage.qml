// SPDX-License-Identifier: GPL-3.0-or-later
// To-dos: views and lists | tasks (with quick add) | the selected task
// (TaskDetailPage, the next column in the window's page stack).
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.Page {
    id: page
    required property var backend
    required property var window
    property string openId: ""
    property string currentId: ""
    // "view:today" … or "list:<name>"
    property string scope: "view:today"
    property var overview: ({ views: {}, lists: [] })
    property var tasks: []
    // what the list shows: tasks and, under each open one, its subtasks
    readonly property var rows: {
        const out = []
        let last = null
        const add = (t, depth, group, first) => {
            out.push({ task: t, depth: depth, group: group, first: first })
            if (!t.collapsed)
                for (const s of t.subtaskItems || []) add(s, depth + 1, group, false)
        }
        for (const t of tasks) {
            const g = groupOf(t)
            add(t, 0, g, g !== last)
            last = g
        }
        return out
    }

    readonly property var views: [
        { key: "inbox", label: qsTr("Inbox"), icon: "mail-folder-inbox" },
        { key: "today", label: qsTr("Today"), icon: "go-jump-today" },
        { key: "next7", label: qsTr("Next 7 days"), icon: "view-calendar-week" },
        { key: "all", label: qsTr("All"), icon: "view-list-details" },
        { key: "calendar", label: qsTr("Calendar"), icon: "view-calendar-month" },
        { key: "completed", label: qsTr("Completed"), icon: "checkmark" }
    ]

    // "Computer/NixOS" is the list NixOS in the folder Computer
    function partsOf(name) { const p = name.split("/").map(x => x.trim()).filter(x => x); return p.length ? p : [name] }
    readonly property string parentFolder: scope.startsWith("list:") ? partsOf(scope.slice(5)).slice(0, -1).join(" › ") : ""
    title: scope.startsWith("list:") ? partsOf(scope.slice(5)).pop() : (views.find(v => "view:" + v.key === scope) || {}).label || qsTr("To-dos")
    padding: 0
    readonly property bool calendarMode: scope === "view:calendar"
    // the month needs room: wider while the calendar is showing
    // … as far as the to-do open beside it leaves any
    readonly property bool pane: currentId !== "" && window.pageStack.depth > 1
    readonly property int monthWidth: pane ? Math.max(480, Math.min(820, window.pageStack.width - Ink.px(400))) : 820
    readonly property PaneWidth paneWidth: PaneWidth {
        of: page
        minimum: page.calendarMode ? Math.min(640, page.monthWidth) : 380
        maximum: page.calendarMode ? 1100 : 600
        preferred: page.calendarMode ? page.monthWidth : 460
        least: page.calendarMode ? minimum : 320
        name: page.calendarMode ? "calendar" : "list"
    }

    // a shopping list keeps its ticked items at the bottom until cleared
    readonly property bool shopping: scope.startsWith("list:") && isShopping(scope.slice(5))
    readonly property int ticked: shopping ? tasks.filter(t => t.done).length : 0
    function isShopping(name) { return (overview.lists || []).some(l => l.name === name && l.shopping) }
    function setShopping(name, on) {
        if (!backend.setShoppingList(name, on)) applicationWindow().showPassiveNotification(backend.lastError)
        refresh()
    }
    function clearTicked() {
        const n = Number(backend.clearTicked(scope.slice(5)))
        if (n > 0) applicationWindow().showPassiveNotification(n === 1 ? qsTr("1 item moved to the trash") : qsTr("%1 items moved to the trash").arg(n))
        refresh()
    }
    // the sidebar: ordinary lists, then the shopping lists under a heading,
    // each as a folder tree
    property var folded: []
    readonly property var sidebarLists: {
        const all = (overview.lists || []).map((l, i) => ({ name: l.name, count: l.count, shopping: l.shopping, color: i }))
        const shop = treeOf(all.filter(l => l.shopping))
        if (shop.length) shop[0].heading = true
        return treeOf(all.filter(l => !l.shopping)).concat(shop)
    }
    // Rows in tree order, without those inside a folded folder. A row is a
    // list, a folder (name "") or both. Folded, it counts what's inside.
    function treeOf(lists) {
        const top = { kids: [] }
        for (const l of lists) {
            const parts = partsOf(l.name)
            let at = top
            parts.forEach((p, i) => {
                const last = i === parts.length - 1
                let k = at.kids.find(x => x.label === p && !(last && x.name))
                if (!k) {
                    k = { label: p, path: parts.slice(0, i + 1).join("/"), name: "", count: 0, color: l.color, depth: i, kids: [] }
                    at.kids.push(k)
                }
                if (last) { k.name = l.name; k.count = l.count; k.color = l.color }
                at = k
            })
        }
        const total = n => n.kids.reduce((s, k) => s + total(k), n.count)
        const out = []
        const add = n => {
            const shut = n.kids.length > 0 && folded.indexOf(n.path) >= 0
            out.push({ label: n.label, path: n.path, name: n.name, count: shut ? total(n) : n.count, color: n.color,
                       depth: n.depth, hasChildren: n.kids.length > 0, folded: shut, shopping: lists[0].shopping, heading: false })
            if (!shut) walk(n.kids)
        }
        const walk = kids => kids.slice().sort((a, b) => a.label.toLowerCase() < b.label.toLowerCase() ? -1 : 1).forEach(add)
        walk(top.kids)
        return out
    }
    function setFolded(path, on) {
        if (!backend.setListFolded(path, on)) applicationWindow().showPassiveNotification(backend.lastError)
        folded = JSON.parse(backend.foldedLists())
    }
    // opens the folders a list is in
    function revealList(name) {
        const parts = partsOf(name)
        for (let i = 1; i < parts.length; i++) {
            const p = parts.slice(0, i).join("/")
            if (folded.indexOf(p) >= 0) setFolded(p, false)
        }
    }
    function newList(folder) { listDialog.mode = "new"; listDialog.target = folder; listDialog.open() }

    function refresh() {
        const y = list.contentY
        overview = JSON.parse(backend.taskOverview())
        folded = JSON.parse(backend.foldedLists())
        if (scope.startsWith("list:") && !overview.lists.some(l => "list:" + l.name === scope))
            scope = "view:today"
        // (test the scope itself: calendarMode may not have caught up yet
        // while the scope is changing, which left the list empty)
        if (scope === "view:calendar") {
            calendarLoader.item && calendarLoader.item.refresh()
            tasks = []
        } else {
            tasks = JSON.parse(backend.listTasks(scope, search.text))
        }
        list.contentY = y
    }
    onScopeChanged: {
        if (scope !== "view:calendar") lastListScope = scope
        refresh()
        if (scope.startsWith("list:")) revealList(scope.slice(5))
    }

    function open(id) {
        currentId = id
        const dp = pageStack.depth > 1 ? pageStack.get(1) : null
        if (id && dp && dp.showTask) {
            dp.showTask(id)
            return
        }
        while (pageStack.depth > 1)
            pageStack.pop()
        if (id)
            pageStack.push(Qt.resolvedUrl("TaskDetailPage.qml"), { backend: backend, window: window, itemId: id, tasksPage: page })
    }

    function quickAdd() {
        const line = quick.text.trim()
        if (!line) return
        const id = backend.quickAddTask(line, calendarMode && calendarLoader.item ? "date:" + calendarLoader.item.selected : scope)
        if (!id) {
            applicationWindow().showPassiveNotification(backend.lastError)
            return
        }
        quick.text = ""
        refresh()
        // tell where it went when it isn't visible here
        if (!tasks.some(t => t.id === id)) {
            const d = JSON.parse(backend.taskDetail(id))
            applicationWindow().showPassiveNotification(
                qsTr("Added to %1").arg(d.list || qsTr("Inbox")) + (d.dueText ? " · " + d.dueText : ""))
        }
    }

    function setCollapsed(t, collapsed) {
        if (!backend.setTaskCollapsed(t.id, collapsed))
            applicationWindow().showPassiveNotification(backend.lastError)
        refresh()
    }

    function toggleDone(t) {
        const msg = backend.setTaskDone(t.id, !t.done)
        if (msg) applicationWindow().showPassiveNotification(msg)
        refresh()
    }

    Connections {
        target: page.backend
        function onRevisionChanged() { refreshTimer.restart() }
    }
    Timer { id: refreshTimer; interval: 150; onTriggered: page.refresh() }
    // Re-sort and move overdue/today markers when the date changes.
    Timer { interval: 60000; repeat: true; running: true; onTriggered: page.refresh() }

    Component.onCompleted: {
        refresh()
        if (openId) open(openId)
        quick.forceActiveFocus()
    }

    actions: [
        Kirigami.Action {
            icon.name: "list-add"
            text: qsTr("New list…")
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: { listDialog.mode = "new"; listDialog.target = ""; listDialog.open() }
        }
    ]

    // shown in the window's sidebar under the sections
    readonly property var listColors: [Ink.success, Ink.plum, Ink.info, Ink.warning, Ink.danger, Ink.accent]
    property Component sidebarContent: Component {
        ColumnLayout {
            spacing: 2
            SectionLabel { text: qsTr("Views") }
            Repeater {
                model: page.views
                delegate: ScopeRow {
                    required property var modelData
                    scopeKey: "view:" + modelData.key
                    label: modelData.label
                    iconName: modelData.icon
                    n: modelData.key === "completed" || modelData.key === "calendar" ? 0 : (page.overview.views[modelData.key] || 0)
                }
            }
            SectionLabel {
                text: qsTr("Lists")
                addLabel: qsTr("New list")
                onAddClicked: { listDialog.mode = "new"; listDialog.target = ""; listDialog.open() }
            }
            ListView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.minimumHeight: Math.min(contentHeight, Ink.px(34) * 5)
                clip: true
                spacing: 2
                interactive: contentHeight > height
                boundsBehavior: Flickable.StopAtBounds
                model: page.sidebarLists
                // the open list stays in view
                currentIndex: page.sidebarLists.findIndex(l => "list:" + l.name === page.scope)
                onCountChanged: Qt.callLater(() => { if (currentIndex >= 0) positionViewAtIndex(currentIndex, ListView.Contain) })
                onCurrentIndexChanged: Qt.callLater(() => { if (currentIndex >= 0) positionViewAtIndex(currentIndex, ListView.Contain) })
                Controls.ScrollBar.vertical: Controls.ScrollBar { id: listsBar }
                delegate: ColumnLayout {
                    required property var modelData
                    width: ListView.view.width - (listsBar.size < 1 ? listsBar.width + 2 : 0)
                    spacing: 2
                    SectionLabel { visible: modelData.heading; text: qsTr("Shopping") }
                    ScopeRow {
                        scopeKey: modelData.name ? "list:" + modelData.name : ""
                        label: modelData.label
                        folderPath: modelData.path
                        hasChildren: modelData.hasChildren
                        folded: modelData.folded
                        shopping: modelData.shopping
                        indent: page.anyFolders ? 14 + modelData.depth * 16 : 0
                        iconName: modelData.hasChildren ? (modelData.folded ? "folder" : "folder-open") : ""
                        swatch: modelData.hasChildren ? "transparent" : page.listColors[modelData.color % page.listColors.length]
                        n: modelData.count
                        listName: modelData.name
                    }
                }
            }
        }
    }

    RowLayout {
        anchors.fill: parent
        spacing: 0

        // ── tasks ──
        Rectangle {
          Layout.fillWidth: true
          Layout.fillHeight: true
          color: Ink.list
          HeaderBand {}
          ColumnLayout {
            anchors.fill: parent
            anchors.leftMargin: 18
            anchors.rightMargin: 18
            spacing: 10
            RowLayout {
                Layout.fillWidth: true
                Layout.leftMargin: 4
                Layout.preferredHeight: Ink.bandHeight
                Layout.bottomMargin: 4
                spacing: 12
                Controls.Label {
                    text: page.title
                    color: Ink.bandText
                    font.pointSize: Ink.sizeHeading
                    font.weight: Font.Bold
                }
                Controls.Label {
                    Layout.fillWidth: true
                    text: (page.parentFolder ? qsTr("in %1").arg(page.parentFolder) + " · " : "") + (page.scope === "view:today" || page.calendarMode ? new Date().toLocaleDateString(Qt.locale(), "dddd, MMMM d")
                        : page.shopping ? qsTr("%1 to buy").arg(page.tasks.length - page.ticked)
                        : page.tasks.length === 1 ? qsTr("1 task") : qsTr("%1 tasks").arg(page.tasks.length))
                    color: Ink.bandMuted
                    elide: Text.ElideRight
                }
                InkButton {
                    visible: page.ticked > 0
                    text: qsTr("Clear ticked")
                    onClicked: page.clearTicked()
                    Controls.ToolTip.text: qsTr("Move the ticked items to the trash")
                    Controls.ToolTip.visible: hovered
                }
                // List | Calendar
                Rectangle {
                    visible: !page.shopping
                    implicitWidth: seg.implicitWidth + 6
                    implicitHeight: seg.implicitHeight + 6
                    radius: Ink.radiusSmall + 1
                    color: Ink.field
                    RowLayout {
                        id: seg
                        anchors.centerIn: parent
                        spacing: 0
                        Repeater {
                            model: [{ label: qsTr("List"), cal: false }, { label: qsTr("Calendar"), cal: true }]
                            delegate: Controls.AbstractButton {
                                required property var modelData
                                readonly property bool on: page.calendarMode === modelData.cal
                                text: modelData.label
                                hoverEnabled: true
                                implicitWidth: segLabel.implicitWidth + 20
                                implicitHeight: segLabel.implicitHeight + 8
                                background: Rectangle { radius: 7; color: parent.on ? Ink.selectedNav : "transparent" }
                                contentItem: Controls.Label {
                                    id: segLabel
                                    text: parent.text
                                    horizontalAlignment: Text.AlignHCenter
                                    color: parent.on ? Ink.selectedText : parent.hovered ? Ink.text : Ink.textMuted
                                }
                                onClicked: if (!on) page.scope = modelData.cal ? "view:calendar" : (page.lastListScope || "view:today")
                            }
                        }
                    }
                }
                Controls.ToolButton {
                    icon.name: "overflow-menu"
                    display: Controls.AbstractButton.IconOnly
                    text: qsTr("More")
                    onClicked: moreMenu.popup()
                    Controls.Menu {
                        id: moreMenu
                        Controls.MenuItem { text: qsTr("New list…"); icon.name: "list-add"; onTriggered: { listDialog.mode = "new"; listDialog.target = ""; listDialog.open() } }
                        Controls.MenuItem {
                            enabled: page.scope.startsWith("list:")
                            checkable: true
                            checked: page.shopping
                            text: qsTr("Use as a shopping list")
                            onTriggered: page.setShopping(page.scope.slice(5), !page.shopping)
                        }
                        Controls.MenuSeparator {}
                        Controls.MenuItem { text: qsTr("Import from OpenTodo…"); icon.name: "document-import"; onTriggered: { importDialog.kind = "opentodo"; importDialog.open() } }
                    }
                }
            }
            // quick add
            Controls.TextField {
                id: quick
                Layout.fillWidth: true
                visible: page.scope !== "view:completed"
                leftPadding: 40
                rightPadding: 14
                topPadding: 11
                bottomPadding: 11
                color: Ink.text
                placeholderTextColor: Ink.textFaint
                background: Rectangle {
                    radius: Ink.radiusLarge
                    color: Ink.field
                    border.width: 1
                    border.color: quick.activeFocus ? Ink.selectedRing : Ink.line
                    Kirigami.Icon {
                        x: 14
                        anchors.verticalCenter: parent.verticalCenter
                        source: "list-add"
                        isMask: true
                        color: Ink.accent
                        implicitWidth: 16
                        implicitHeight: 16
                    }
                }
                placeholderText: page.calendarMode && calendarLoader.item
                    ? qsTr("Add a task on %1…").arg(new Date(calendarLoader.item.selected + "T12:00:00").toLocaleDateString(Qt.locale(), "ddd, MMM d"))
                    : page.shopping ? qsTr("Add an item…")
                    : qsTr("Add a task — try “Pay rent tomorrow 5pm !high #home every month”")
                onAccepted: page.quickAdd()
                Controls.ToolTip.text: qsTr("Dates: today, tomorrow, fri, next week, in 3 days, dec 29, 1/15 · Times: 5pm, 17:30, noon\nPriority: !1 !2 !3 (or !low !med !high) · Tags: #home · List: ~Bills or ~\"Long name\"\nRepeat: daily, every monday and thursday, every weekday, every 3 days, monthly")
                Controls.ToolTip.visible: activeFocus && text.length === 0 && !page.shopping
                Controls.ToolTip.delay: 600
            }
            Kirigami.SearchField {
                id: search
                visible: !page.calendarMode
                Layout.fillWidth: true
                placeholderText: page.shopping ? qsTr("Search this list…") : qsTr("Search tasks…")
                onTextChanged: page.refresh()
            }
            Loader {
                id: calendarLoader
                active: page.calendarMode
                visible: active
                Layout.fillWidth: true
                Layout.fillHeight: true
                sourceComponent: TaskCalendar {
                    backend: page.backend
                    currentId: page.currentId
                    onOpenTask: id => page.open(id)
                    onMenuRequested: task => itemMenu.popupFor(task)
                }
            }
            ListView {
                id: list
                visible: !page.calendarMode
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                spacing: 2
                boundsBehavior: Flickable.StopAtBounds
                model: page.rows
                Controls.ScrollBar.vertical: Controls.ScrollBar { id: listBar }
                delegate: ColumnLayout {
                    id: taskBox
                    required property var modelData
                    required property int index
                    width: ListView.view.width - (listBar.size < 1 ? listBar.width + 4 : 0)
                    spacing: 0
                    readonly property var task: modelData.task
                    readonly property string group: modelData.group
                    readonly property bool firstOfGroup: modelData.first
                    // Overdue / Today / Upcoming / No date (tasks come sorted by due date)
                    RowLayout {
                        visible: taskBox.firstOfGroup && page.showGroups
                        Layout.fillWidth: true
                        Layout.leftMargin: 4
                        Layout.topMargin: taskBox.index === 0 ? 4 : 14
                        Layout.bottomMargin: 4
                        spacing: 8
                        Controls.Label {
                            text: page.groupLabel(taskBox.group).toUpperCase()
                            color: taskBox.group === "overdue" ? Ink.danger : Ink.textMuted
                            font.pointSize: Ink.sizeSmall
                            font.weight: Font.DemiBold
                            font.letterSpacing: 0.6
                        }
                        Controls.Label {
                            text: page.tasks.filter(t => page.groupOf(t) === taskBox.group).length
                            color: Ink.textFaint
                            font.pointSize: Ink.sizeSmall
                        }
                    }
                    TaskRow {
                        Layout.fillWidth: true
                        task: taskBox.task
                        depth: taskBox.modelData.depth
                        selected: taskBox.task.id === page.currentId
                        showList: depth === 0 && !page.scope.startsWith("list:")
                        listColor: page.colorOfList(taskBox.task.list)
                        // clicking a folded task also unfolds its subtasks
                        onOpenRequested: {
                            const t = taskBox.task
                            page.open(t.id)
                            if (t.collapsed && t.subtasks > 0) Qt.callLater(page.setCollapsed, t, false)
                        }
                        onToggleRequested: page.toggleDone(taskBox.task)
                        TapHandler {
                            acceptedButtons: Qt.RightButton
                            onTapped: itemMenu.popupFor(taskBox.task)
                        }
                        onCollapseRequested: Qt.callLater(page.setCollapsed, taskBox.task, !taskBox.task.collapsed)
                    }
                }
                Kirigami.PlaceholderMessage {
                    anchors.centerIn: parent
                    width: parent.width - Kirigami.Units.gridUnit * 2
                    visible: list.count === 0
                    icon.name: page.scope === "view:completed" ? "checkmark" : "view-task"
                    text: search.text ? qsTr("No tasks match")
                        : page.scope === "view:today" ? qsTr("Nothing due today")
                        : page.scope === "view:completed" ? qsTr("Nothing completed yet")
                        : page.shopping ? qsTr("Nothing to buy")
                        : qsTr("No tasks here")
                    explanation: search.text || page.scope === "view:completed" ? "" : page.shopping ? qsTr("Type an item in the box above and press Enter.") : qsTr("Type a task in the box above and press Enter.")
                }
            }
          }
        }
    }

    // group headings in the task list
    readonly property bool showGroups: scope !== "view:completed"
    function groupOf(t) {
        if (!t) return ""
        if (t.done) return "done"
        if (shopping) return "none"
        if (t.overdue) return "overdue"
        if (t.dueToday) return "today"
        if (t.dueText) return "later"
        return "none"
    }
    function groupLabel(g) {
        if (shopping) return g === "done" ? qsTr("Ticked") : qsTr("To buy")
        return { overdue: qsTr("Overdue"), today: qsTr("Today"), later: qsTr("Upcoming"), none: qsTr("No date"), done: qsTr("Completed") }[g] || ""
    }
    function colorOfList(name) {
        const i = (overview.lists || []).findIndex(l => l.name === name)
        return i < 0 ? Ink.textFaint : listColors[i % listColors.length]
    }
    // the last list view, so List | Calendar can switch back
    property string lastListScope: "view:today"

    readonly property bool anyFolders: sidebarLists.some(l => l.hasChildren)

    component ScopeRow: NavItem {
        id: srow
        property string scopeKey
        property string label
        property int n: 0
        property string listName: ""
        property string folderPath: ""
        property bool hasChildren: false
        property bool folded: false
        property bool shopping: false
        text: label
        selected: page.scope === scopeKey
        count: n > 0 ? String(n) : ""
        // a folder that isn't a list itself just opens and closes
        onClicked: scopeKey ? page.scope = scopeKey : page.setFolded(folderPath, !folded)
        onDoubleClicked: if (scopeKey && hasChildren) page.setFolded(folderPath, !folded)
        Controls.ToolButton {
            visible: srow.hasChildren
            x: srow.leftPadding - 19
            anchors.verticalCenter: parent.verticalCenter
            icon.name: srow.folded ? "arrow-right" : "arrow-down"
            icon.color: Ink.textFaint
            icon.width: 12
            icon.height: 12
            implicitWidth: Ink.px(18)
            implicitHeight: Ink.px(18)
            padding: 0
            flat: true
            display: Controls.AbstractButton.IconOnly
            text: srow.folded ? qsTr("Expand") : qsTr("Collapse")
            onClicked: page.setFolded(srow.folderPath, !srow.folded)
        }
        TapHandler {
            acceptedButtons: Qt.RightButton
            enabled: srow.folderPath !== ""
            onTapped: srow.listName ? listMenu.popupFor(srow.listName) : listFolderMenu.popupFor(srow.folderPath, srow.shopping)
        }
    }

    ImportDialog {
        id: importDialog
        backend: page.backend
        onFinished: message => applicationWindow().showPassiveNotification(message, "long")
    }

    property alias itemMenu: itemMenu
    ItemMenu { id: itemMenu; host: page }

    // the lists in a folder; shopping lists have a tree of their own
    function listsIn(path, shop) {
        return (overview.lists || []).map(l => l.name).filter(n => isShopping(n) === shop && partsOf(n).join("/").startsWith(path + "/"))
    }
    function deleteListFolder(path, shop) {
        for (const n of listsIn(path, shop))
            if (!backend.deleteTaskList(n)) { applicationWindow().showPassiveNotification(backend.lastError); break }
        refresh()
    }

    Controls.Menu {
        id: listFolderMenu
        property string path: ""
        property bool shopping: false
        function popupFor(p, shop) { path = p; shopping = shop; popup() }
        Controls.MenuItem { icon.name: "list-add"; text: qsTr("New list inside…"); onTriggered: page.newList(listFolderMenu.path) }
        Controls.MenuItem {
            icon.name: "edit-delete"
            text: qsTr("Delete folder…")
            onTriggered: { deleteListFolderDialog.path = listFolderMenu.path; deleteListFolderDialog.shopping = listFolderMenu.shopping; deleteListFolderDialog.open() }
        }
    }

    Controls.Menu {
        id: listMenu
        property string name: ""
        function popupFor(n) { name = n; popup() }
        Controls.MenuItem { icon.name: "list-add"; text: qsTr("New list inside…"); onTriggered: page.newList(listMenu.name) }
        Controls.MenuItem { icon.name: "edit-rename"; text: qsTr("Rename…"); onTriggered: { listDialog.mode = "rename"; listDialog.target = listMenu.name; listDialog.open() } }
        Controls.MenuItem {
            checkable: true
            checked: page.isShopping(listMenu.name)
            text: qsTr("Use as a shopping list")
            onTriggered: page.setShopping(listMenu.name, !page.isShopping(listMenu.name))
        }
        Controls.MenuItem { icon.name: "edit-delete"; text: qsTr("Delete list…"); onTriggered: { deleteListDialog.name = listMenu.name; deleteListDialog.open() } }
    }

    Kirigami.PromptDialog {
        id: listDialog
        property string mode: "new"
        property string target: ""
        title: mode === "new" ? (target ? qsTr("New list in “%1”").arg(target.split("/").pop()) : qsTr("New list")) : qsTr("Rename list")
        standardButtons: Kirigami.Dialog.Ok | Kirigami.Dialog.Cancel
        onOpened: { listName.text = mode === "rename" ? target : ""; listName.selectAll(); shopBox.checked = false; listName.forceActiveFocus() }
        onAccepted: {
            const r = mode === "new" ? page.backend.addTaskList(target && listName.text.trim() ? target + "/" + listName.text.trim() : listName.text)
                    : (listName.text.trim() === target ? target : page.backend.renameTaskList(target, listName.text))
            if (r && mode === "new" && shopBox.checked) page.backend.setShoppingList(r, true)
            if (r) { page.refresh(); page.scope = "list:" + r }
            else applicationWindow().showPassiveNotification(page.backend.lastError)
        }
        ColumnLayout {
            spacing: Kirigami.Units.largeSpacing
            Controls.TextField {
                id: listName
                Layout.fillWidth: true
                Layout.preferredWidth: Kirigami.Units.gridUnit * 16
                placeholderText: qsTr("List name")
                onAccepted: listDialog.accept()
            }
            Controls.CheckBox {
                id: shopBox
                visible: listDialog.mode === "new"
                text: qsTr("Shopping list")
                Controls.ToolTip.text: qsTr("Ticked items stay at the bottom until you clear them, and nothing here shows in All or Completed.")
                Controls.ToolTip.visible: hovered
            }
        }
    }

    Kirigami.PromptDialog {
        id: deleteListFolderDialog
        property string path: ""
        property bool shopping: false
        readonly property var names: page.listsIn(path, shopping)
        title: qsTr("Delete folder “%1”?").arg(path.split("/").pop())
        subtitle: qsTr("This removes the lists in it: %1. Their tasks are kept and move to the Inbox.").arg(names.map(n => page.partsOf(n).pop()).join(", "))
        standardButtons: Kirigami.Dialog.Cancel
        customFooterActions: Kirigami.Action {
            text: qsTr("Delete folder")
            icon.name: "edit-delete"
            onTriggered: {
                const path = deleteListFolderDialog.path, shop = deleteListFolderDialog.shopping
                deleteListFolderDialog.close()
                page.deleteListFolder(path, shop)
            }
        }
    }

    Kirigami.PromptDialog {
        id: deleteListDialog
        property string name: ""
        title: qsTr("Delete list “%1”?").arg(name)
        subtitle: qsTr("The list is removed. Its tasks are kept and move to the Inbox.")
        standardButtons: Kirigami.Dialog.Cancel
        customFooterActions: Kirigami.Action {
            text: qsTr("Delete list")
            icon.name: "edit-delete"
            onTriggered: {
                if (page.backend.deleteTaskList(deleteListDialog.name)) page.scope = "view:inbox"
                deleteListDialog.close()
                page.refresh()
            }
        }
    }
}
