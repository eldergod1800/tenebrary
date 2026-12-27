// SPDX-License-Identifier: GPL-3.0-or-later
// Small uppercase label over a group ("FOLDERS", "LISTS", "PINNED"),
// optionally with a + button.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

RowLayout {
    id: lbl
    property string text
    property string count: ""
    property string addLabel: ""      // shows a + button when set
    property color tint: Ink.textFaint
    signal addClicked()

    Layout.fillWidth: true
    Layout.topMargin: 14
    Layout.bottomMargin: 4
    Layout.leftMargin: 10
    Layout.rightMargin: 6
    spacing: 8
    Controls.Label {
        text: lbl.text.toUpperCase()
        color: lbl.tint
        font.pointSize: Ink.sizeLabel
        font.weight: Font.DemiBold
        font.letterSpacing: 0.8
    }
    Controls.Label {
        visible: lbl.count !== ""
        text: lbl.count
        color: Ink.textFaint
        font.pointSize: Ink.sizeLabel
    }
    Item { Layout.fillWidth: true }
    Controls.ToolButton {
        visible: lbl.addLabel !== ""
        icon.name: "list-add"
        icon.color: Ink.textFaint
        icon.width: 14
        icon.height: 14
        implicitWidth: Ink.px(24)
        implicitHeight: Ink.px(24)
        padding: 0
        flat: true
        display: Controls.AbstractButton.IconOnly
        text: lbl.addLabel
        Controls.ToolTip.text: text
        Controls.ToolTip.visible: hovered
        onClicked: lbl.addClicked()
    }
}
