// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.Page {
    id: page
    required property var backend
    required property var window
    required property string itemId
    property var notesPage: null
    property var tabTitles: ({})
    readonly property string editor_title: editor.title
    function editor_save() { editor.save() }

    property var meta: ({})
    property var linkedFrom: []

    title: editor.title || qsTr("Untitled")
    padding: 0
    Kirigami.ColumnView.fillWidth: true

    // another tab: save this note, then show that one
    function switchTo(id) {
        if (id === itemId) return
        editor.save()
        itemId = id
        reloadMeta()
    }
    function refreshTabTitles() {
        const m = {}
        for (const id of (notesPage ? notesPage.tabs : []))
            m[id] = id === itemId ? editor.title : (JSON.parse(backend.loadItem(id)).title || "")
        tabTitles = m
    }
    Connections {
        target: page.notesPage
        function onTabsChanged() { page.refreshTabTitles() }
    }

    function reloadMeta() {
        meta = JSON.parse(backend.loadItem(itemId))
        linkedFrom = JSON.parse(backend.backlinks(itemId))
    }
    Component.onCompleted: reloadMeta()
    Connections {
        target: page.backend
        function onRevisionChanged() { metaTimer.restart() }
    }
    Timer { id: metaTimer; interval: 300; onTriggered: { page.linkedFrom = JSON.parse(page.backend.backlinks(page.itemId)); page.refreshTabTitles() } }

    function closePane() {
        editor.save()
        if (notesPage) Qt.callLater(notesPage.closeAll)
        else page.Kirigami.PageStack.pop()
    }

    actions: [
        Kirigami.Action {
            icon.name: "window-close"
            text: qsTr("Close")
            displayHint: Kirigami.DisplayHint.IconOnly
            tooltip: (page.notesPage && page.notesPage.tabs.length > 1) ? qsTr("Close all tabs") : qsTr("Close this pane")
            onTriggered: page.closePane()
        },
        Kirigami.Action {
            icon.name: "pin"
            text: page.meta.pinned ? qsTr("Unpin") : qsTr("Pin")
            checkable: true
            checked: !!page.meta.pinned
            onTriggered: { page.backend.setFlag(page.itemId, "pinned", checked ? "true" : "false"); page.reloadMeta() }
        },
        Kirigami.Action {
            icon.name: page.meta.favorite ? "starred-symbolic" : "non-starred-symbolic"
            text: qsTr("Favorite")
            checkable: true
            checked: !!page.meta.favorite
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: { page.backend.setFlag(page.itemId, "favorite", checked ? "true" : "false"); page.reloadMeta() }
        },
        Kirigami.Action {
            icon.name: "edit-copy"
            text: qsTr("Copy link to this note")
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: { clip.text = "pim://note/" + page.itemId; clip.selectAll(); clip.copy() }
        },
        Kirigami.Action {
            icon.name: "folder-move"
            text: page.meta.folder ? qsTr("Folder: %1").arg(page.meta.folder.split("/").pop()) : qsTr("Move to folder…")
            tooltip: qsTr("Move to folder…")
            displayHint: Kirigami.DisplayHint.KeepVisible
            onTriggered: moveDialog.open()
        },
        Kirigami.Action {
            icon.name: "edit-delete"
            text: qsTr("Move to trash")
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: {
                editor.save()
                const gone = page.itemId
                page.backend.deleteItem(gone)
                if (page.notesPage) Qt.callLater(page.notesPage.closeTab, gone)
                else page.Kirigami.PageStack.pop()
            }
        }
    ]

    Controls.TextField { id: clip; visible: false }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // open notes, as tabs
        // (created only once there is a tab: Plasma's TabBar style reads
        // the first tab's height and warns when there is none)
        Loader {
            Layout.fillWidth: true
            active: !!page.notesPage && page.notesPage.tabs.length > 0
            visible: active
            sourceComponent: tabBarComponent
        }
        Component {
            id: tabBarComponent
        Controls.TabBar {
            id: tabBar
            currentIndex: page.notesPage ? page.notesPage.tabs.indexOf(page.itemId) : -1
            Repeater {
                model: page.notesPage ? page.notesPage.tabs : []
                delegate: Controls.TabButton {
                    id: tab
                    required property string modelData
                    readonly property string label: (modelData === page.itemId ? page.editor_title : page.tabTitles[modelData]) || qsTr("Untitled")
                    width: Math.max(Kirigami.Units.gridUnit * 6, Math.min(Kirigami.Units.gridUnit * 12, tabRow.implicitWidth + leftPadding + rightPadding))
                    onClicked: page.notesPage.open(modelData)
                    contentItem: RowLayout {
                        id: tabRow
                        spacing: Kirigami.Units.smallSpacing
                        Controls.Label {
                            Layout.fillWidth: true
                            text: tab.label
                            elide: Text.ElideRight
                            font.bold: tab.checked
                        }
                        Controls.ToolButton {
                            icon.name: "window-close"
                            icon.width: Kirigami.Units.iconSizes.small
                            icon.height: Kirigami.Units.iconSizes.small
                            implicitWidth: Kirigami.Units.iconSizes.small + 8
                            implicitHeight: implicitWidth
                            display: Controls.AbstractButton.IconOnly
                            text: qsTr("Close tab")
                            onClicked: { page.editor_save(); Qt.callLater(page.notesPage.closeTab, tab.modelData) }
                        }
                    }
                    TapHandler {
                        acceptedButtons: Qt.MiddleButton
                        onTapped: { page.editor_save(); Qt.callLater(page.notesPage.closeTab, tab.modelData) }
                    }
                    Controls.ToolTip.text: tab.label
                    Controls.ToolTip.visible: hovered && tabRow.children[0].truncated
                    Controls.ToolTip.delay: 600
                }
            }
        }
        }

        Controls.TextField {
            id: titleField
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.gridUnit * 2 - Kirigami.Units.smallSpacing
            Layout.rightMargin: Kirigami.Units.gridUnit
            Layout.topMargin: Kirigami.Units.largeSpacing
            placeholderText: qsTr("Title")
            font.pointSize: Kirigami.Theme.defaultFont.pointSize * 1.6
            font.bold: true
            background: null
            text: editor.title
            onTextEdited: editor.title = text
            Keys.onReturnPressed: editor.textArea.forceActiveFocus()
            Keys.onDownPressed: editor.textArea.forceActiveFocus()
        }

        RichEditor {
            id: editor
            Layout.fillWidth: true
            Layout.fillHeight: true
            backend: page.backend
            window: page.window
            itemId: page.itemId
        }

        // Linked from (backlinks) across every section
        Kirigami.Separator { Layout.fillWidth: true; visible: page.linkedFrom.length > 0 }
        Flow {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            visible: page.linkedFrom.length > 0
            spacing: Kirigami.Units.smallSpacing
            Controls.Label {
                text: qsTr("Linked from:")
                opacity: 0.7
                height: Kirigami.Units.gridUnit * 1.5
                verticalAlignment: Text.AlignVCenter
            }
            Repeater {
                model: page.linkedFrom
                delegate: Kirigami.Chip {
                    required property var modelData
                    closable: false
                    checkable: false
                    text: modelData.title || modelData.preview[0] || qsTr("Untitled")
                    icon.name: ({ note: "view-pim-notes", memo: "knotes", task: "view-task", habit: "view-calendar-day", journal: "view-pim-journal" })[modelData.section]
                    onClicked: page.window.openLink("pim://" + modelData.section + "/" + modelData.id)
                }
            }
        }
    }

    Component.onDestruction: editor.save()

    Kirigami.PromptDialog {
        id: moveDialog
        title: qsTr("Move to folder")
        standardButtons: Kirigami.Dialog.Ok | Kirigami.Dialog.Cancel
        property var choices: []
        onOpened: {
            const folders = JSON.parse(page.backend.noteFolders())
            choices = [{ path: "", label: qsTr("Not in a folder") }].concat(
                folders.map(f => ({ path: f.path, label: "    ".repeat(f.depth) + f.name })))
            folderBox.currentIndex = Math.max(0, choices.findIndex(c => c.path === (page.meta.folder || "")))
        }
        onAccepted: {
            const target = choices[folderBox.currentIndex].path
            if (page.backend.setFolder(page.itemId, target))
                page.reloadMeta()
        }
        Controls.ComboBox {
            id: folderBox
            implicitWidth: Kirigami.Units.gridUnit * 18
            model: moveDialog.choices
            textRole: "label"
        }
    }
}
