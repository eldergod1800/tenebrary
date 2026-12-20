// SPDX-License-Identifier: GPL-3.0-or-later
// A page's header in the Ink look: title (and a quiet subtitle) with the
// page's actions on the right. Use as `header: InkHeader { page: thePage }`.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Rectangle {
    id: head
    required property var page
    property string subtitle: ""
    property alias title: titleLabel.text
    property bool showTitle: true
    // anything placed inside goes under the title row (e.g. a search field)
    default property alias below: belowBox.data
    color: "transparent"
    implicitHeight: 56 + (belowBox.children.length ? belowBox.implicitHeight + 8 : 0)

    ColumnLayout {
        id: belowBox
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.leftMargin: 16
        anchors.rightMargin: 16
        anchors.bottomMargin: 8
    }

    RowLayout {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        height: 56
        anchors.leftMargin: 20
        anchors.rightMargin: 12
        spacing: 10
        ColumnLayout {
            spacing: 0
            Layout.fillWidth: true
            Controls.Label {
                id: titleLabel
                visible: head.showTitle
                Layout.fillWidth: true
                text: head.page ? head.page.title : ""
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
        Kirigami.ActionToolBar {
            Layout.fillWidth: !head.showTitle
            Layout.preferredWidth: head.showTitle ? implicitWidth : -1
            Layout.maximumWidth: head.showTitle ? implicitWidth : -1
            alignment: Qt.AlignRight
            actions: head.page ? head.page.actions : []
        }
    }
}
