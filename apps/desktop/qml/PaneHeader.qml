// SPDX-License-Identifier: GPL-3.0-or-later
// A pane's title row: title, a quiet subtitle, then the page's actions.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

RowLayout {
    id: head
    property string title
    property string subtitle: ""
    property alias actions: bar.actions
    property alias primaryText: primary.text
    property alias primaryIcon: primary.icon.name
    signal primaryClicked()

    Layout.fillWidth: true
    spacing: 10
    ColumnLayout {
        spacing: 0
        Layout.fillWidth: true
        Controls.Label {
            Layout.fillWidth: true
            text: head.title
            color: Ink.textStrong
            font.pointSize: Ink.sizeTitle
            font.weight: Font.DemiBold
            elide: Text.ElideRight
        }
        Controls.Label {
            visible: head.subtitle !== ""
            text: head.subtitle
            color: Ink.textFaint
            font.pointSize: Ink.sizeSmall
        }
    }
    InkButton {
        id: primary
        visible: text !== ""
        accent: true
        onClicked: head.primaryClicked()
    }
    Kirigami.ActionToolBar {
        id: bar
        Layout.preferredWidth: implicitWidth
        Layout.maximumWidth: implicitWidth
        alignment: Qt.AlignRight
        display: Controls.AbstractButton.IconOnly
    }
}
