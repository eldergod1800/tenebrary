// SPDX-License-Identifier: GPL-3.0-or-later
// Pick notes that are really journal entries; each shows the day it gets.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.Dialog {
    id: dlg
    required property var backend
    property string folder: "*"
    property var notes: []
    property var picked: ({})        // id → true
    readonly property var shown: datedOnly.checked ? notes.filter(n => n.from !== "made") : notes
    readonly property int count: Object.keys(picked).length
    readonly property bool allShown: shown.length > 0 && shown.every(n => picked[n.id])
    signal chosen(var ids)

    title: folder === "*" ? qsTr("Move notes to Journal") : folder === "" ? qsTr("Move unfiled notes to Journal") : qsTr("Move notes from “%1” to Journal").arg(folder.split("/").pop())
    padding: Kirigami.Units.largeSpacing
    preferredWidth: Kirigami.Units.gridUnit * 40
    preferredHeight: Kirigami.Units.gridUnit * 36
    standardButtons: Kirigami.Dialog.Cancel
    customFooterActions: Kirigami.Action {
        text: dlg.count === 1 ? qsTr("Move 1 note") : qsTr("Move %1 notes").arg(dlg.count)
        icon.name: "view-pim-journal"
        enabled: dlg.count > 0
        onTriggered: dlg.move()
    }

    onAboutToShow: { picked = {}; search.text = ""; datedOnly.checked = false; refresh() }
    onClosed: { notes = []; picked = {} }

    function refresh() { notes = JSON.parse(backend.journalCandidates(folder, subfolders.checked, search.text)) }
    function toggle(id) {
        const p = Object.assign({}, picked)
        if (p[id]) delete p[id]; else p[id] = true
        picked = p
    }
    function pickShown(on) {
        const p = Object.assign({}, picked)
        for (const n of shown) { if (on) p[n.id] = true; else delete p[n.id] }
        picked = p
    }
    function move() {
        const ids = Object.keys(picked)
        close()
        chosen(ids)
    }

    ColumnLayout {
        spacing: 8
        Controls.Label {
            Layout.fillWidth: true
            text: qsTr("Tick the notes that are journal entries. Each gets the day in its title or first line, or else the day it was made. You can undo this until you lock.")
            wrapMode: Text.Wrap
            color: Ink.textMuted
        }
        Kirigami.SearchField {
            id: search
            Layout.fillWidth: true
            placeholderText: qsTr("Search these notes…")
            onTextChanged: dlg.refresh()
        }
        RowLayout {
            Layout.fillWidth: true
            spacing: 14
            Controls.CheckBox {
                id: all
                text: qsTr("Select all %1").arg(dlg.shown.length)
                enabled: dlg.shown.length > 0
                checked: dlg.allShown
                onToggled: { dlg.pickShown(checked); checked = Qt.binding(() => dlg.allShown) }
            }
            Controls.CheckBox { id: datedOnly; text: qsTr("Only notes with a date written in them") }
            Controls.CheckBox {
                id: subfolders
                text: qsTr("Subfolders too")
                checked: true
                visible: dlg.folder !== "*" && dlg.folder !== ""
                onToggled: { dlg.picked = {}; dlg.refresh() }
            }
            Item { Layout.fillWidth: true }
        }
        ListView {
            id: view
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.preferredHeight: Kirigami.Units.gridUnit * 24
            clip: true
            spacing: 4
            boundsBehavior: Flickable.StopAtBounds
            reuseItems: true
            model: dlg.shown
            Controls.ScrollBar.vertical: Controls.ScrollBar { }
            delegate: Controls.AbstractButton {
                id: row
                required property var modelData
                readonly property bool on: !!dlg.picked[modelData.id]
                width: ListView.view.width - 14
                hoverEnabled: true
                padding: 9
                Accessible.name: modelData.title || modelData.preview
                Accessible.checkable: true
                Accessible.checked: on
                onClicked: dlg.toggle(modelData.id)
                background: Rectangle { radius: Ink.radiusSmall + 2; color: row.on ? Ink.selected : row.hovered ? Ink.hover : "transparent" }
                contentItem: RowLayout {
                    spacing: 10
                    Controls.CheckBox { checked: row.on; onToggled: { dlg.toggle(row.modelData.id); checked = Qt.binding(() => row.on) } }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 1
                        Controls.Label { Layout.fillWidth: true; text: row.modelData.title || row.modelData.preview || qsTr("Untitled"); color: Ink.textStrong; font.weight: Font.DemiBold; elide: Text.ElideRight }
                        Controls.Label {
                            Layout.fillWidth: true
                            text: [row.modelData.folder, row.modelData.title ? row.modelData.preview : ""].filter(x => x).join(" · ")
                            visible: text !== ""
                            color: Ink.textMuted
                            elide: Text.ElideRight
                        }
                    }
                    ColumnLayout {
                        spacing: 1
                        Controls.Label { Layout.alignment: Qt.AlignRight; text: row.modelData.dateText; color: Ink.text }
                        Controls.Label {
                            Layout.alignment: Qt.AlignRight
                            text: ({ title: qsTr("from the title"), text: qsTr("from the first line"), made: qsTr("the day it was made") })[row.modelData.from]
                            color: row.modelData.from === "made" ? Ink.textFaint : Ink.accentSoft
                            font.pointSize: Ink.sizeSmall
                        }
                    }
                }
            }
            Kirigami.PlaceholderMessage {
                anchors.centerIn: parent
                width: parent.width - Kirigami.Units.gridUnit * 2
                visible: view.count === 0
                text: qsTr("No notes here match")
            }
        }
    }
}
