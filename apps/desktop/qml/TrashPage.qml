// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.ScrollablePage {
    // Ink: own header row and background
    header: InkHeader { page: page }
    background: Rectangle { color: Ink.list }
    id: page
    required property var backend
    property var items: []
    title: qsTr("Trash")

    readonly property var sectionNames: ({ note: qsTr("Note"), memo: qsTr("Memo"), task: qsTr("To-do"), habit: qsTr("Habit"), journal: qsTr("Journal") })
    function refresh() { items = JSON.parse(backend.trashItems()) }
    Component.onCompleted: refresh()
    Connections {
        target: page.backend
        function onRevisionChanged() { page.refresh() }
    }

    actions: [
        Kirigami.Action {
            icon.name: "trash-empty"
            text: qsTr("Empty trash")
            enabled: page.items.length > 0
            onTriggered: confirm.open()
        }
    ]

    Kirigami.PromptDialog {
        id: confirm
        title: qsTr("Empty trash?")
        subtitle: (page.items.length === 1 ? qsTr("1 item will be deleted for good.") : qsTr("%1 items will be deleted for good.").arg(page.items.length))
        standardButtons: Kirigami.Dialog.Ok | Kirigami.Dialog.Cancel
        onAccepted: page.backend.emptyTrash()
    }

    ListView {
        model: page.items
        delegate: Controls.ItemDelegate {
            id: row
            required property var modelData
            width: ListView.view.width
            contentItem: RowLayout {
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 0
                    Controls.Label {
                        Layout.fillWidth: true
                        text: row.modelData.title || row.modelData.preview[0] || qsTr("Untitled")
                        elide: Text.ElideRight
                    }
                    Controls.Label {
                        text: page.sectionNames[row.modelData.section] + " · " + new Date(row.modelData.updated).toLocaleString(Qt.locale(), Locale.ShortFormat)
                        font: Kirigami.Theme.smallFont
                        opacity: 0.6
                    }
                }
                Controls.Button {
                    icon.name: "edit-undo"
                    text: qsTr("Restore")
                    onClicked: page.backend.restoreItem(row.modelData.id)
                }
                Controls.Button {
                    icon.name: "edit-delete-remove"
                    text: qsTr("Delete forever")
                    display: Controls.AbstractButton.IconOnly
                    Controls.ToolTip.text: text; Controls.ToolTip.visible: hovered
                    onClicked: page.backend.purgeItem(row.modelData.id)
                }
            }
        }
        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            visible: page.items.length === 0
            icon.name: "user-trash"
            text: qsTr("Trash is empty")
        }
    }
}
