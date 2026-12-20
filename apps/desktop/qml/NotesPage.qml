// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.ScrollablePage {
    id: page
    required property var backend
    required property var window
    property string openId: ""
    property string currentId: ""
    property var notes: []

    title: qsTr("Notes")
    Kirigami.ColumnView.minimumWidth: Kirigami.Units.gridUnit * 14
    Kirigami.ColumnView.maximumWidth: Kirigami.Units.gridUnit * 22
    Kirigami.ColumnView.preferredWidth: Kirigami.Units.gridUnit * 18

    function refresh() {
        const y = list.contentY
        notes = JSON.parse(backend.listItems("note", search.text, false))
        list.contentY = y
    }

    function open(id) {
        currentId = id
        while (pageStack.depth > 1)
            pageStack.pop()
        if (id)
            pageStack.push(Qt.resolvedUrl("NoteEditorPage.qml"), { backend: backend, window: window, itemId: id })
    }

    function openExport() { exportDialog.open() }
    function openImport(kind) { importDialog.kind = kind; importDialog.open() }
    function closeImport() { importDialog.close() }

    function newNote() {
        const id = backend.createItem("note", "")
        refresh()
        open(id)
    }

    Connections {
        target: page.backend
        function onRevisionChanged() { refreshTimer.restart() }
    }
    Timer { id: refreshTimer; interval: 150; onTriggered: page.refresh() }

    Component.onCompleted: {
        refresh()
        if (openId)
            open(openId)
    }

    actions: [
        Kirigami.Action {
            icon.name: "document-new"
            text: qsTr("New note")
            shortcut: StandardKey.New
            onTriggered: page.newNote()
        },
        Kirigami.Action {
            icon.name: "document-export"
            text: qsTr("Export…")
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: exportDialog.open()
        },
        Kirigami.Action {
            icon.name: "document-import"
            text: qsTr("Import…")
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: { importDialog.kind = "notesnook"; importDialog.open() }
        }
    ]

    ImportDialog {
        id: importDialog
        backend: page.backend
        onFinished: message => applicationWindow().showPassiveNotification(message, "long")
    }

    ExportDialog {
        id: exportDialog
        backend: page.backend
        section: "note"
        onFinished: message => applicationWindow().showPassiveNotification(message, "long")
    }

    header: Controls.Control {
        padding: Kirigami.Units.smallSpacing
        contentItem: Kirigami.SearchField {
            id: search
            placeholderText: qsTr("Search notes…")
            onTextChanged: page.refresh()
        }
    }

    ListView {
        id: list
        model: page.notes
        reuseItems: true
        delegate: Controls.ItemDelegate {
            id: row
            required property var modelData
            width: ListView.view.width
            highlighted: modelData.id === page.currentId
            onClicked: page.open(modelData.id)
            contentItem: ColumnLayout {
                spacing: 0
                RowLayout {
                    Layout.fillWidth: true
                    Kirigami.Icon {
                        visible: row.modelData.pinned
                        source: "pin"
                        implicitWidth: Kirigami.Units.iconSizes.small
                        implicitHeight: implicitWidth
                    }
                    Controls.Label {
                        Layout.fillWidth: true
                        text: row.modelData.title || row.modelData.preview[0] || qsTr("Untitled")
                        font.bold: true
                        elide: Text.ElideRight
                    }
                    Kirigami.Icon {
                        visible: row.modelData.favorite
                        source: "starred-symbolic"
                        implicitWidth: Kirigami.Units.iconSizes.small
                        implicitHeight: implicitWidth
                    }
                }
                Controls.Label {
                    Layout.fillWidth: true
                    text: (row.modelData.title ? row.modelData.preview.slice(0, 2) : row.modelData.preview.slice(1, 3)).join(" ")
                    visible: text.length > 0
                    elide: Text.ElideRight
                    opacity: 0.7
                }
                Controls.Label {
                    text: new Date(row.modelData.updated).toLocaleString(Qt.locale(), Locale.ShortFormat)
                    font: Kirigami.Theme.smallFont
                    opacity: 0.5
                }
            }
        }

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.gridUnit * 2
            visible: list.count === 0
            icon.name: "view-pim-notes"
            text: search.text ? qsTr("No notes match") : qsTr("No notes yet")
            helpfulAction: search.text ? null : newAction
        }
    }

    Kirigami.Action {
        id: newAction
        icon.name: "document-new"
        text: qsTr("Write a note")
        onTriggered: page.newNote()
    }
}
