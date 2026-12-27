// SPDX-License-Identifier: GPL-3.0-or-later
// One task in a list: arrow to fold its subtasks, round checkbox (ring color
// = priority), title, the first line of its notes, and a line with due date,
// repeat, list and tags. Subtasks are rows of their own, indented by depth.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Controls.ItemDelegate {
    id: row
    required property var task
    property bool selected: false
    property bool showList: true
    property int depth: 0
    readonly property bool hasSubtasks: (task.subtasks || 0) > 0
    signal openRequested()
    signal toggleRequested()
    signal collapseRequested()

    property color listColor: Ink.textFaint
    highlighted: selected
    hoverEnabled: true
    onClicked: openRequested()
    leftPadding: 4 + depth * 28
    rightPadding: 12
    topPadding: 10
    bottomPadding: 10

    readonly property color priorityColor: Ink.priority[task.priority || 0]
    readonly property color metaColor: Ink.textFaint
    readonly property color dueColor: task.done ? Ink.textFaint : task.overdue ? Ink.danger : task.dueToday ? Ink.accent : Ink.textFaint

    background: Rectangle {
        radius: Ink.radiusLarge
        color: row.selected ? Ink.selected : row.hovered ? Qt.alpha(Ink.hover, 0.8) : "transparent"
        border.width: row.selected ? 1 : 0
        border.color: Ink.selectedRing
    }

    contentItem: RowLayout {
        spacing: 12
        // the arrow (its space stays, so checkboxes line up)
        Item {
            Layout.alignment: Qt.AlignTop
            Layout.rightMargin: -8
            implicitWidth: Ink.px(20)
            implicitHeight: Ink.px(23)
            Controls.AbstractButton {
                id: arrow
                anchors.fill: parent
                visible: row.hasSubtasks
                hoverEnabled: true
                text: row.task.collapsed ? qsTr("Show subtasks") : qsTr("Hide subtasks")
                Accessible.name: text
                onClicked: row.collapseRequested()
                contentItem: Item {
                    Kirigami.Icon {
                        anchors.centerIn: parent
                        source: row.task.collapsed ? "go-next-symbolic" : "go-down-symbolic"
                        implicitWidth: 14
                        implicitHeight: 14
                        isMask: true
                        color: arrow.hovered ? Ink.text : Ink.textFaint
                    }
                }
                HoverHandler { cursorShape: Qt.PointingHandCursor }
                Controls.ToolTip.text: text
                Controls.ToolTip.visible: hovered
                Controls.ToolTip.delay: 800
            }
        }
        // the checkbox
        Rectangle {
            id: box
            Layout.alignment: Qt.AlignTop
            Layout.topMargin: 2
            implicitWidth: Ink.px(19)
            implicitHeight: implicitWidth
            radius: width / 2
            color: row.task.done ? row.priorityColor : (hover.hovered ? Qt.alpha(row.priorityColor, 0.15) : "transparent")
            border.width: 2
            border.color: row.priorityColor
            Kirigami.Icon {
                anchors.centerIn: parent
                visible: row.task.done || hover.hovered
                source: row.task.status === "wontdo" ? "dialog-cancel" : "checkmark"
                implicitWidth: parent.width - 7
                implicitHeight: implicitWidth
                isMask: true
                color: row.task.done ? Ink.app : row.priorityColor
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
                color: row.task.done ? Ink.textFaint : Ink.text
                font.weight: Font.Medium
                font.strikeout: row.task.done
            }
            Controls.Label {
                Layout.fillWidth: true
                visible: text !== ""
                text: row.task.noteLine || ""
                textFormat: Text.PlainText
                elide: Text.ElideRight
                maximumLineCount: 1
                color: Ink.textFaint
                font.pointSize: Ink.sizeSmall
            }
            Flow {
                Layout.fillWidth: true
                spacing: 12
                visible: !!row.task.dueText || !!row.task.repeat || (row.task.tags || []).length > 0
                Meta { visible: !!row.task.dueText; icon: "view-calendar-day"; text: row.task.dueText; tint: row.dueColor }
                Meta { visible: !!row.task.repeat; icon: "media-playlist-repeat"; text: row.task.repeat }
                Meta { visible: row.task.reminders && row.task.reminders.length > 0; icon: "notifications"; text: "" }
                Repeater {
                    model: row.task.tags || []
                    delegate: Meta { required property string modelData; icon: ""; text: "#" + modelData }
                }
            }
        }
        // the list, on the right
        RowLayout {
            visible: row.showList && !!row.task.list
            Layout.alignment: Qt.AlignTop
            Layout.topMargin: 2
            spacing: 6
            Rectangle { implicitWidth: 8; implicitHeight: 8; radius: 3; color: row.listColor }
            Controls.Label { text: (row.task.list || "").split("/").join(" › "); color: Ink.textMuted; font.pointSize: Ink.sizeSmall }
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
            implicitWidth: 13
            implicitHeight: implicitWidth
            isMask: true
            color: parent.tint
        }
        Controls.Label { id: lbl; visible: text !== ""; font.pointSize: Ink.sizeSmall; color: parent.tint }
    }
}
