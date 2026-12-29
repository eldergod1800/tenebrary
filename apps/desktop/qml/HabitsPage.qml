// SPDX-License-Identifier: GPL-3.0-or-later
// Habits: views (sidebar) | habits with their last 7 days | the selected
// habit (HabitDetailPage, the next column in the window's page stack).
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
    // "today" | "all" | "archived"
    property string scope: "today"
    property var overview: ({})
    property var habits: []

    readonly property var views: [
        { key: "today", label: qsTr("Today"), icon: "go-jump-today" },
        { key: "all", label: qsTr("All habits"), icon: "view-list-details" },
        { key: "archived", label: qsTr("Archived"), icon: "archive-extract" }
    ]

    // Colors a habit can have; "" = picked from its id.
    readonly property var swatches: ["#5fb3a1", "#9b8cff", "#6ea8fe", "#e8a25a", "#d07fd6", "#f2766b", "#e6c35c", "#7fc8d6"]
    function colorOf(h) {
        if (h && h.color) return h.color
        let n = 0
        const id = (h && h.id) || ""
        for (let i = 0; i < id.length; i++) n = (n * 31 + id.charCodeAt(i)) % 9973
        return swatches[n % swatches.length]
    }

    // n with the right word (no translation catalog is loaded, so qsTr's %n plurals don't resolve)
    function plural(n, one, many) { return n + " " + (n === 1 ? one : many) }
    title: (views.find(v => v.key === scope) || {}).label || qsTr("Habits")
    padding: 0
    readonly property PaneWidth paneWidth: PaneWidth {
        of: page
        minimum: 420
        maximum: 680
        preferred: 520
    }

    function refresh() {
        const y = list.contentY
        overview = JSON.parse(backend.habitOverview())
        habits = JSON.parse(backend.listHabits(scope, search.text))
        list.contentY = y
    }
    onScopeChanged: refresh()

    function open(id) {
        currentId = id
        const dp = pageStack.depth > 1 ? pageStack.get(1) : null
        if (id && dp && dp.showHabit) {
            dp.showHabit(id)
            return
        }
        while (pageStack.depth > 1)
            pageStack.pop()
        if (id)
            pageStack.push(Qt.resolvedUrl("HabitDetailPage.qml"), { backend: backend, window: window, itemId: id, habitsPage: page })
    }

    function addHabit() {
        const name = quick.text.trim()
        if (!name) return
        const id = backend.createHabit(name)
        if (!id) { applicationWindow().showPassiveNotification(backend.lastError); return }
        quick.text = ""
        if (scope === "archived") scope = "today"
        refresh()
        open(id)
    }

    function check(id, date, action, value) {
        if (!backend.habitCheck(id, date, action, value || ""))
            applicationWindow().showPassiveNotification(backend.lastError)
        refresh()
    }

    Connections {
        target: page.backend
        function onRevisionChanged() { refreshTimer.restart() }
    }
    Timer { id: refreshTimer; interval: 150; onTriggered: page.refresh() }
    // a new day moves "today" along
    Timer { interval: 60000; repeat: true; running: true; onTriggered: page.refresh() }

    Component.onCompleted: {
        refresh()
        if (openId) open(openId)
        quick.forceActiveFocus()
    }

    property Component sidebarContent: Component {
        ColumnLayout {
            spacing: 2
            SectionLabel { text: qsTr("Views") }
            Repeater {
                model: page.views
                delegate: NavItem {
                    required property var modelData
                    Layout.fillWidth: true
                    text: modelData.label
                    iconName: modelData.icon
                    selected: page.scope === modelData.key
                    count: (page.overview[modelData.key] || 0) > 0 ? String(page.overview[modelData.key]) : ""
                    onClicked: page.scope = modelData.key
                }
            }
            Item { Layout.fillHeight: true }
        }
    }

    Rectangle {
        anchors.fill: parent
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
                    text: page.scope === "today"
                        ? new Date().toLocaleDateString(Qt.locale(), "dddd, MMMM d")
                          + (page.overview.today > 0 ? " · " + qsTr("%1 to do").arg(page.overview.today) : page.habits.length > 0 ? " · " + qsTr("all done") : "")
                        : page.plural(page.habits.length, qsTr("habit"), qsTr("habits"))
                    color: Ink.bandMuted
                    elide: Text.ElideRight
                }
                Controls.ToolButton {
                    icon.name: "overflow-menu"
                    display: Controls.AbstractButton.IconOnly
                    text: qsTr("More")
                    onClicked: moreMenu.popup()
                    Controls.Menu {
                        id: moreMenu
                        Controls.MenuItem { text: qsTr("Import from OpenTodo…"); icon.name: "document-import"; onTriggered: { importDialog.kind = "opentodo"; importDialog.open() } }
                    }
                }
            }
            Controls.TextField {
                id: quick
                Layout.fillWidth: true
                leftPadding: 40
                rightPadding: 14
                topPadding: 11
                bottomPadding: 11
                color: Ink.text
                placeholderTextColor: Ink.textFaint
                placeholderText: qsTr("New habit — e.g. “Stretch”, “Read”, “Drink water”")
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
                onAccepted: page.addHabit()
            }
            Kirigami.SearchField {
                id: search
                Layout.fillWidth: true
                visible: page.scope !== "today" || page.habits.length > 6 || text !== ""
                placeholderText: qsTr("Search habits…")
                onTextChanged: page.refresh()
            }
            ListView {
                id: list
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                spacing: 2
                boundsBehavior: Flickable.StopAtBounds
                model: page.habits
                Controls.ScrollBar.vertical: Controls.ScrollBar { id: listBar }
                delegate: HabitRow {
                    required property var modelData
                    width: ListView.view.width - (listBar.size < 1 ? listBar.width + 4 : 0)
                    habit: modelData
                    tint: page.colorOf(modelData)
                    selected: modelData.id === page.currentId
                    onOpenRequested: page.open(modelData.id)
                    onCheckRequested: (date, action, value) => page.check(modelData.id, date, action, value)
                    onItemMenuRequested: itemMenu.popupFor(modelData)
                    onMenuRequested: day => dayMenu.popupFor(modelData, day)
                }
                Kirigami.PlaceholderMessage {
                    anchors.centerIn: parent
                    width: parent.width - Kirigami.Units.gridUnit * 2
                    visible: list.count === 0
                    icon.name: "view-statistics"
                    text: search.text ? qsTr("No habits match")
                        : page.scope === "archived" ? qsTr("Nothing archived")
                        : page.scope === "today" && (page.overview.all || 0) > 0 ? qsTr("Nothing scheduled today")
                        : qsTr("No habits yet")
                    explanation: search.text || page.scope === "archived" || (page.overview.all || 0) > 0 ? ""
                        : qsTr("Type a habit in the box above and press Enter. Then pick how often in its settings.")
                }
            }
        }
    }

    property alias itemMenu: itemMenu
    ItemMenu { id: itemMenu; host: page }

    // right-click on a day dot
    Controls.Menu {
        id: dayMenu
        property var h: ({})
        property var day: ({})
        function popupFor(habit, d) { h = habit; day = d; popup() }
        Controls.MenuItem {
            text: dayMenu.day.state === "done" ? qsTr("Mark not done") : qsTr("Mark done")
            icon.name: "checkmark"
            onTriggered: page.check(dayMenu.h.id, dayMenu.day.date, dayMenu.day.state === "done" ? "clear" : "set", String(dayMenu.h.target))
        }
        Controls.MenuItem {
            visible: dayMenu.h.goal !== "check"
            height: visible ? implicitHeight : 0
            text: qsTr("Set amount…")
            icon.name: "edit-entry"
            onTriggered: { amountDialog.h = dayMenu.h; amountDialog.day = dayMenu.day; amountDialog.open() }
        }
        Controls.MenuItem {
            text: dayMenu.day.state === "skipped" ? qsTr("Don't skip") : qsTr("Skip this day")
            icon.name: "media-skip-forward"
            onTriggered: page.check(dayMenu.h.id, dayMenu.day.date, dayMenu.day.state === "skipped" ? "unskip" : "skip", "")
        }
        Controls.MenuItem {
            text: qsTr("Add a note…")
            icon.name: "document-edit"
            onTriggered: { noteDialog.h = dayMenu.h; noteDialog.day = dayMenu.day; noteDialog.open() }
        }
        Controls.MenuSeparator {}
        Controls.MenuItem {
            text: qsTr("Clear")
            icon.name: "edit-clear"
            enabled: dayMenu.day.state === "done" || dayMenu.day.state === "partial" || dayMenu.day.state === "skipped"
            onTriggered: page.check(dayMenu.h.id, dayMenu.day.date, "clear", "")
        }
    }

    Kirigami.PromptDialog {
        id: amountDialog
        property var h: ({})
        property var day: ({})
        title: qsTr("%1 on %2").arg(h.title || "").arg(day.date ? new Date(day.date + "T12:00:00").toLocaleDateString(Qt.locale(), "ddd, MMM d") : "")
        standardButtons: Kirigami.Dialog.Ok | Kirigami.Dialog.Cancel
        onOpened: { amountField.text = day.value > 0 ? String(day.value) : ""; amountField.selectAll(); amountField.forceActiveFocus() }
        onAccepted: page.check(h.id, day.date, "set", amountField.text)
        RowLayout {
            Controls.TextField {
                id: amountField
                implicitWidth: Kirigami.Units.gridUnit * 8
                inputMethodHints: Qt.ImhFormattedNumbersOnly
                validator: DoubleValidator { bottom: 0 }
                onAccepted: amountDialog.accept()
            }
            Controls.Label { text: qsTr("of %1 %2").arg(amountDialog.h.target || 0).arg(amountDialog.h.unit || ""); color: Ink.textMuted }
        }
    }

    Kirigami.PromptDialog {
        id: noteDialog
        property var h: ({})
        property var day: ({})
        title: qsTr("Note for %1").arg(day.date ? new Date(day.date + "T12:00:00").toLocaleDateString(Qt.locale(), "ddd, MMM d") : "")
        standardButtons: Kirigami.Dialog.Ok | Kirigami.Dialog.Cancel
        onOpened: { noteField.text = ""; noteField.forceActiveFocus() }
        onAccepted: page.check(h.id, day.date, "note", noteField.text)
        Controls.TextField {
            id: noteField
            implicitWidth: Kirigami.Units.gridUnit * 18
            placeholderText: qsTr("How did it go?")
            onAccepted: noteDialog.accept()
        }
    }

    ImportDialog {
        id: importDialog
        backend: page.backend
        onFinished: message => applicationWindow().showPassiveNotification(message, "long")
    }
}
