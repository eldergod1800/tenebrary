// SPDX-License-Identifier: GPL-3.0-or-later
// A row in the sidebar: icon, label, optional count. Ink style.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Controls.AbstractButton {
    id: item
    property string iconName
    property string count: ""
    property bool selected: false
    property int indent: 0
    property color swatch: "transparent"   // a colored square instead of an icon (lists)
    property color iconColor: "transparent"  // instead of the text's color
    property bool strong: false            // top-level sections: slightly larger

    hoverEnabled: true
    Layout.fillWidth: true
    implicitHeight: Ink.px(strong ? 40 : 32)
    leftPadding: 10 + indent
    rightPadding: 10
    focusPolicy: Qt.TabFocus
    Accessible.name: text + (count ? ", " + count : "")

    background: Rectangle {
        radius: Ink.radiusSmall + 1
        color: item.selected ? (item.strong ? Ink.selectedNav : Ink.hover) : item.hovered ? Qt.alpha(Ink.hover, 0.7) : "transparent"
        border.width: item.visualFocus || (item.selected && item.strong) ? 1 : 0
        border.color: item.visualFocus ? Ink.accent : Ink.selectedRing
        // marks the open section at the sidebar's edge
        Rectangle {
            visible: item.selected && item.strong
            x: -12
            anchors.verticalCenter: parent.verticalCenter
            width: 4
            height: Ink.px(22)
            topRightRadius: 3
            bottomRightRadius: 3
            color: Ink.accent
        }
    }
    contentItem: RowLayout {
        spacing: item.strong ? 14 : 10
        Rectangle {
            visible: item.swatch.a > 0
            implicitWidth: 9
            implicitHeight: 9
            radius: 3
            color: item.swatch
            Layout.leftMargin: 4
            Layout.rightMargin: 3
        }
        Kirigami.Icon {
            visible: item.swatch.a === 0 && item.iconName !== ""
            source: item.iconName
            implicitWidth: item.strong ? 20 : 16
            implicitHeight: implicitWidth
            isMask: true
            color: item.iconColor.a > 0 ? item.iconColor : item.selected && item.strong ? Ink.selectedText : item.selected ? Ink.textStrong : Ink.textSecondary
        }
        Controls.Label {
            Layout.fillWidth: true
            text: item.text
            elide: Text.ElideRight
            color: item.selected && item.strong ? Ink.selectedText : item.selected ? Ink.textStrong : Ink.textSecondary
            font.weight: item.selected ? Font.DemiBold : Font.Medium
            font.pointSize: Ink.pt(item.strong ? 11 : 10)
        }
        Controls.Label {
            visible: item.count !== ""
            text: item.count
            color: item.selected && !item.strong ? Ink.accent : Ink.textFaint
            font.pointSize: Ink.sizeSmall
        }
    }
}
