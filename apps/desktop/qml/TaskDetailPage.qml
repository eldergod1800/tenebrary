// SPDX-License-Identifier: GPL-3.0-or-later
// One task: done / won't do, due, repeat, reminders, priority, list, tags,
// subtasks, and its title + notes in the rich editor.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.Page {
    // Ink: own header row and background
    header: InkHeader { page: page; showTitle: false }
    background: Rectangle { color: Ink.surface }
    id: page
    required property var backend
    required property var window
    required property string itemId
    property var tasksPage: null
    property var t: ({})

    title: editor.title || qsTr("Task")
    padding: 0
    Kirigami.ColumnView.fillWidth: true

    function reload() {
        t = JSON.parse(backend.taskDetail(itemId))
        dueField.text = dayText
        timeField.text = timeText
        repeatField.text = t.repeat || ""
        tagsField.text = (t.tags || []).map(x => "#" + x).join(" ")
    }
    // Show another task (a subtask, or the parent) in this same pane.
    // Switching in place: tearing the page down and rebuilding it from
    // inside its own handlers crashed Qt's layouts.
    function showTask(id) {
        if (id === itemId) return
        editor.save()
        itemId = id
        reload()
    }
    function openTask(id) {
        if (tasksPage) tasksPage.currentId = id
        showTask(id)
    }
    function saveNow() { editor.save() }
    function patch(p) {
        editor.save()
        if (backend.updateTask(itemId, JSON.stringify(p))) reload()
    }
    readonly property alias duePicker: duePicker
    function pickDue() {
        const day = text => JSON.parse(backend.parseDue(text)).date
        duePicker.selected = t.due ? t.due.date : ""
        duePicker.shortcuts = [
            { label: qsTr("Today"), date: day("today") }, { label: qsTr("Tomorrow"), date: day("tomorrow") },
            { label: qsTr("Next week"), date: day("next week") }, { label: qsTr("In a month"), date: day("in 1 month") }
        ]
        duePicker.open()
    }
    // "Today 5:00 PM" shows as a day and a time, each in its own field.
    readonly property string timeText: (/ (\d{1,2}:\d\d [AP]M)$/i.exec(t.dueText || "") || ["", ""])[1]
    readonly property string dayText: (t.dueText || "").slice(0, (t.dueText || "").length - (timeText ? timeText.length + 1 : 0))
    readonly property alias timePicker: timePicker
    // "HH:MM" or null. Without a day yet: today, or tomorrow if that's past.
    function setDueTime(time) {
        if (!t.due && !time) return
        let date = t.due ? t.due.date : ""
        if (!date) {
            const now = new Date()
            const past = time <= String(now.getHours()).padStart(2, "0") + ":" + String(now.getMinutes()).padStart(2, "0")
            date = JSON.parse(backend.parseDue(past ? "tomorrow" : "today")).date
        }
        patch({ due: { date: date, time: time } })
    }
    // Another day; a time that was set stays.
    function setDueDay(date) {
        patch({ due: { date: date, time: t.due ? t.due.time : null } })
    }
    Component.onCompleted: reload()
    Connections {
        target: page.backend
        function onRevisionChanged() { reloadTimer.restart() }
    }
    Timer { id: reloadTimer; interval: 250; onTriggered: { if (!dueField.activeFocus && !timeField.activeFocus && !repeatField.activeFocus && !tagsField.activeFocus) page.reload() } }

    actions: [
        Kirigami.Action {
            icon.name: "window-close"
            text: qsTr("Close")
            displayHint: Kirigami.DisplayHint.IconOnly
            tooltip: qsTr("Close this pane")
            onTriggered: { editor.save(); if (page.tasksPage) Qt.callLater(page.tasksPage.open, ""); else page.Kirigami.PageStack.pop() }
        },
        Kirigami.Action {
            icon.name: "checkmark"
            text: page.t.done ? qsTr("Mark not done") : qsTr("Complete")
            onTriggered: {
                editor.save()
                const msg = page.backend.setTaskDone(page.itemId, !page.t.done)
                if (msg) applicationWindow().showPassiveNotification(msg)
                page.reload()
            }
        },
        Kirigami.Action {
            icon.name: "edit-undo"
            text: qsTr("Undo today's tick")
            visible: !!page.t.tickedToday
            onTriggered: {
                editor.save()
                page.backend.setTaskDone(page.itemId, false)
                page.reload()
            }
        },
        Kirigami.Action {
            icon.name: "dialog-cancel"
            text: qsTr("Won't do")
            displayHint: Kirigami.DisplayHint.AlwaysHide
            enabled: page.t.status === "open"
            onTriggered: page.patch({ status: "wontdo" })
        },
        Kirigami.Action {
            icon.name: "edit-copy"
            text: qsTr("Copy link to this task")
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: { clip.text = "pim://task/" + page.itemId; clip.selectAll(); clip.copy() }
        },
        Kirigami.Action {
            icon.name: "edit-delete"
            text: qsTr("Move to trash")
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: {
                editor.save()
                page.backend.deleteItem(page.itemId)
                page.Kirigami.PageStack.pop()
            }
        }
    ]
    TextEdit { id: clip; visible: false }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        Controls.ToolButton {
            visible: !!page.t.parentId
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.topMargin: Kirigami.Units.smallSpacing
            icon.name: "go-up"
            text: qsTr("Subtask of “%1”").arg(page.t.parentTitle || "")
            flat: true
            onClicked: page.openTask(page.t.parentId)
        }
        Controls.TextField {
            id: titleField
            Layout.fillWidth: true
            Layout.leftMargin: 20 - leftPadding
            Layout.rightMargin: 20
            Layout.topMargin: 4
            placeholderText: qsTr("What needs doing?")
            color: page.t.done ? Ink.textFaint : Ink.textStrong
            placeholderTextColor: Ink.textFaint
            font.pointSize: 16
            font.weight: Font.Bold
            font.letterSpacing: -0.3
            font.strikeout: !!page.t.done
            background: null
            text: editor.title
            onTextEdited: editor.title = text
            Keys.onReturnPressed: editor.textArea.forceActiveFocus()
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.leftMargin: 20
            Layout.rightMargin: 20
            Layout.topMargin: 6
            visible: page.t.status === "done" || page.t.status === "wontdo"
            type: Kirigami.MessageType.Positive
            text: page.t.status === "wontdo" ? qsTr("Marked won't do.") : qsTr("Completed.")
            actions: Kirigami.Action { text: qsTr("Reopen"); onTriggered: page.patch({ status: "open" }) }
        }

        // the task's settings as tiles (two per row when there is room)
        GridLayout {
            Layout.fillWidth: true
            Layout.leftMargin: 20
            Layout.rightMargin: 20
            Layout.topMargin: 10
            Layout.bottomMargin: 4
            columns: width > 440 ? 2 : 1
            columnSpacing: 8
            rowSpacing: 8

            // Due: type it ("fri 5pm", "dec 29") or use a shortcut.
            Tile {
                label: qsTr("Due")
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 0
                    Controls.TextField {
                        id: dueField
                        Layout.fillWidth: true
                        leftPadding: 0
                        background: null
                        color: page.t.overdue ? Ink.danger : Ink.text
                        placeholderTextColor: Ink.textFaint
                        font.weight: Font.Medium
                        placeholderText: qsTr("e.g. fri 5pm")
                        onEditingFinished: {
                            if (text.trim() === page.dayText) return
                            if (text.trim() === "") { page.patch({ due: null }); return }
                            const d = JSON.parse(page.backend.parseDue(text))
                            if (d) page.patch({ due: { date: d.date, time: d.time || (page.t.due ? page.t.due.time : null) } })
                            else { applicationWindow().showPassiveNotification(qsTr("Couldn't read that date. Try “tomorrow”, “fri 5pm” or “12/29”.")); text = page.dayText }
                        }
                    }
                    TileButton {
                        icon.name: "view-calendar-day"
                        text: qsTr("Pick a date")
                        onClicked: duePicker.visible ? duePicker.close() : page.pickDue()
                        DatePickerPopup {
                            id: duePicker
                            y: parent.height + 6
                            x: parent.width - width
                            onPicked: date => page.setDueDay(date)
                            onCleared: page.patch({ due: null })
                        }
                    }
                }
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 0
                    Controls.TextField {
                        id: timeField
                        Layout.fillWidth: true
                        leftPadding: 0
                        background: null
                        color: page.t.overdue ? Ink.danger : Ink.text
                        placeholderTextColor: Ink.textFaint
                        font.weight: Font.Medium
                        placeholderText: qsTr("Add a time")
                        Accessible.name: qsTr("Time")
                        onEditingFinished: {
                            if (text.trim() === page.timeText) return
                            if (text.trim() === "") { page.setDueTime(null); return }
                            const d = JSON.parse(page.backend.parseDue(text))
                            if (d && d.time) page.setDueTime(d.time)
                            else { applicationWindow().showPassiveNotification(qsTr("Couldn't read that time. Try “5pm”, “5:30pm” or “17:30”.")); text = page.timeText }
                        }
                    }
                    TileButton {
                        icon.name: "clock"
                        text: qsTr("Pick a time")
                        onClicked: {
                            if (timePicker.visible) { timePicker.close(); return }
                            timePicker.selected = page.t.due && page.t.due.time ? page.t.due.time : ""
                            timePicker.open()
                        }
                        TimePickerPopup {
                            id: timePicker
                            y: parent.height + 6
                            x: parent.width - width
                            onPicked: time => page.setDueTime(time)
                            onCleared: page.setDueTime(null)
                        }
                    }
                }
            }

            Tile {
                label: qsTr("Repeat")
                TileCombo {
                    id: repeatPreset
                    property bool customRepeat: false
                    model: [qsTr("Doesn't repeat"), qsTr("Daily"), qsTr("Weekdays"), qsTr("Weekly"), qsTr("Monthly"), qsTr("Yearly"), qsTr("Custom…")]
                    readonly property var phrases: ["", "daily", "every weekday", "weekly", "monthly", "yearly", ""]
                    currentIndex: !page.t.repeat ? 0 : Math.max(0, ["", "every day", "every weekday", "every week", "every month", "every year"].indexOf(page.t.repeat.replace(" after completion", ""))) || 6
                    onActivated: index => {
                        if (index === 0) page.patch({ repeat: null })
                        else if (index === 6) { customRepeat = true; repeatField.forceActiveFocus() }
                        else {
                            const r = JSON.parse(page.backend.parseRepeat(phrases[index]))
                            if (r) {
                                r.rule.from_completion = fromDone.checked
                                const p = { repeat: r.rule }
                                if (!page.t.due) p.due = JSON.parse(page.backend.parseDue("today"))
                                page.patch(p)
                            }
                        }
                    }
                }
                Controls.TextField {
                    id: repeatField
                    visible: repeatPreset.currentIndex === 6 || repeatPreset.customRepeat
                    Layout.fillWidth: true
                    color: Ink.text
                    placeholderTextColor: Ink.textFaint
                    placeholderText: qsTr("e.g. every 2nd tuesday")
                    onEditingFinished: {
                        if (text.trim() === (page.t.repeat || "")) return
                        if (text.trim() === "") { page.patch({ repeat: null }); return }
                        const r = JSON.parse(page.backend.parseRepeat(/^(every|daily|weekly|monthly|yearly)/i.test(text.trim()) ? text : "every " + text))
                        if (r) {
                            r.rule.from_completion = fromDone.checked
                            const p = { repeat: r.rule }
                            if (!page.t.due) p.due = JSON.parse(page.backend.parseDue("today"))
                            page.patch(p)
                        } else {
                            applicationWindow().showPassiveNotification(qsTr("Couldn't read that. Try “every 3 days”, “every monday and thursday” or “monthly”."))
                            text = page.t.repeat || ""
                        }
                    }
                }
                Controls.CheckBox {
                    id: fromDone
                    text: qsTr("From when I complete it")
                    visible: !!page.t.repeatRule
                    font.pointSize: Ink.sizeSmall
                    checked: !!(page.t.repeatRule && page.t.repeatRule.from_completion)
                    onToggled: {
                        const r = Object.assign({}, page.t.repeatRule)
                        r.from_completion = checked
                        page.patch({ repeat: r })
                    }
                    Controls.ToolTip.text: qsTr("Count the next date from the day you complete it, not from the due date.")
                    Controls.ToolTip.visible: hovered
                }
            }

            Tile {
                label: qsTr("Priority")
                Flow {
                    Layout.fillWidth: true
                    spacing: 4
                    Repeater {
                        model: [{ n: 0, label: qsTr("None") }, { n: 1, label: qsTr("Low") }, { n: 2, label: qsTr("Medium") }, { n: 3, label: qsTr("High") }]
                        delegate: Controls.AbstractButton {
                            id: prio
                            required property var modelData
                            readonly property bool on: (page.t.priority || 0) === modelData.n
                            text: modelData.label
                            hoverEnabled: true
                            implicitWidth: prioRow.implicitWidth + 14
                            implicitHeight: 26
                            onClicked: page.patch({ priority: modelData.n })
                            Accessible.checked: on
                            background: Rectangle {
                                radius: 7
                                color: prio.on ? Qt.alpha(Ink.priority[prio.modelData.n], 0.22) : prio.hovered ? Ink.field : "transparent"
                                border.width: prio.on ? 1 : 0
                                border.color: Qt.alpha(Ink.priority[prio.modelData.n], 0.6)
                            }
                            contentItem: Item {
                                implicitWidth: prioRow.implicitWidth
                                RowLayout {
                                    id: prioRow
                                    anchors.centerIn: parent
                                    spacing: 5
                                    Rectangle { implicitWidth: 8; implicitHeight: 8; radius: 4; color: Ink.priority[prio.modelData.n] }
                                    Controls.Label {
                                        text: prio.text
                                        font.pointSize: Ink.sizeSmall
                                        color: prio.on ? Ink.textStrong : Ink.textMuted
                                        font.weight: prio.on ? Font.DemiBold : Font.Normal
                                    }
                                }
                            }
                        }
                    }
                }
            }

            Tile {
                label: qsTr("List")
                TileCombo {
                    property var names: [""].concat(page.tasksPage ? page.tasksPage.overview.lists.map(l => l.name) : [])
                    model: names.map(n => n || qsTr("Inbox"))
                    currentIndex: Math.max(0, names.indexOf(page.t.list || ""))
                    onActivated: index => page.patch({ list: names[index] })
                }
            }

            Tile {
                label: qsTr("Remind me")
                TileCombo {
                    readonly property var minutes: [null, 0, 5, 15, 30, 60, 120, 1440, 2880]
                    model: [qsTr("No reminder"), qsTr("At due time"), qsTr("5 minutes before"), qsTr("15 minutes before"), qsTr("30 minutes before"),
                            qsTr("1 hour before"), qsTr("2 hours before"), qsTr("1 day before"), qsTr("2 days before")]
                    enabled: !!page.t.due
                    currentIndex: page.t.reminders && page.t.reminders.length ? Math.max(0, minutes.indexOf(page.t.reminders[0])) : 0
                    onActivated: index => page.patch({ reminders: index === 0 ? [] : [minutes[index]] })
                    Controls.ToolTip.text: page.t.due ? qsTr("All-day tasks remind at 9:00 AM.") : qsTr("Give the task a due date first.")
                    Controls.ToolTip.visible: hovered
                }
            }

            Tile {
                label: qsTr("Tags")
                Controls.TextField {
                    id: tagsField
                    Layout.fillWidth: true
                    leftPadding: 0
                    background: null
                    color: Ink.accentSoft
                    placeholderTextColor: Ink.textFaint
                    placeholderText: qsTr("#home #errands")
                    onEditingFinished: {
                        const tags = text.split(/[\s,]+/).map(x => x.replace(/^#/, "")).filter(x => x.length)
                        if (tags.join(" ") !== (page.t.tags || []).join(" ")) page.patch({ tags: tags })
                    }
                }
            }
        }

        // Subtasks: outside the FormLayout (a Repeater filling in inside
        // Kirigami's FormLayout crashed Qt's layout code)
        readonly property var subs: page.t.subtaskItems || []
        SectionLabel {
            Layout.leftMargin: 20
            text: qsTr("Subtasks")
            count: parent.subs.length ? "· " + qsTr("%1 of %2").arg(parent.subs.filter(x => x.done).length).arg(parent.subs.length) : ""
        }
        Rectangle {   // progress
            visible: parent.subs.length > 0
            Layout.fillWidth: true
            Layout.leftMargin: 20
            Layout.rightMargin: 20
            Layout.bottomMargin: 4
            implicitHeight: 4
            radius: 2
            color: Ink.line
            Rectangle {
                height: parent.height
                radius: 2
                color: Ink.accent
                width: parent.width * (parent.parent.subs.length ? parent.parent.subs.filter(x => x.done).length / parent.parent.subs.length : 0)
            }
        }
        ColumnLayout {
            Layout.fillWidth: true
            Layout.leftMargin: 20
            Layout.rightMargin: 14
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            spacing: 0
            Repeater {
                model: page.t.subtaskItems || []
                delegate: RowLayout {
                    required property var modelData
                    Controls.CheckBox {
                        checked: modelData.done
                        onToggled: { page.backend.setTaskDone(modelData.id, checked); page.reload() }
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        Controls.Label {
                            Layout.fillWidth: true
                            text: modelData.title + (modelData.subtasks > 0 ? "   " + modelData.subtasksDone + "/" + modelData.subtasks : "")
                            font.strikeout: modelData.done
                            font.underline: subHover.hovered
                            color: modelData.done ? Ink.textFaint : Ink.text
                            elide: Text.ElideRight
                        }
                        Controls.Label {   // first line of its notes
                            Layout.fillWidth: true
                            visible: text !== ""
                            text: modelData.noteLine || ""
                            textFormat: Text.PlainText
                            color: Ink.textFaint
                            font.pointSize: Ink.sizeSmall
                            elide: Text.ElideRight
                            maximumLineCount: 1
                        }
                        HoverHandler { id: subHover; cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: page.openTask(modelData.id) }
                        Controls.ToolTip.text: qsTr("Open this subtask: its own notes, subtasks, date and more")
                        Controls.ToolTip.visible: subHover.hovered
                        Controls.ToolTip.delay: 700
                    }
                    Controls.ToolButton {
                        icon.name: "go-next"
                        display: Controls.AbstractButton.IconOnly
                        text: qsTr("Open subtask")
                        onClicked: page.openTask(modelData.id)
                    }
                    Controls.ToolButton {
                        icon.name: "window-close"
                        icon.color: Ink.textFaint
                        icon.width: 14
                        icon.height: 14
                        display: Controls.AbstractButton.IconOnly
                        text: qsTr("Remove subtask")
                        onClicked: { page.backend.deleteItem(modelData.id); page.reload() }
                    }
                }
            }
            Controls.TextField {
                id: subField
                Layout.preferredWidth: Kirigami.Units.gridUnit * 14
                placeholderText: qsTr("Add a subtask and press Enter")
                onAccepted: {
                    if (page.backend.addSubtask(page.itemId, text)) { text = ""; page.reload() }
                }
            }
        }

        Rectangle { Layout.fillWidth: true; Layout.topMargin: 6; implicitHeight: 1; color: Ink.line }
        SectionLabel {
            Layout.leftMargin: 20
            Layout.topMargin: 10
            text: qsTr("Notes")
        }

        // Title + notes
        RichEditor {
            id: editor
            Layout.fillWidth: true
            Layout.fillHeight: true
            backend: page.backend
            window: page.window
            itemId: page.itemId
            Layout.minimumHeight: Kirigami.Units.gridUnit * 8
            onSaved: page.reload()
        }
    }

    // A setting tile: small uppercase label over its value.
    component Tile: Rectangle {
        id: tile
        property string label
        default property alias body: tileBody.data
        Layout.fillWidth: true
        Layout.preferredWidth: 1
        Layout.alignment: Qt.AlignTop
        implicitHeight: tileCol.implicitHeight + 16
        radius: 11
        color: Ink.raised
        ColumnLayout {
            id: tileCol
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.leftMargin: 12
            anchors.rightMargin: 8
            anchors.topMargin: 9
            spacing: 2
            Controls.Label {
                text: tile.label.toUpperCase()
                color: Ink.textFaint
                font.pointSize: Ink.sizeLabel
                font.weight: Font.DemiBold
                font.letterSpacing: 0.6
            }
            ColumnLayout {
                id: tileBody
                Layout.fillWidth: true
                spacing: 2
            }
        }
    }
    // A plain dropdown inside a tile: just the value and a small arrow.
    component TileCombo: Controls.ComboBox {
        id: combo
        Layout.fillWidth: true
        flat: true
        hoverEnabled: true
        leftPadding: 0
        background: Rectangle { radius: 6; color: combo.hovered || combo.down ? Ink.field : "transparent" }
        // (a read-only TextInput: the KDE style asks its content for text positions)
        contentItem: TextInput {
            text: combo.displayText
            readOnly: true
            enabled: false
            color: combo.enabled ? Ink.text : Ink.textFaint
            font.family: Ink.fontFamily
            font.weight: Font.Medium
            clip: true
            verticalAlignment: TextInput.AlignVCenter
            rightPadding: 18
        }
        indicator: Kirigami.Icon {
            x: combo.width - width - 4
            anchors.verticalCenter: parent.verticalCenter
            source: "arrow-down"
            isMask: true
            color: Ink.textFaint
            implicitWidth: 12
            implicitHeight: 12
        }
    }
    component TileButton: Controls.ToolButton {
        display: Controls.AbstractButton.IconOnly
        flat: true
        icon.color: Ink.textMuted
        icon.width: 15
        icon.height: 15
        implicitWidth: 26
        implicitHeight: 26
        padding: 0
        Controls.ToolTip.text: text
        Controls.ToolTip.visible: hovered
    }
}
