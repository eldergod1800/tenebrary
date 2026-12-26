// SPDX-License-Identifier: GPL-3.0-or-later
// Right-click menu of an item in a section's list: open it, move it to a
// folder, list or another section, or trash it, without opening it first.
import QtQuick
import QtQuick.Controls as Controls

Controls.Menu {
    id: menu
    required property var host        // the section's page: open(id), refresh()
    property var item: ({})
    function popupFor(it) { item = it; popup() }

    property MoveDialog moveDialog: MoveDialog { host: menu.host; parent: Controls.Overlay.overlay ?? menu.host }

    function trash() {
        const win = host.window, id = item.id
        const title = item.title || (item.preview || [])[0] || qsTr("Untitled")
        // An open item (or, for a task, one of its subtasks): save what's
        // being typed there, and close it once it's gone.
        const pane = win.pageStack.depth > 1 ? win.pageStack.get(1) : null
        const holds = t => t.id === pane.itemId || (t.subtaskItems || []).some(holds)
        const isOpen = !!pane && !!pane.itemId && holds(item)
        if (isOpen && pane.saveNow) pane.saveNow()
        if (!win.moveToTrash(id, title)) return
        if (host.closeTab) host.closeTab(id)
        else if (isOpen) host.open("")
        host.refresh()
    }

    Controls.MenuItem { icon.name: "document-open"; text: qsTr("Open"); onTriggered: menu.host.open(menu.item.id) }
    Controls.MenuItem { icon.name: "folder-move"; text: qsTr("Move to…"); onTriggered: menu.moveDialog.openFor(menu.item) }
    Controls.MenuSeparator {}
    Controls.MenuItem { icon.name: "edit-delete"; text: qsTr("Move to trash"); onTriggered: menu.trash() }
}
