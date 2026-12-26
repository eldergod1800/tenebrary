// SPDX-License-Identifier: GPL-3.0-or-later
// Where to move an item: any note folder, any to-do list, any section.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.Dialog {
    id: dlg
    required property var host       // the section's page
    readonly property var win: host.window
    readonly property var store: host.backend
    property var item: ({})
    property string from: ""         // the item's section
    property string here: ""         // its folder or list
    property var places: []

    title: qsTr("Move “%1” to").arg(shortTitle(item))
    padding: Kirigami.Units.largeSpacing
    preferredWidth: Kirigami.Units.gridUnit * 24
    preferredHeight: Kirigami.Units.gridUnit * 30
    standardButtons: Kirigami.Dialog.Cancel

    function shortTitle(it) {
        const t = it.title || (it.preview || [])[0] || qsTr("Untitled")
        return t.length > 40 ? t.slice(0, 39) + "…" : t
    }
    function openFor(it) {
        item = it
        from = store.sectionOf(it.id)
        here = from === "note" ? (it.folder || "") : from === "task" ? (it.list || "") : ""
        places = allPlaces()
        filter.text = ""
        open()
        filter.forceActiveFocus()
    }
    // {section, place, label, depth, icon, tint, name}: `name` says it in full
    function allPlaces() {
        const folders = JSON.parse(store.noteFolders()), colors = JSON.parse(store.folderColors(Ink.folderColors.length))
        const notes = [{ section: "note", place: "", label: qsTr("Notes"), depth: 0, icon: "view-pim-notes", tint: Ink.textSecondary, name: qsTr("Notes") }]
            .concat(folders.map(f => ({ section: "note", place: f.path, label: f.name, depth: f.depth + 1, icon: "folder",
                tint: Ink.folderColors[(colors[f.path.split("/")[0]] || 0) % Ink.folderColors.length], name: f.path.split("/").join(" › ") })))
        const lists = JSON.parse(store.taskOverview()).lists || []
        const tasks = [{ section: "task", place: "", label: qsTr("To-dos (Inbox)"), depth: 0, icon: "view-task", tint: Ink.textSecondary, name: qsTr("the Inbox") }]
            .concat(lists.map(l => ({ section: "task", place: l.name, label: l.name.split("/").join(" › "), depth: 1, icon: l.shopping ? "view-list-details" : "view-list-text",
                tint: Ink.textFaint, name: l.name.split("/").join(" › ") })))
        const one = (section, label, icon) => [{ section: section, place: "", label: label, depth: 0, icon: icon, tint: Ink.textSecondary, name: label }]
        const groups = [["note", notes], ["memo", one("memo", qsTr("Memos"), "knotes-symbolic")], ["task", tasks],
                        ["habit", one("habit", qsTr("Habits"), "view-statistics")], ["journal", one("journal", qsTr("Journal"), "view-pim-journal")],
                        ["date", one("date", qsTr("Important dates"), "view-calendar-birthday")]]
        // the section it's in comes first: that's the usual move
        return groups.filter(g => g[0] === from).concat(groups.filter(g => g[0] !== from)).reduce((all, g) => all.concat(g[1]), [])
    }
    readonly property var shown: {
        const q = filter.text.trim().toLowerCase()
        // the other sections are buttons above the folders and lists
        if (!q) return places.filter(p => p.section === "note" || p.section === "task")
        const hits = places.filter(p => (p.label + " " + p.name).toLowerCase().indexOf(q) >= 0)
        const typed = filter.text.split("/").map(x => x.trim()).filter(x => x).join("/")
        if (typed && !places.some(p => p.section === "note" && p.place.toLowerCase() === typed.toLowerCase()))
            hits.push({ section: "note", place: typed, label: qsTr("New note folder “%1”").arg(typed.split("/").join(" › ")), depth: 0, icon: "folder-new", tint: Ink.accent, name: typed.split("/").join(" › ") })
        return hits
    }
    function isHere(p) { return p.section === from && p.place === here && !item.parent }

    function choose(p) {
        if (isHere(p)) return
        close()
        const pane = win.pageStack.depth > 1 ? win.pageStack.get(1) : null
        if (pane && pane.saveNow) pane.saveNow()      // what's being typed comes along
        const ask = store.moveWarning(item.id, p.section)
        if (ask) { warning.target = p; warning.subtitle = ask; warning.open() }
        else move(p)
    }
    function move(p) {
        const pane = win.pageStack.depth > 1 ? win.pageStack.get(1) : null
        const holds = t => t.id === pane.itemId || (t.subtaskItems || []).some(holds)
        const isOpen = !!pane && !!pane.itemId && holds(item)
        if (!win.moveItem(item.id, shortTitle(item), p)) return false
        if (p.section !== from) {
            if (host.closeTab) host.closeTab(item.id)
            else if (isOpen) host.open("")
        } else if (isOpen && pane.reloadMeta) pane.reloadMeta()
        host.refresh()
        return true
    }

    property Kirigami.PromptDialog warning: Kirigami.PromptDialog {
        property var target: ({})
        parent: dlg.parent
        title: qsTr("Move to %1?").arg(target.name || "")
        standardButtons: Kirigami.Dialog.Cancel
        customFooterActions: Kirigami.Action {
            text: qsTr("Move")
            icon.name: "go-next"
            onTriggered: { dlg.warning.close(); dlg.move(dlg.warning.target) }
        }
    }

    ColumnLayout {
        spacing: 8
        Kirigami.SearchField {
            id: filter
            Layout.fillWidth: true
            placeholderText: qsTr("Find a folder, list or section…")
            onAccepted: { const p = dlg.shown.find(x => !dlg.isHere(x)); if (text.trim() && p) dlg.choose(p) }
        }
        Flow {
            Layout.fillWidth: true
            spacing: 6
            visible: filter.text.trim() === ""
            Repeater {
                model: dlg.places.filter(p => p.depth === 0 && p.section !== dlg.from)
                delegate: InkButton {
                    required property var modelData
                    icon.name: modelData.icon
                    text: modelData.section === "task" ? qsTr("To-dos") : modelData.label
                    onClicked: dlg.choose(modelData)
                }
            }
        }
        ListView {
            id: view
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.preferredHeight: Kirigami.Units.gridUnit * 22
            clip: true
            spacing: 2
            boundsBehavior: Flickable.StopAtBounds
            model: dlg.shown
            Controls.ScrollBar.vertical: Controls.ScrollBar { id: bar }
            delegate: NavItem {
                required property var modelData
                width: ListView.view.width - (bar.size < 1 ? bar.width + 4 : 0)
                text: modelData.label
                iconName: modelData.icon
                iconColor: modelData.tint
                indent: modelData.depth * 16
                enabled: !dlg.isHere(modelData)
                opacity: enabled ? 1 : 0.55
                count: enabled ? "" : qsTr("it's here")
                onClicked: dlg.choose(modelData)
            }
        }
    }
}
