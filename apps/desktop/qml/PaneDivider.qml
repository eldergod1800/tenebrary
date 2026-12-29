// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick

/// The edge between two panes: drag it to change the width of the pane on its
/// left, double-click it for the normal width. Widths are remembered.
Item {
    id: divider
    /// which width it changes (AppTheme.widths)
    required property string name
    /// how wide that pane is now, and may be
    required property real current
    required property real least
    required property real most
    /// where the line shows
    property real lineX: (width - line.width) / 2
    readonly property bool dragging: area.pressed

    Rectangle {
        id: line
        x: divider.lineX
        width: 2
        height: parent.height
        color: Ink.accent
        opacity: area.pressed ? 1 : area.containsMouse ? 0.6 : 0
        Behavior on opacity { NumberAnimation { duration: 120 } }
    }
    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        preventStealing: true
        cursorShape: Qt.SplitHCursor
        // in the window: the divider itself moves along
        property real fromX: 0
        property real fromWidth: 0
        property bool moved: false
        onPressed: mouse => {
            fromX = mapToItem(null, mouse.x, 0).x
            fromWidth = divider.current
            moved = false
        }
        onPositionChanged: mouse => {
            if (!pressed) return
            const by = mapToItem(null, mouse.x, 0).x - fromX
            if (!moved && Math.abs(by) < 3) return
            moved = true
            Ink.control.setWidth(divider.name, Math.max(divider.least, Math.min(divider.most, fromWidth + by)), false)
        }
        onReleased: finish()
        onCanceled: finish()
        onDoubleClicked: {
            moved = false
            Ink.control.setWidth(divider.name, 0)
        }
        function finish() {
            if (moved) Ink.control.setWidth(divider.name, Ink.control.widths[divider.name])
            moved = false
        }
    }
}
