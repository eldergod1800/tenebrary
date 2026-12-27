// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import org.kde.kirigami as Kirigami

Kirigami.Page {
    id: page
    // Ink: own header row and background
    header: InkHeader { forPage: page }
    background: Rectangle { color: Ink.list }
    property string sectionName: ""
    readonly property var names: ({ task: qsTr("To-dos"), habit: qsTr("Habits"), journal: qsTr("Journal") })
    title: names[sectionName] || sectionName
    Kirigami.PlaceholderMessage {
        anchors.centerIn: parent
        width: parent.width - Kirigami.Units.gridUnit * 4
        icon.name: "clock"
        text: qsTr("Coming soon")
        explanation: qsTr("This section is on the roadmap. Notes and Memos come first.")
    }
}
