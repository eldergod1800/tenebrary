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

    readonly property var views: [
        { key: "inbox", label: qsTr("Inbox"), icon: "mail-folder-inbox" },
        { key: "today", label: qsTr("Today"), icon: "go-jump-today" },
        { key: "next7", label: qsTr("Next 7 days"), icon: "view-calendar-week" },
        { key: "all", label: qsTr("All"), icon: "view-list-details" },
        { key: "calendar", label: qsTr("Calendar"), icon: "view-calendar-month" },
        { key: "completed", label: qsTr("Completed"), icon: "checkmark" }
    ]

    title: scope.startsWith("list:") ? scope.slice(5) : (views.find(v => "view:" + v.key === scope) || {}).label || qsTr("To-dos")
    padding: 0
    readonly property bool calendarMode: scope === "view:calendar"
    // the month needs room: wider while the calendar is showing
    Kirigami.ColumnView.minimumWidth: Kirigami.Units.gridUnit * (calendarMode ? 40 : 26)
    Kirigami.ColumnView.maximumWidth: Kirigami.Units.gridUnit * (calendarMode ? 64 : 36)
    Kirigami.ColumnView.preferredWidth: Kirigami.Units.gridUnit * (calendarMode ? 52 : 32)

    function refresh() {
        const y = list.contentY
        overview = JSON.parse(backend.taskOverview())
        if (scope.startsWith("list:") && !overview.lists.some(l => "list:" + l.name === scope))
            scope = "view:today"
        if (calendarMode) {
            calendarLoader.item && calendarLoader.item.refresh()
            tasks = []
        } else {
            tasks = JSON.parse(backend.listTasks(scope, search.text))
        }
        list.contentY = y
    }
    onScopeChanged: refresh()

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

    RowLayout {
        anchors.fill: parent
        spacing: 0

        // ── views and lists ──
        Controls.ScrollView {
            Layout.preferredWidth: Kirigami.Units.gridUnit * 11
            Layout.fillHeight: true
            ListView {
                id: listList
                clip: true
                model: page.overview.lists
                header: ColumnLayout {
                    width: ListView.view.width
                    spacing: 0
                    Repeater {
                        model: page.views
                        delegate: ScopeRow {
                            required property var modelData
                            scopeKey: "view:" + modelData.key
                            label: modelData.label
                            iconName: modelData.icon
                            count: modelData.key === "completed" || modelData.key === "calendar" ? -1 : (page.overview.views[modelData.key] || 0)
                        }
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.topMargin: Kirigami.Units.largeSpacing
                        Layout.leftMargin: Kirigami.Units.smallSpacing
                        Kirigami.Heading { Layout.fillWidth: true; level: 5; text: qsTr("Lists"); opacity: 0.7 }
                        Controls.ToolButton {
                            icon.name: "list-add"
                            display: Controls.AbstractButton.IconOnly
                            text: qsTr("New list")
                            Controls.ToolTip.text: text
                            Controls.ToolTip.visible: hovered
                            onClicked: { listDialog.mode = "new"; listDialog.target = ""; listDialog.open() }
                        }
                    }
                }
                delegate: ScopeRow {
                    required property var modelData
                    scopeKey: "list:" + modelData.name
                    label: modelData.name
                    iconName: "view-list-details"
                    count: modelData.count
                    listName: modelData.name
                }
            }
        }
        Kirigami.Separator { Layout.fillHeight: true }

        // ── tasks ──
        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0
            Controls.TextField {
                id: quick
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing
                visible: page.scope !== "view:completed"
                placeholderText: page.calendarMode && calendarLoader.item
                    ? qsTr("Add a task on %1…").arg(new Date(calendarLoader.item.selected + "T12:00:00").toLocaleDateString(Qt.locale(), "ddd, MMM d"))
                    : qsTr("Add a task: “Pay rent tomorrow 5pm !high #home every month”")
                onAccepted: page.quickAdd()
                Controls.ToolTip.text: qsTr("Dates: today, tomorrow, fri, next week, in 3 days, dec 29, 1/15 · Times: 5pm, 17:30, noon\nPriority: !1 !2 !3 (or !low !med !high) · Tags: #home · List: ~Bills or ~\"Long name\"\nRepeat: daily, every monday and thursday, every weekday, every 3 days, monthly")
                Controls.ToolTip.visible: activeFocus && text.length === 0
                Controls.ToolTip.delay: 600
            }
            Kirigami.SearchField {
                id: search
                visible: !page.calendarMode
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.smallSpacing
                Layout.rightMargin: Kirigami.Units.smallSpacing
                placeholderText: qsTr("Search tasks…")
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
                }
            }
            Controls.ScrollView {
                visible: !page.calendarMode
                Layout.fillWidth: true
                Layout.fillHeight: true
                ListView {
                    id: list
                    clip: true
                    model: page.tasks
                    delegate: TaskRow {
                        required property var modelData
                        width: ListView.view.width
                        // a thin line between tasks
                        Kirigami.Separator {
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.bottom: parent.bottom
                            anchors.leftMargin: Kirigami.Units.largeSpacing
                            anchors.rightMargin: Kirigami.Units.largeSpacing
                            opacity: 0.6
                        }
                        task: modelData
                        selected: modelData.id === page.currentId
                        showList: !page.scope.startsWith("list:")
                        onOpenRequested: page.open(modelData.id)
                        onToggleRequested: page.toggleDone(modelData)
                    }
                    Kirigami.PlaceholderMessage {
                        anchors.centerIn: parent
                        width: parent.width - Kirigami.Units.gridUnit * 2
                        visible: list.count === 0
                        icon.name: page.scope === "view:completed" ? "checkmark" : "view-task"
                        text: search.text ? qsTr("No tasks match")
                            : page.scope === "view:today" ? qsTr("Nothing due today")
                            : page.scope === "view:completed" ? qsTr("Nothing completed yet")
                            : qsTr("No tasks here")
                        explanation: search.text || page.scope === "view:completed" ? "" : qsTr("Type a task in the box above and press Enter.")
                    }
                }
            }
        }
    }

    component ScopeRow: Controls.ItemDelegate {
        id: srow
        property string scopeKey
        property string label
        property string iconName
        property int count: 0
        property string listName: ""
        Layout.fillWidth: true
        width: ListView.view ? ListView.view.width : implicitWidth
        highlighted: page.scope === scopeKey
        onClicked: page.scope = scopeKey
        contentItem: RowLayout {
            spacing: Kirigami.Units.smallSpacing
            Kirigami.Icon { source: srow.iconName; implicitWidth: Kirigami.Units.iconSizes.small; implicitHeight: implicitWidth }
            Controls.Label { Layout.fillWidth: true; text: srow.label; elide: Text.ElideRight }
            Controls.Label { visible: srow.count > 0; text: srow.count; font: Kirigami.Theme.smallFont; opacity: 0.6 }
        }
        TapHandler {
            acceptedButtons: Qt.RightButton
            enabled: srow.listName !== ""
            onTapped: listMenu.popupFor(srow.listName)
        }
    }

    Controls.Menu {
        id: listMenu
        property string name: ""
        function popupFor(n) { name = n; popup() }
        Controls.MenuItem { icon.name: "edit-rename"; text: qsTr("Rename…"); onTriggered: { listDialog.mode = "rename"; listDialog.target = listMenu.name; listDialog.open() } }
        Controls.MenuItem { icon.name: "edit-delete"; text: qsTr("Delete list…"); onTriggered: { deleteListDialog.name = listMenu.name; deleteListDialog.open() } }
    }

    Kirigami.PromptDialog {
        id: listDialog
        property string mode: "new"
        property string target: ""
        title: mode === "new" ? qsTr("New list") : qsTr("Rename list")
        standardButtons: Kirigami.Dialog.Ok | Kirigami.Dialog.Cancel
        onOpened: { listName.text = mode === "rename" ? target : ""; listName.selectAll(); listName.forceActiveFocus() }
        onAccepted: {
            const r = mode === "new" ? page.backend.addTaskList(listName.text)
                    : (listName.text.trim() === target ? target : page.backend.renameTaskList(target, listName.text))
            if (r) { page.refresh(); page.scope = "list:" + r }
            else applicationWindow().showPassiveNotification(page.backend.lastError)
        }
        Controls.TextField {
            id: listName
            implicitWidth: Kirigami.Units.gridUnit * 16
            placeholderText: qsTr("List name")
            onAccepted: listDialog.accept()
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
