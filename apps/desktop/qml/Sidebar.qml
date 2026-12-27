// SPDX-License-Identifier: GPL-3.0-or-later
// The left column on every screen: pim's sections on top, the section's
// own items (folders, views, lists) in the middle, Trash / Settings /
// Lock at the bottom.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Rectangle {
    id: bar
    // the section's own part (folders, views, lists), from its page
    property Component extra: null
    readonly property var win: applicationWindow()
    readonly property string current: win ? win.section : ""

    color: Ink.sidebar
    implicitWidth: Ink.px(232)

    ColumnLayout {
        anchors.fill: parent
        anchors.leftMargin: 12
        anchors.rightMargin: 12
        anchors.topMargin: 16
        anchors.bottomMargin: 12
        spacing: 2

        RowLayout {
            Layout.leftMargin: 8
            Layout.bottomMargin: 12
            spacing: 10
            Image {
                source: "qrc:/qt/qml/org/pim/desktop/icons/tenebrary.svg"
                sourceSize: Qt.size(38, 38)
            }
            Controls.Label {
                text: "Tenebrary"
                color: Ink.accentSoft
                font.weight: Font.Bold
                font.pointSize: Ink.pt(14)
            }
        }
        Rectangle {
            Layout.fillWidth: true
            Layout.bottomMargin: 8
            implicitHeight: 1
            color: Ink.line
        }

        Repeater {
            model: [
                { key: "note", label: qsTr("Notes"), icon: "view-pim-notes" },
                { key: "memo", label: qsTr("Memos"), icon: "knotes-symbolic" },
                { key: "task", label: qsTr("To-dos"), icon: "view-task" },
                { key: "habit", label: qsTr("Habits"), icon: "view-statistics" },
                { key: "journal", label: qsTr("Journal"), icon: "view-pim-journal" },
                { key: "date", label: qsTr("Dates"), icon: "view-calendar-birthday" }
            ]
            delegate: NavItem {
                required property var modelData
                strong: true
                text: modelData.label
                iconName: modelData.icon
                selected: bar.current === modelData.key
                onClicked: bar.win.showSection(modelData.key)
            }
        }

        // scrolls when the window is too short for all of it
        Flickable {
            id: middle
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            contentWidth: width
            contentHeight: part.height
            interactive: contentHeight > height
            boundsBehavior: Flickable.StopAtBounds
            Controls.ScrollBar.vertical: Controls.ScrollBar { policy: middle.interactive ? Controls.ScrollBar.AlwaysOn : Controls.ScrollBar.AlwaysOff }
            Loader {
                id: part
                width: middle.width - (middle.interactive ? 10 : 0)
                height: Math.max(middle.height, item ? item.implicitHeight : 0)
                sourceComponent: bar.extra
            }
        }

        NavItem {
            text: qsTr("Trash")
            iconName: "user-trash"
            selected: bar.current === "trash"
            onClicked: bar.win.showSection("trash")
        }
        NavItem {
            text: qsTr("Settings")
            iconName: "configure"
            selected: bar.current === "settings"
            onClicked: bar.win.showSection("settings")
        }
        NavItem {
            text: qsTr("About")
            iconName: "help-about"
            selected: bar.current === "about"
            onClicked: bar.win.showSection("about")
        }
        NavItem {
            text: qsTr("Lock")
            iconName: "object-locked"
            onClicked: bar.win.appBackend.lock()
        }
    }
}
