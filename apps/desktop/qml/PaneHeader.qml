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
    Layout.preferredHeight: Ink.bandHeight
    Layout.bottomMargin: 6
    spacing: 10
    ColumnLayout {
        spacing: 0
        Layout.fillWidth: true
        Controls.Label {
            Layout.fillWidth: true
            text: head.title
            color: Ink.bandText
            font.pointSize: Ink.sizeHeading
            font.weight: Font.Bold
            elide: Text.ElideRight
        }
        Controls.Label {
            visible: head.subtitle !== ""
            text: head.subtitle
            color: Ink.bandMuted
            font.pointSize: Ink.sizeSmall
        }
    }
    InkButton {
        id: primary
        visible: text !== ""
        accent: true
        onClicked: head.primaryClicked()
    }
    // the page's other actions, in a ⋮ menu
    Controls.ToolButton {
        id: bar
        property list<QtObject> actions
        visible: actions.length > 0
        icon.name: "overflow-menu"
        display: Controls.AbstractButton.IconOnly
        text: qsTr("More")
        Controls.ToolTip.text: text
        Controls.ToolTip.visible: hovered
        onClicked: moreMenu.popup(bar, 0, bar.height)
        Controls.Menu {
            id: moreMenu
            Instantiator {
                model: bar.actions
                delegate: Controls.MenuItem { required property var modelData; action: modelData }
                onObjectAdded: (index, object) => moreMenu.insertItem(index, object)
                onObjectRemoved: (index, object) => moreMenu.removeItem(object)
            }
        }
    }
}
