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
    implicitWidth: 232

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
            Rectangle {
                implicitWidth: 26
                implicitHeight: 26
                radius: 8
                color: Ink.accent
                Controls.Label {
                    anchors.centerIn: parent
                    text: "T"
                    color: Ink.accentInk
                    font.weight: Font.Bold
                    font.pointSize: 10
                }
            }
            Controls.Label {
                text: "Tenebrary"
                color: Ink.text
                font.weight: Font.DemiBold
                font.pointSize: 11
            }
        }

        Repeater {
            model: [
                { key: "note", label: qsTr("Notes"), icon: "view-pim-notes" },
                { key: "memo", label: qsTr("Memos"), icon: "knotes-symbolic" },
                { key: "task", label: qsTr("To-dos"), icon: "view-task" },
                { key: "habit", label: qsTr("Habits"), icon: "view-statistics" },
                { key: "journal", label: qsTr("Journal"), icon: "view-pim-journal" }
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

        Loader {
            Layout.fillWidth: true
            Layout.fillHeight: true
            sourceComponent: bar.extra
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
            text: qsTr("Lock")
            iconName: "object-locked"
            onClicked: bar.win.appBackend.lock()
        }
    }
}
