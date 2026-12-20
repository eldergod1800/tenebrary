// SPDX-License-Identifier: GPL-3.0-or-later
// One task in a list: round checkbox (ring color = priority), title, and a
// line with due date, repeat, subtasks, list and tags.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Controls.ItemDelegate {
    id: row
    required property var task
    property bool selected: false
    property bool showList: true
    signal openRequested()
    signal toggleRequested()

    highlighted: selected
    onClicked: openRequested()

    readonly property color priorityColor: [Kirigami.Theme.disabledTextColor, "#3daee9", "#f67400", "#da4453"][task.priority || 0]
    readonly property color metaColor: highlighted ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.disabledTextColor
    readonly property color dueColor: highlighted ? Kirigami.Theme.highlightedTextColor : task.overdue ? Kirigami.Theme.negativeTextColor
        : task.dueToday ? Kirigami.Theme.positiveTextColor : Kirigami.Theme.disabledTextColor

    contentItem: RowLayout {
        spacing: Kirigami.Units.largeSpacing
        // the checkbox
        Rectangle {
            id: box
            Layout.alignment: Qt.AlignTop
            Layout.topMargin: 2
            implicitWidth: Kirigami.Units.iconSizes.small + 2
            implicitHeight: implicitWidth
            radius: width / 2
            color: row.task.done ? row.priorityColor : (hover.hovered ? Qt.alpha(row.priorityColor, 0.15) : "transparent")
            border.width: 2
            border.color: row.priorityColor
            Kirigami.Icon {
                anchors.centerIn: parent
                visible: row.task.done || hover.hovered
                source: row.task.status === "wontdo" ? "dialog-cancel" : "checkmark"
                implicitWidth: parent.width - 6
                implicitHeight: implicitWidth
                color: row.task.done ? Kirigami.Theme.backgroundColor : row.priorityColor
            }
            HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: row.toggleRequested() }
            Controls.ToolTip.text: row.task.done ? qsTr("Mark not done") : qsTr("Complete")
            Controls.ToolTip.visible: hover.hovered
            Controls.ToolTip.delay: 800
        }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 2
            Controls.Label {
                Layout.fillWidth: true
                text: row.task.title || qsTr("Untitled")
                elide: Text.ElideRight
                font.strikeout: row.task.done
                opacity: row.task.done ? 0.6 : 1
            }
            Flow {
                Layout.fillWidth: true
                spacing: Kirigami.Units.largeSpacing
                visible: children.length > 0
                Meta { visible: !!row.task.dueText; icon: "view-calendar-day"; text: row.task.dueText; tint: row.dueColor }
                Meta { visible: !!row.task.repeat; icon: "media-playlist-repeat"; text: row.task.repeat }
                Meta { visible: row.task.subtasks > 0; icon: "view-task-child"; text: row.task.subtasksDone + "/" + row.task.subtasks }
                Meta { visible: row.task.reminders && row.task.reminders.length > 0; icon: "notifications"; text: "" }
                Meta { visible: row.showList && !!row.task.list; icon: "view-list-details"; text: row.task.list }
                Repeater {
                    model: row.task.tags || []
                    delegate: Meta { required property string modelData; icon: ""; text: "#" + modelData }
                }
            }
        }
    }

    component Meta: RowLayout {
        property string icon
        property alias text: lbl.text
        property color tint: row.metaColor
        spacing: 2
        Kirigami.Icon {
            visible: parent.icon !== ""
            source: parent.icon
            implicitWidth: Kirigami.Units.iconSizes.small - 2
            implicitHeight: implicitWidth
            color: parent.tint
        }
        Controls.Label { id: lbl; visible: text !== ""; font: Kirigami.Theme.smallFont; color: parent.tint }
    }
}
