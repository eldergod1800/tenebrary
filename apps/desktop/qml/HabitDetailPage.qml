// SPDX-License-Identifier: GPL-3.0-or-later
// One habit: today's check-in, streaks and stats, a history grid (click a
// day to check it off), and its settings: goal, schedule, reminders,
// dates, color, notes.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.Page {
    header: InkHeader { forPage: page; showTitle: false }
    background: Rectangle { color: Ink.surface }
    id: page
    required property var backend
    required property var window
    required property string itemId
    property var habitsPage: null
    property var h: ({})
    readonly property int weeks: 18
    readonly property color tint: habitsPage ? habitsPage.colorOf(h) : Ink.accent
    readonly property bool isCheck: h.goal === "check"
    readonly property string kind: h.schedule ? h.schedule.kind : "daily"

    title: h.title || qsTr("Habit")
    padding: 0
    Kirigami.ColumnView.fillWidth: true

    function reload() {
        const j = JSON.parse(backend.habitDetail(itemId, weeks))
        if (!j.id) return
        h = j
        if (!titleField.activeFocus) { titleField.text = h.title; titleField.cursorPosition = 0 } // or a long one shows its end
        if (!notesArea.activeFocus) notesArea.text = h.notes || ""
        if (!remindersField.activeFocus) remindersField.text = (h.reminders || []).map(Ink.time).join(", ")
        if (!startField.activeFocus) startField.text = h.start || ""
        if (!endField.activeFocus) endField.text = h.end || ""
        if (!targetField.activeFocus) targetField.text = String(h.rawTarget || "")
        if (!unitField.activeFocus) unitField.text = h.rawUnit || ""
        if (!stepField.activeFocus) stepField.text = String(h.step || "")
        if (!nField.activeFocus) nField.text = String(h.schedule.n || h.schedule.times || "")
    }
    function showHabit(id) {
        if (id === itemId) return
        saveText()
        itemId = id
        reload()
    }
    function saveNow() { saveText(); reload() }
    function patch(p) {
        if (!backend.updateHabit(itemId, JSON.stringify(p)))
            applicationWindow().showPassiveNotification(backend.lastError || qsTr("Couldn't save that."))
        reload()
    }
    function check(date, action, value) {
        if (!backend.habitCheck(itemId, date, action, value || ""))
            applicationWindow().showPassiveNotification(backend.lastError)
        reload()
    }
    // title and notes save when they lose focus, or when the pane changes
    function saveText() {
        if (backend.sectionOf(itemId) !== "habit") return   // moved elsewhere
        const p = {}
        if (titleField.text.trim() && titleField.text.trim() !== h.title) p.title = titleField.text
        if (notesArea.text.trim() !== (h.notes || "")) p.notes = notesArea.text
        if (Object.keys(p).length) backend.updateHabit(itemId, JSON.stringify(p))
    }
    function setSchedule(kind, n) {
        if (kind === "daily") patch({ schedule: { kind: "daily" } })
        else if (kind === "weekdays") patch({ schedule: { kind: "weekdays", days: (h.schedule.days && h.schedule.days.length) ? h.schedule.days : [1, 3, 5] } })
        else if (kind === "every_n_days") patch({ schedule: { kind: "every_n_days", n: n || 2 } })
        else if (kind === "per_week") patch({ schedule: { kind: "per_week", times: n || 3 } })
        else if (kind === "per_month") patch({ schedule: { kind: "per_month", times: n || 10 } })
    }
    function fmtNum(v) { return Math.round(v * 10) / 10 }
    function unitWord(n, unit) {
        if (unit === "weeks") return n === 1 ? qsTr("week") : qsTr("weeks")
        if (unit === "months") return n === 1 ? qsTr("month") : qsTr("months")
        return n === 1 ? qsTr("day") : qsTr("days")
    }

    Component.onCompleted: reload()
    Component.onDestruction: saveText()
    Connections {
        target: page.backend
        function onAboutToLock() { page.saveText() }
        function onRevisionChanged() { reloadTimer.restart() }
    }
    Timer { id: reloadTimer; interval: 250; onTriggered: page.reload() }

    actions: [
        Kirigami.Action {
            icon.name: "window-close"
            text: qsTr("Close")
            displayHint: Kirigami.DisplayHint.IconOnly
            tooltip: qsTr("Close this pane")
            onTriggered: { page.saveText(); if (page.habitsPage) Qt.callLater(page.habitsPage.open, ""); else page.Kirigami.PageStack.pop() }
        },
        Kirigami.Action {
            icon.name: page.h.archived ? "archive-extract" : "archive-insert"
            text: page.h.archived ? qsTr("Unarchive") : qsTr("Archive")
            tooltip: page.h.archived ? qsTr("Bring it back to your habits") : qsTr("Done with it for now: keeps its history, hides it from Today")
            onTriggered: page.patch({ archived: !page.h.archived })
        },
        Kirigami.Action {
            icon.name: "edit-copy"
            text: qsTr("Copy link to this habit")
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: { clip.text = "pim://habit/" + page.itemId; clip.selectAll(); clip.copy() }
        },
        Kirigami.Action {
            icon.name: "edit-delete"
            text: qsTr("Move to trash")
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: {
                page.backend.deleteItem(page.itemId)
                if (page.habitsPage) Qt.callLater(page.habitsPage.open, "")
                else page.Kirigami.PageStack.pop()
            }
        }
    ]
    TextEdit { id: clip; visible: false }

    Controls.ScrollView {
        id: scroller
        anchors.fill: parent
        contentWidth: availableWidth
        Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff

        ColumnLayout {
            width: scroller.availableWidth
            spacing: 0

            Controls.TextField {
                id: titleField
                Layout.fillWidth: true
                Layout.leftMargin: 20 - leftPadding
                Layout.rightMargin: 20
                Layout.topMargin: 4
                placeholderText: qsTr("Habit name")
                color: Ink.textStrong
                placeholderTextColor: Ink.textFaint
                font.pointSize: Ink.pt(16)
                font.weight: Font.Bold
                font.letterSpacing: -0.3
                background: null
                onEditingFinished: page.saveText()
            }
            Controls.Label {
                Layout.leftMargin: 20
                Layout.rightMargin: 20
                text: page.h.scheduleText + (page.h.archived ? " · " + qsTr("archived") : "")
                color: Ink.textFaint
            }

            // ── today ──
            Rectangle {
                Layout.fillWidth: true
                Layout.leftMargin: 20
                Layout.rightMargin: 20
                Layout.topMargin: 12
                implicitHeight: todayRow.implicitHeight + 24
                radius: Ink.radiusLarge
                color: page.h.doneToday ? Qt.alpha(page.tint, 0.14) : Ink.raised
                border.width: 1
                border.color: page.h.doneToday ? Qt.alpha(page.tint, 0.5) : Ink.line
                RowLayout {
                    id: todayRow
                    anchors.fill: parent
                    anchors.margins: 12
                    spacing: 12
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        Controls.Label {
                            text: qsTr("TODAY")
                            color: Ink.textFaint
                            font.pointSize: Ink.sizeLabel
                            font.weight: Font.DemiBold
                            font.letterSpacing: 0.6
                        }
                        Controls.Label {
                            Layout.fillWidth: true
                            text: page.h.skippedToday ? qsTr("Skipped")
                                : page.h.doneToday ? qsTr("Done") + (page.h.progressText ? " — " + page.h.progressText : "")
                                : page.h.progressText ? page.h.progressText
                                : page.h.dueToday ? qsTr("Not done yet") : qsTr("Not scheduled today")
                            color: page.h.doneToday ? Ink.textStrong : Ink.text
                            font.pointSize: Ink.sizeTitle
                            font.weight: Font.DemiBold
                            elide: Text.ElideRight
                        }
                    }
                    // count / minutes: − value +
                    InkButton {
                        visible: !page.isCheck
                        text: "−"
                        enabled: (page.h.valueToday || 0) > 0
                        opacity: enabled ? 1 : 0.4
                        onClicked: page.check("", "add", String(-(page.h.step || 1)))
                        Controls.ToolTip.text: qsTr("Take away %1").arg(page.h.step || 1)
                        Controls.ToolTip.visible: hovered
                    }
                    InkButton {
                        visible: !page.isCheck
                        text: "+" + (page.h.step || 1) + (page.h.unit ? " " + page.h.unit : "")
                        accent: true
                        onClicked: page.check("", "add", String(page.h.step || 1))
                    }
                    InkButton {
                        visible: page.isCheck
                        icon.name: "checkmark"
                        text: page.h.doneToday ? qsTr("Done") : qsTr("Mark done")
                        accent: !page.h.doneToday
                        onClicked: page.check("", "toggle", "")
                    }
                    Controls.ToolButton {
                        icon.name: "overflow-menu"
                        display: Controls.AbstractButton.IconOnly
                        text: qsTr("More")
                        onClicked: todayMenu.popup()
                        Controls.Menu {
                            id: todayMenu
                            Controls.MenuItem { visible: !page.isCheck; height: visible ? implicitHeight : 0; text: qsTr("Set today's amount…"); icon.name: "edit-entry"
                                onTriggered: { amountField.text = page.h.valueToday > 0 ? String(page.h.valueToday) : ""; amountDialog.open() } }
                            Controls.MenuItem { text: page.h.skippedToday ? qsTr("Don't skip today") : qsTr("Skip today"); icon.name: "media-skip-forward"
                                onTriggered: page.check("", page.h.skippedToday ? "unskip" : "skip", "") }
                            Controls.MenuItem { text: qsTr("Clear today"); icon.name: "edit-clear"; onTriggered: page.check("", "clear", "") }
                        }
                    }
                }
            }
            Controls.TextField {
                id: todayNote
                Layout.fillWidth: true
                Layout.leftMargin: 20
                Layout.rightMargin: 20
                Layout.topMargin: 6
                placeholderText: qsTr("Note for today (optional)")
                text: page.h.noteToday || ""
                color: Ink.textBody
                placeholderTextColor: Ink.textFaint
                background: Rectangle { radius: Ink.radiusSmall; color: todayNote.activeFocus ? Ink.field : "transparent"; border.width: 1; border.color: todayNote.activeFocus ? Ink.selectedRing : Ink.line }
                onEditingFinished: if (text.trim() !== (page.h.noteToday || "")) page.check("", "note", text)
            }

            // ── stats ──
            GridLayout {
                Layout.fillWidth: true
                Layout.leftMargin: 20
                Layout.rightMargin: 20
                Layout.topMargin: 14
                columns: width > 460 ? 4 : 2
                columnSpacing: 8
                rowSpacing: 8
                Stat {
                    label: qsTr("Streak")
                    value: (page.h.stats ? page.h.stats.current : 0) + " " + page.unitWord(page.h.stats ? page.h.stats.current : 0, page.h.stats ? page.h.stats.unit : "days")
                    accent: Ink.warning
                }
                Stat {
                    label: qsTr("Best")
                    value: (page.h.stats ? page.h.stats.best : 0) + " " + page.unitWord(page.h.stats ? page.h.stats.best : 0, page.h.stats ? page.h.stats.unit : "days")
                }
                Stat {
                    label: qsTr("Last 30 days")
                    value: Math.round((page.h.stats ? page.h.stats.rate30 : 0) * 100) + "%"
                }
                Stat {
                    label: page.h.stats && page.h.stats.periodTarget > 0 ? (page.kind === "per_week" ? qsTr("This week") : qsTr("This month")) : qsTr("Times done")
                    value: page.h.stats && page.h.stats.periodTarget > 0 ? page.h.stats.periodDone + " / " + page.h.stats.periodTarget : String(page.h.stats ? page.h.stats.total : 0)
                }
            }

            // ── history: weeks as columns, Mon–Sun as rows ──
            Controls.Label {
                Layout.leftMargin: 20
                Layout.topMargin: 16
                text: qsTr("HISTORY")
                color: Ink.textFaint
                font.pointSize: Ink.sizeLabel
                font.weight: Font.DemiBold
                font.letterSpacing: 0.6
            }
            Item {
                id: grid
                Layout.fillWidth: true
                Layout.leftMargin: 20
                Layout.rightMargin: 20
                Layout.topMargin: 6
                readonly property int gap: 3
                readonly property real cell: Math.max(10, Math.min(18, (width - 26 - gap * page.weeks) / page.weeks))
                implicitHeight: (cell + gap) * 7 + 16
                // weekday letters
                Column {
                    y: 16
                    spacing: grid.gap
                    Repeater {
                        model: 7
                        delegate: Controls.Label {
                            required property int index
                            height: grid.cell
                            width: Ink.px(22)
                            verticalAlignment: Text.AlignVCenter
                            text: index % 2 === 0 ? Qt.locale().dayName((Ink.firstDay + index) % 7, Locale.NarrowFormat) : ""
                            color: Ink.textFaint
                            font.pointSize: Ink.sizeLabel
                        }
                    }
                }
                Repeater {
                    model: page.h.history || []
                    delegate: Rectangle {
                        id: cellBox
                        required property var modelData
                        required property int index
                        readonly property int col: Math.floor(index / 7)
                        readonly property int rowN: index % 7
                        readonly property string st: modelData.state
                        x: 26 + col * (grid.cell + grid.gap)
                        y: 16 + rowN * (grid.cell + grid.gap)
                        width: grid.cell
                        height: grid.cell
                        radius: 3
                        color: st === "done" ? page.tint
                             : st === "partial" ? Qt.alpha(page.tint, 0.4)
                             : st === "skipped" ? Ink.border
                             : st === "missed" ? Qt.alpha(Ink.danger, 0.18)
                             : st === "pending" ? "transparent"
                             : st === "off" ? Ink.raised : Qt.alpha(Ink.raised, 0.35)
                        border.width: st === "pending" ? 1.5 : cellHover.hovered && st !== "out" ? 1 : 0
                        border.color: st === "pending" ? page.tint : Ink.textMuted
                        // month label above the first column of each month
                        Controls.Label {
                            visible: cellBox.rowN === 0 && (cellBox.col === 0 || new Date(cellBox.modelData.date + "T12:00:00").getDate() <= 7)
                            y: -15
                            text: new Date(cellBox.modelData.date + "T12:00:00").toLocaleDateString(Qt.locale(), "MMM")
                            color: Ink.textFaint
                            font.pointSize: Ink.sizeLabel
                        }
                        Rectangle {
                            visible: !!cellBox.modelData.note
                            anchors.right: parent.right
                            anchors.top: parent.top
                            anchors.margins: 2
                            width: 4; height: 4; radius: 2
                            color: Ink.textStrong
                        }
                        HoverHandler { id: cellHover; cursorShape: cellBox.st === "out" ? Qt.ArrowCursor : Qt.PointingHandCursor }
                        TapHandler {
                            enabled: cellBox.st !== "out"
                            onTapped: page.check(cellBox.modelData.date, page.isCheck ? "toggle" : "add", "")
                        }
                        TapHandler {
                            enabled: cellBox.st !== "out"
                            acceptedButtons: Qt.RightButton
                            onTapped: { dayMenu.day = cellBox.modelData; dayMenu.popup() }
                        }
                        Controls.ToolTip.visible: cellHover.hovered && cellBox.st !== "out"
                        Controls.ToolTip.delay: 300
                        Controls.ToolTip.text: {
                            const d = new Date(modelData.date + "T12:00:00").toLocaleDateString(Qt.locale(), "ddd, MMM d")
                            const names = { done: qsTr("done"), partial: qsTr("in progress"), skipped: qsTr("skipped"), missed: qsTr("missed"),
                                            pending: qsTr("to do"), off: qsTr("not scheduled") }
                            const v = !page.isCheck && modelData.value > 0 ? " · " + page.fmtNum(modelData.value) + (page.h.unit ? " " + page.h.unit : "") : ""
                            return d + " — " + (names[st] || "") + v + (modelData.note ? "\n" + modelData.note : "")
                        }
                    }
                }
            }

            // ── settings ──
            GridLayout {
                Layout.fillWidth: true
                Layout.leftMargin: 20
                Layout.rightMargin: 20
                Layout.topMargin: 14
                columns: width > 440 ? 2 : 1
                columnSpacing: 8
                rowSpacing: 8

                Tile {
                    label: qsTr("Goal")
                    TileCombo {
                        model: [qsTr("Yes or no"), qsTr("A number a day"), qsTr("Minutes a day")]
                        readonly property var keys: ["check", "count", "minutes"]
                        currentIndex: Math.max(0, keys.indexOf(page.h.goal))
                        onActivated: index => page.patch({ goal: keys[index] })
                    }
                }
                Tile {
                    label: qsTr("How often")
                    TileCombo {
                        model: [qsTr("Every day"), qsTr("On certain weekdays"), qsTr("Every few days"), qsTr("Times a week"), qsTr("Times a month")]
                        readonly property var keys: ["daily", "weekdays", "every_n_days", "per_week", "per_month"]
                        currentIndex: Math.max(0, keys.indexOf(page.kind))
                        onActivated: index => page.setSchedule(keys[index], 0)
                    }
                    // weekday toggles
                    Row {
                        visible: page.kind === "weekdays"
                        spacing: 3
                        Repeater {
                            model: 7
                            delegate: Controls.AbstractButton {
                                required property int index
                                readonly property int dayNo: (Ink.firstDay + index + 6) % 7 + 1   // 1 = Monday
                                readonly property bool on: page.h.schedule && (page.h.schedule.days || []).indexOf(dayNo) >= 0
                                implicitWidth: Ink.px(28)
                                implicitHeight: Ink.px(26)
                                hoverEnabled: true
                                text: Qt.locale().dayName(dayNo % 7, Locale.ShortFormat).slice(0, 2)
                                background: Rectangle { radius: 6; color: parent.on ? Qt.alpha(page.tint, 0.85) : parent.hovered ? Ink.field : "transparent"; border.width: parent.on ? 0 : 1; border.color: Ink.line }
                                contentItem: Controls.Label { text: parent.text; horizontalAlignment: Text.AlignHCenter; verticalAlignment: Text.AlignVCenter; color: parent.on ? Ink.tintInk : Ink.textMuted; font.pointSize: Ink.sizeSmall; font.weight: Font.DemiBold }
                                onClicked: {
                                    let d = (page.h.schedule.days || []).slice()
                                    d = on ? d.filter(x => x !== dayNo) : d.concat([dayNo])
                                    if (d.length === 0) { applicationWindow().showPassiveNotification(qsTr("Pick at least one day.")); return }
                                    page.patch({ schedule: { kind: "weekdays", days: d } })
                                }
                            }
                        }
                    }
                    RowLayout {
                        visible: page.kind === "every_n_days" || page.kind === "per_week" || page.kind === "per_month"
                        spacing: 6
                        Controls.Label { visible: page.kind === "every_n_days"; text: qsTr("Every"); color: Ink.textMuted }
                        SmallField {
                            id: nField
                            implicitWidth: Ink.px(52)
                            validator: IntValidator { bottom: 1; top: page.kind === "per_week" ? 7 : page.kind === "per_month" ? 31 : 365 }
                            onEditingFinished: if (acceptableInput && Number(text) !== (page.h.schedule.n || page.h.schedule.times)) page.setSchedule(page.kind, Number(text))
                        }
                        Controls.Label {
                            text: page.kind === "every_n_days" ? qsTr("days") : page.kind === "per_week" ? qsTr("days a week") : qsTr("days a month")
                            color: Ink.textMuted
                        }
                    }
                }
                Tile {
                    visible: !page.isCheck
                    label: qsTr("Daily goal")
                    RowLayout {
                        spacing: 6
                        SmallField {
                            id: targetField
                            implicitWidth: Ink.px(64)
                            validator: DoubleValidator { bottom: 0.1 }
                            onEditingFinished: if (acceptableInput && Number(text) !== page.h.rawTarget) page.patch({ target: Number(text) })
                        }
                        SmallField {
                            id: unitField
                            visible: page.h.goal === "count"
                            Layout.fillWidth: true
                            placeholderText: qsTr("unit, e.g. glasses")
                            onEditingFinished: if (text.trim() !== (page.h.rawUnit || "")) page.patch({ unit: text })
                        }
                        Controls.Label { visible: page.h.goal === "minutes"; text: qsTr("minutes"); color: Ink.textMuted }
                    }
                }
                Tile {
                    visible: !page.isCheck
                    label: qsTr("Each + adds")
                    SmallField {
                        id: stepField
                        implicitWidth: Ink.px(64)
                        validator: DoubleValidator { bottom: 0.1 }
                        onEditingFinished: if (acceptableInput && Number(text) !== page.h.step) page.patch({ step: Number(text) })
                    }
                }
                Tile {
                    label: qsTr("Remind me at")
                    SmallField {
                        id: remindersField
                        Layout.fillWidth: true
                        placeholderText: qsTr("e.g. %1, %2").arg(Ink.time("08:00")).arg(Ink.time("20:30"))
                        onEditingFinished: {
                            const times = text.split(/[,;]+|\s+(?=\d)/).map(s => s.trim()).filter(s => s).map(s => page.backend.parseTime(s))
                            if (times.indexOf("") >= 0) { applicationWindow().showPassiveNotification(qsTr("Use times like 8:00 AM or 20:30, with commas between them.")); return }
                            if (times.join(",") !== (page.h.reminders || []).join(",")) page.patch({ reminders: times })
                        }
                    }
                    Controls.Label {
                        text: qsTr("Only on days it's still to do.")
                        color: Ink.textFaint
                        font.pointSize: Ink.sizeSmall
                    }
                }
                Tile {
                    label: qsTr("Color")
                    Flow {
                        Layout.fillWidth: true
                        spacing: 6
                        Repeater {
                            model: page.habitsPage ? page.habitsPage.swatches : []
                            delegate: Rectangle {
                                required property string modelData
                                width: 20; height: 20; radius: 10
                                color: modelData
                                border.width: page.tint.toString().toLowerCase() === modelData.toLowerCase() ? 2 : 0
                                border.color: Ink.textStrong
                                TapHandler { onTapped: page.patch({ color: parent.modelData }) }
                                HoverHandler { cursorShape: Qt.PointingHandCursor }
                            }
                        }
                    }
                }
                Tile {
                    label: qsTr("Starts")
                    SmallField {
                        id: startField
                        Layout.fillWidth: true
                        placeholderText: "YYYY-MM-DD"
                        onEditingFinished: if (text.trim() !== (page.h.start || "")) page.patch({ start: text.trim() })
                    }
                }
                Tile {
                    label: qsTr("Ends")
                    SmallField {
                        id: endField
                        Layout.fillWidth: true
                        placeholderText: qsTr("never")
                        onEditingFinished: if (text.trim() !== (page.h.end || "")) page.patch({ end: text.trim() })
                    }
                }
            }

            // ── notes ──
            Controls.Label {
                Layout.leftMargin: 20
                Layout.topMargin: 16
                text: qsTr("NOTES")
                color: Ink.textFaint
                font.pointSize: Ink.sizeLabel
                font.weight: Font.DemiBold
                font.letterSpacing: 0.6
            }
            Controls.TextArea {
                id: notesArea
                Layout.fillWidth: true
                Layout.leftMargin: 20
                Layout.rightMargin: 20
                Layout.topMargin: 6
                Layout.minimumHeight: Ink.px(80)
                wrapMode: TextEdit.Wrap
                placeholderText: qsTr("Why this habit, the tiny version, what it follows…")
                color: Ink.textBody
                placeholderTextColor: Ink.textFaint
                background: Rectangle { radius: Ink.radiusSmall; color: Ink.field; border.width: 1; border.color: notesArea.activeFocus ? Ink.selectedRing : Ink.line }
                onActiveFocusChanged: if (!activeFocus) page.saveText()
            }

            // check-in notes, newest first
            ColumnLayout {
                visible: (page.h.notesLog || []).length > 0
                Layout.fillWidth: true
                Layout.leftMargin: 20
                Layout.rightMargin: 20
                Layout.topMargin: 14
                spacing: 4
                Controls.Label {
                    text: qsTr("CHECK-IN NOTES")
                    color: Ink.textFaint
                    font.pointSize: Ink.sizeLabel
                    font.weight: Font.DemiBold
                    font.letterSpacing: 0.6
                }
                Repeater {
                    model: page.h.notesLog || []
                    delegate: RowLayout {
                        required property var modelData
                        Layout.fillWidth: true
                        spacing: 10
                        Controls.Label {
                            text: new Date(modelData.date + "T12:00:00").toLocaleDateString(Qt.locale(), "MMM d")
                            color: Ink.textFaint
                            Layout.preferredWidth: Ink.px(52)
                        }
                        Controls.Label { Layout.fillWidth: true; text: modelData.note; color: Ink.textBody; wrapMode: Text.Wrap }
                    }
                }
            }
            Item { implicitHeight: Ink.px(24) }
        }
    }

    // right-click on a history day
    Controls.Menu {
        id: dayMenu
        property var day: ({})
        Controls.MenuItem {
            text: dayMenu.day.state === "done" ? qsTr("Mark not done") : qsTr("Mark done")
            icon.name: "checkmark"
            onTriggered: page.check(dayMenu.day.date, dayMenu.day.state === "done" ? "clear" : "set", String(page.h.target))
        }
        Controls.MenuItem {
            visible: !page.isCheck
            height: visible ? implicitHeight : 0
            text: qsTr("Set amount…")
            icon.name: "edit-entry"
            onTriggered: { amountDialog.date = dayMenu.day.date; amountField.text = dayMenu.day.value > 0 ? String(dayMenu.day.value) : ""; amountDialog.open() }
        }
        Controls.MenuItem {
            text: dayMenu.day.state === "skipped" ? qsTr("Don't skip") : qsTr("Skip this day")
            icon.name: "media-skip-forward"
            onTriggered: page.check(dayMenu.day.date, dayMenu.day.state === "skipped" ? "unskip" : "skip", "")
        }
        Controls.MenuItem {
            text: qsTr("Note…")
            icon.name: "document-edit"
            onTriggered: { noteDialog.date = dayMenu.day.date; noteField.text = dayMenu.day.note || ""; noteDialog.open() }
        }
        Controls.MenuSeparator {}
        Controls.MenuItem {
            text: qsTr("Clear")
            icon.name: "edit-clear"
            onTriggered: page.check(dayMenu.day.date, "clear", "")
        }
    }

    Kirigami.PromptDialog {
        id: amountDialog
        property string date: ""
        title: date ? qsTr("Amount on %1").arg(new Date(date + "T12:00:00").toLocaleDateString(Qt.locale(), "ddd, MMM d")) : qsTr("Today's amount")
        standardButtons: Kirigami.Dialog.Ok | Kirigami.Dialog.Cancel
        onOpened: { amountField.selectAll(); amountField.forceActiveFocus() }
        onClosed: date = ""
        onAccepted: page.check(date, "set", amountField.text)
        RowLayout {
            Controls.TextField {
                id: amountField
                implicitWidth: Kirigami.Units.gridUnit * 8
                validator: DoubleValidator { bottom: 0 }
                onAccepted: amountDialog.accept()
            }
            Controls.Label { text: qsTr("of %1 %2").arg(page.h.target || 0).arg(page.h.unit || ""); color: Ink.textMuted }
        }
    }

    Kirigami.PromptDialog {
        id: noteDialog
        property string date: ""
        title: date ? qsTr("Note for %1").arg(new Date(date + "T12:00:00").toLocaleDateString(Qt.locale(), "ddd, MMM d")) : ""
        standardButtons: Kirigami.Dialog.Ok | Kirigami.Dialog.Cancel
        onOpened: noteField.forceActiveFocus()
        onAccepted: page.check(date, "note", noteField.text)
        Controls.TextField {
            id: noteField
            implicitWidth: Kirigami.Units.gridUnit * 18
            placeholderText: qsTr("How did it go?")
            onAccepted: noteDialog.accept()
        }
    }

    component Stat: Rectangle {
        id: stat
        property string label
        property string value
        property color accent: Ink.textStrong
        Layout.fillWidth: true
        Layout.preferredWidth: 1
        implicitHeight: statCol.implicitHeight + 18
        radius: 11
        color: Ink.raised
        ColumnLayout {
            id: statCol
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            anchors.leftMargin: 12
            spacing: 1
            Controls.Label {
                text: stat.label.toUpperCase()
                color: Ink.textFaint
                font.pointSize: Ink.sizeLabel
                font.weight: Font.DemiBold
                font.letterSpacing: 0.6
            }
            Controls.Label {
                text: stat.value
                color: stat.accent
                font.pointSize: Ink.sizeTitle + Ink.pt(1)
                font.weight: Font.Bold
            }
        }
    }

    component SmallField: Controls.TextField {
        id: sf
        leftPadding: 6
        rightPadding: 6
        color: Ink.text
        placeholderTextColor: Ink.textFaint
        font.weight: Font.Medium
        background: Rectangle { radius: 6; color: sf.activeFocus || sf.hovered ? Ink.field : "transparent"; border.width: sf.activeFocus ? 1 : 0; border.color: Ink.selectedRing }
    }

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
            spacing: 4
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
                spacing: 4
            }
        }
    }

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
}
