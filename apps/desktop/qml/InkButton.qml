// SPDX-License-Identifier: GPL-3.0-or-later
// Ink button: rounded, filled (accent) or quiet.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Controls.AbstractButton {
    id: b
    property bool accent: false
    hoverEnabled: true
    implicitHeight: Ink.px(32)
    implicitWidth: row.implicitWidth + leftPadding + rightPadding
    leftPadding: icon.name ? 10 : 14
    rightPadding: 14
    focusPolicy: Qt.StrongFocus
    opacity: enabled ? 1 : 0.45
    background: Rectangle {
        radius: Ink.radiusSmall + 1
        color: b.accent ? (b.down ? Qt.darker(Ink.accent, 1.15) : b.hovered ? Qt.lighter(Ink.accent, 1.06) : Ink.accent)
                        : (b.down ? Ink.line : b.hovered ? Ink.raised : Ink.field)
        border.width: b.visualFocus ? 2 : 0
        border.color: Ink.accentSoft
    }
    contentItem: Item {
      implicitWidth: row.implicitWidth
      implicitHeight: row.implicitHeight
      RowLayout {
        id: row
        anchors.centerIn: parent
        spacing: 6
        Kirigami.Icon {
            visible: b.icon.name !== ""
            source: b.icon.name
            implicitWidth: 15
            implicitHeight: 15
            isMask: true
            color: b.accent ? Ink.accentInk : Ink.text
        }
        Controls.Label {
            text: b.text
            color: b.accent ? Ink.accentInk : Ink.text
            font.weight: Font.DemiBold
        }
      }
    }
}
