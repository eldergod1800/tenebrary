// SPDX-License-Identifier: GPL-3.0-or-later
// A page's header in the Ink look: title (and a quiet subtitle) with the
// page's actions on the right. Use as `header: InkHeader { forPage: thePage }`.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Rectangle {
    id: head
    required property var forPage // not "page": older Qt takes `page: page` for itself
    property string subtitle: ""
    property alias title: titleLabel.text
    property bool showTitle: true
    // anything placed inside goes under the title row (e.g. a search field)
    default property alias below: belowBox.data
    color: "transparent"
    readonly property int barHeight: showTitle ? Ink.bandHeight : 56
    implicitHeight: barHeight + (belowBox.children.length ? belowBox.implicitHeight + 20 : 0)

    HeaderBand { visible: head.showTitle }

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
        height: head.barHeight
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
                text: head.forPage ? head.forPage.title : ""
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
        Kirigami.ActionToolBar {
            Layout.fillWidth: !head.showTitle
            Layout.preferredWidth: head.showTitle ? implicitWidth : -1
            Layout.maximumWidth: head.showTitle ? implicitWidth : -1
            alignment: Qt.AlignRight
            actions: head.forPage ? head.forPage.actions : []
        }
    }
}
