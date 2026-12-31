// SPDX-License-Identifier: GPL-3.0-or-later
// One habit in the list: color dot, name, a line with schedule / progress /
// streak, and the last 7 days as dots (today on the right). Click a day to
// check it off (count habits: add one step); right-click for skip, clear,
// amount and note.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Controls.ItemDelegate {
    id: row
    required property var habit
    property bool selected: false
    property color tint: Ink.accent
    signal openRequested()
    // action: toggle | add | skip | unskip | clear | set | note
    signal checkRequested(string date, string action, string value)
    signal menuRequested(var day)     // right-click on a day
    signal itemMenuRequested()        // right-click anywhere else

    highlighted: selected
    hoverEnabled: true
    onClicked: openRequested()
    leftPadding: 12
    rightPadding: 10
    topPadding: 9
    bottomPadding: 9

    background: Rectangle {
        radius: Ink.radiusLarge
        color: row.selected ? Ink.selected : row.hovered ? Qt.alpha(Ink.hover, 0.8) : "transparent"
        border.width: row.selected ? 1 : 0
        border.color: Ink.selectedRing
    }

    readonly property string streakText: {
        const n = habit.streak || 0
        if (n === 0) return ""
        const u = habit.streakUnit === "weeks" ? (n === 1 ? qsTr("week") : qsTr("weeks"))
                : habit.streakUnit === "months" ? (n === 1 ? qsTr("month") : qsTr("months"))
                : (n === 1 ? qsTr("day") : qsTr("days"))
        return n + " " + u
    }

    TapHandler {
        acceptedButtons: Qt.RightButton
        // the days have a menu of their own
        onTapped: point => { if (!dots.contains(dots.mapFromItem(row, point.position))) row.itemMenuRequested() }
    }

    // how far the days stick out of the row; 0 = they fit
    readonly property real overhang: Math.max(0, dots.x + dots.width - contentItem.width)

    contentItem: RowLayout {
        spacing: 12
        Rectangle {
            Layout.alignment: Qt.AlignVCenter
            implicitWidth: 10
            implicitHeight: 10
            radius: 4
            color: row.tint
            opacity: row.habit.archived ? 0.4 : 1
        }
        ColumnLayout {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.preferredWidth: 0
            spacing: 2
            Controls.Label {
                Layout.fillWidth: true
                text: row.habit.title || qsTr("Untitled")
                elide: Text.ElideRight
                color: row.habit.doneToday || row.habit.offToday ? Ink.textMuted : Ink.text
                font.weight: Font.Medium
            }
            // wraps when it is too long, so the days stay lined up under each other
            Flow {
                Layout.fillWidth: true
                spacing: 10
                Meta { icon: "media-playlist-repeat"; text: row.habit.scheduleText }
                Meta { visible: !!row.habit.offToday; icon: "view-calendar-day"; text: row.habit.nextText ? qsTr("next: %1").arg(row.habit.nextText) : qsTr("not today") }
                Meta { visible: !!row.habit.progressText; icon: "office-chart-bar"; text: row.habit.progressText; tint: row.habit.doneToday ? Ink.success : Ink.textFaint }
                Meta { visible: row.streakText !== ""; icon: "games-highscores"; text: row.streakText; tint: Ink.warning }
                Meta { visible: (row.habit.reminders || []).length > 0; icon: "notifications"; text: "" }
            }
        }
        // last 7 days
        Row {
            id: dots
            Layout.alignment: Qt.AlignVCenter
            spacing: 4
            Repeater {
                model: row.habit.week || []
                delegate: DayDot {
                    required property var modelData
                    required property int index
                    day: modelData
                    isToday: index === 6
                }
            }
        }
    }

    component DayDot: Column {
        id: dot
        property var day
        property bool isToday: false
        spacing: 2
        readonly property string st: day.state
        Controls.Label {
            anchors.horizontalCenter: parent.horizontalCenter
            text: new Date(dot.day.date + "T12:00:00").toLocaleDateString(Qt.locale(), "ddd").slice(0, 2)
            color: dot.isToday ? Ink.accentSoft : Ink.textFaint
            font.pointSize: Ink.sizeLabel
            font.weight: dot.isToday ? Font.DemiBold : Font.Normal
        }
        Rectangle {
            id: circle
            implicitWidth: Ink.px(22)
            implicitHeight: Ink.px(22)
            radius: 11
            color: dot.st === "done" ? row.tint
                 : dot.st === "partial" ? Qt.alpha(row.tint, 0.35)
                 : dot.st === "skipped" ? Ink.raised
                 : dotHover.hovered && dot.st !== "out" ? Qt.alpha(row.tint, 0.15) : "transparent"
            border.width: dot.st === "done" || dot.st === "out" ? 0 : dot.st === "off" ? 1 : 2
            border.color: dot.st === "pending" || dot.st === "partial" ? row.tint
                        : dot.st === "missed" ? Qt.alpha(Ink.danger, 0.55)
                        : Ink.line
            opacity: dot.st === "out" ? 0.25 : 1
            Kirigami.Icon {
                anchors.centerIn: parent
                visible: dot.st === "done" || dot.st === "skipped"
                source: dot.st === "done" ? "checkmark" : "media-skip-forward"
                implicitWidth: 13
                implicitHeight: 13
                isMask: true
                color: dot.st === "done" ? Ink.tintInk : Ink.textFaint
            }
            Rectangle {
                // "out" days (future / before start) get a tiny dot
                visible: dot.st === "out"
                anchors.centerIn: parent
                width: 4; height: 4; radius: 2
                color: Ink.textFaint
            }
            HoverHandler { id: dotHover; cursorShape: dot.st === "out" ? Qt.ArrowCursor : Qt.PointingHandCursor }
            TapHandler {
                enabled: dot.st !== "out"
                acceptedButtons: Qt.LeftButton
                onTapped: row.checkRequested(dot.day.date, row.habit.goal === "check" ? "toggle" : "add", "")
            }
            TapHandler {
                enabled: dot.st !== "out"
                acceptedButtons: Qt.RightButton
                onTapped: row.menuRequested(dot.day)
            }
            Controls.ToolTip.text: {
                const d = new Date(dot.day.date + "T12:00:00").toLocaleDateString(Qt.locale(), "ddd, MMM d")
                const names = { done: qsTr("done"), partial: qsTr("in progress"), skipped: qsTr("skipped"), missed: qsTr("missed"),
                                pending: qsTr("to do"), off: qsTr("not scheduled") }
                const v = row.habit.goal !== "check" && dot.day.value > 0 ? " · " + dot.day.value + (row.habit.unit ? " " + row.habit.unit : "") : ""
                return d + " — " + (names[dot.st] || "") + v
            }
            Controls.ToolTip.visible: dotHover.hovered && dot.st !== "out"
            Controls.ToolTip.delay: 500
        }
    }

    component Meta: RowLayout {
        property string icon
        property alias text: lbl.text
        property color tint: Ink.textFaint
        spacing: 3
        Kirigami.Icon {
            visible: parent.icon !== ""
            source: parent.icon
            implicitWidth: 13
            implicitHeight: implicitWidth
            isMask: true
            color: parent.tint
        }
        Controls.Label { id: lbl; visible: text !== ""; font.pointSize: Ink.sizeSmall; color: parent.tint }
    }
}
