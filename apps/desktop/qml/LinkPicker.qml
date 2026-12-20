// SPDX-License-Identifier: GPL-3.0-or-later
// Search every section and pick an item to link to.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.Dialog {
    id: picker
    required property var backend
    property string excludeId: ""
    signal picked(string href, string title)

    title: qsTr("Link to…")
    preferredWidth: Kirigami.Units.gridUnit * 26
    preferredHeight: Kirigami.Units.gridUnit * 24
    standardButtons: Kirigami.Dialog.NoButton

    readonly property var sectionNames: ({ note: qsTr("Note"), memo: qsTr("Memo"), task: qsTr("To-do"), habit: qsTr("Habit"), journal: qsTr("Journal") })
    readonly property var sectionIcons: ({ note: "view-pim-notes", memo: "knotes-symbolic", task: "view-task", habit: "view-calendar-day", journal: "view-pim-journal" })

    property var results: []
    function refresh() { results = JSON.parse(backend.linkCandidates(search.text, excludeId)) }

    onOpened: { search.text = ""; refresh(); search.forceActiveFocus() }

    function choose(i) {
        if (i < 0 || i >= results.length)
            return
        const r = results[i]
        picked(r.link, r.title || qsTr("(untitled)"))
        close()
    }

    ColumnLayout {
        spacing: 0
        Kirigami.SearchField {
            id: search
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            onTextChanged: picker.refresh()
            Keys.onDownPressed: list.incrementCurrentIndex()
            Keys.onUpPressed: list.decrementCurrentIndex()
            onAccepted: picker.choose(list.currentIndex)
        }
        ListView {
            id: list
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            model: picker.results
            currentIndex: 0
            delegate: Controls.ItemDelegate {
                required property var modelData
                required property int index
                width: ListView.view.width
                highlighted: ListView.isCurrentItem
                icon.name: picker.sectionIcons[modelData.section] || ""
                text: (modelData.title || modelData.preview[0] || qsTr("(untitled)")) + "  ·  " + picker.sectionNames[modelData.section]
                onClicked: picker.choose(index)
            }
            Kirigami.PlaceholderMessage {
                anchors.centerIn: parent
                width: parent.width - Kirigami.Units.gridUnit * 2
                visible: list.count === 0
                text: qsTr("Nothing matches")
            }
        }
    }
}
