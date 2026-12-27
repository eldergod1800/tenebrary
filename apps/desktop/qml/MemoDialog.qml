// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.Dialog {
    id: dlg
    required property var backend
    property var window
    property var board          // MemosPage, for colors
    property string itemId: ""
    property var meta: ({})
    property alias editorHandler: editor.handler

    preferredWidth: Kirigami.Units.gridUnit * 30
    preferredHeight: Kirigami.Units.gridUnit * 26
    padding: 0
    standardButtons: Kirigami.Dialog.NoButton
    title: ""
    showCloseButton: false
    header: null

    function reload() {
        meta = itemId ? JSON.parse(backend.loadItem(itemId)) : ({})
    }
    onItemIdChanged: reload()
    onOpened: { reload(); editor.load(); titleField.showStart(); editor.textArea.forceActiveFocus() }
    onClosed: {
        editor.save()
        // drop memos left completely empty
        const m = JSON.parse(backend.loadItem(itemId))
        if (m.id && !m.title && (m.preview || []).length === 0)
            backend.purgeItem(itemId)
    }

    readonly property color paper: board ? board.colorFor(meta.color || "") : "transparent"

    background: Rectangle {
        radius: Kirigami.Units.cornerRadius * 2
        color: dlg.paper.a > 0 ? dlg.paper : Kirigami.Theme.backgroundColor
        border.width: 1
        border.color: Kirigami.ColorUtils.linearInterpolation(Kirigami.Theme.backgroundColor, Kirigami.Theme.textColor, 0.2)
    }

    ColumnLayout {
        spacing: 0
        TitleField {
            id: titleField
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            placeholderText: qsTr("Title")
            font.bold: true
            source: editor.title
            onTextEdited: editor.title = text
            Keys.onReturnPressed: editor.textArea.forceActiveFocus()
        }
        RichEditor {
            id: editor
            Layout.fillWidth: true
            Layout.fillHeight: true
            compact: true
            backend: dlg.backend
            window: dlg.window
            itemId: dlg.itemId
        }
    }

    footer: Controls.ToolBar {
        background: null
        contentItem: RowLayout {
            Repeater {
                model: ["", "red", "orange", "yellow", "green", "teal", "blue", "darkblue", "purple", "pink", "brown", "gray"]
                delegate: Controls.AbstractButton {
                    required property string modelData
                    implicitWidth: Kirigami.Units.gridUnit * 1.2
                    implicitHeight: implicitWidth
                    Controls.ToolTip.text: modelData || qsTr("Default")
                    Controls.ToolTip.visible: hovered
                    hoverEnabled: true
                    background: Rectangle {
                        radius: width / 2
                        color: modelData ? dlg.board.colorFor(modelData) : Kirigami.Theme.backgroundColor
                        border.width: (dlg.meta.color || "") === modelData ? 2 : 1
                        border.color: (dlg.meta.color || "") === modelData ? Kirigami.Theme.focusColor : Kirigami.Theme.disabledTextColor
                    }
                    onClicked: { dlg.backend.setFlag(dlg.itemId, "color", modelData); dlg.reload() }
                }
            }
            Item { Layout.fillWidth: true }
            Controls.ToolButton {
                icon.name: "pin"
                checkable: true
                checked: !!dlg.meta.pinned
                display: Controls.AbstractButton.IconOnly
                text: qsTr("Pin")
                Controls.ToolTip.text: text; Controls.ToolTip.visible: hovered
                onClicked: { dlg.backend.setFlag(dlg.itemId, "pinned", checked ? "true" : "false"); dlg.reload() }
            }
            Controls.ToolButton {
                icon.name: "archive-insert"
                checkable: true
                checked: !!dlg.meta.archived
                display: Controls.AbstractButton.IconOnly
                text: dlg.meta.archived ? qsTr("Unarchive") : qsTr("Archive")
                Controls.ToolTip.text: text; Controls.ToolTip.visible: hovered
                onClicked: { editor.save(); dlg.backend.setFlag(dlg.itemId, "archived", checked ? "true" : "false"); dlg.close() }
            }
            Controls.ToolButton {
                icon.name: "edit-delete"
                display: Controls.AbstractButton.IconOnly
                text: qsTr("Move to trash")
                Controls.ToolTip.text: text; Controls.ToolTip.visible: hovered
                onClicked: { editor.save(); dlg.backend.deleteItem(dlg.itemId); dlg.close() }
            }
            Controls.Button {
                text: qsTr("Done")
                onClicked: dlg.close()
            }
        }
    }
}
