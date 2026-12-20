// SPDX-License-Identifier: GPL-3.0-or-later
// Keep-style memo board: quick cards, colors, pinned first, archive.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.ScrollablePage {
    // Ink: own header row and background
    background: Rectangle { color: Ink.list }
    id: page
    required property var backend
    required property var window
    property string openId: ""
    property bool showArchive: false
    property var memos: []

    title: showArchive ? qsTr("Memo archive") : qsTr("Memos")

    // Card colors: [light theme, dark theme]
    readonly property bool dark: Kirigami.ColorUtils.brightnessForColor(Kirigami.Theme.backgroundColor) === Kirigami.ColorUtils.Dark
    readonly property var memoPalette: ({
        "":        ["transparent", "transparent"],
        red:       ["#f8d7d3", "#5c2b29"],
        orange:    ["#fbe3c4", "#614a19"],
        yellow:    ["#fff6c2", "#635d19"],
        green:     ["#dcf3d4", "#345920"],
        teal:      ["#d4f1ec", "#16504b"],
        blue:      ["#d6ebf7", "#2d555e"],
        darkblue:  ["#d4ddf6", "#1e3a5f"],
        purple:    ["#e8dcf5", "#42275e"],
        pink:      ["#f8dceb", "#5b2245"],
        brown:     ["#ebdfd4", "#442f19"],
        gray:      ["#e8eaed", "#3c3f43"]
    })
    function colorFor(name) {
        const c = memoPalette[name] || memoPalette[""]
        return c[dark ? 1 : 0]
    }

    function refresh() {
        const y = flick.contentY
        memos = JSON.parse(backend.listItems("memo", search.text, showArchive))
        flick.contentY = y
    }
    function edit(id) {
        memoDialog.itemId = id
        memoDialog.open()
    }
    function newMemo(checklist) {
        const id = backend.createItem("memo", "")
        memoDialog.startChecklist = checklist
        edit(id)
    }

    onShowArchiveChanged: refresh()
    Connections {
        target: page.backend
        function onRevisionChanged() { refreshTimer.restart() }
    }
    Timer { id: refreshTimer; interval: 150; onTriggered: page.refresh() }
    Component.onCompleted: {
        refresh()
        if (openId)
            edit(openId)
    }

    actions: [
        Kirigami.Action {
            icon.name: "list-add"
            text: qsTr("New memo")
            shortcut: StandardKey.New
            onTriggered: page.newMemo(false)
        },
        Kirigami.Action {
            icon.name: "checkbox"
            text: qsTr("New checklist")
            onTriggered: page.newMemo(true)
        },
        Kirigami.Action {
            icon.name: "archive-extract"
            text: qsTr("Archive")
            checkable: true
            checked: page.showArchive
            onTriggered: page.showArchive = checked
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
            onTriggered: { importDialog.kind = "anchor"; importDialog.open() }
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
        section: "memo"
        onFinished: message => applicationWindow().showPassiveNotification(message, "long")
    }

    header: InkHeader {
        page: page
        subtitle: page.memos.length === 1 ? qsTr("1 memo") : qsTr("%1 memos").arg(page.memos.length)
        Kirigami.SearchField {
            id: search
            Layout.fillWidth: true
            placeholderText: qsTr("Search memos…")
            onTextChanged: page.refresh()
        }
    }

    Flickable {
        id: flick
        contentHeight: board.implicitHeight + Kirigami.Units.gridUnit * 2
        readonly property int cardWidth: Kirigami.Units.gridUnit * 15
        readonly property int columns: Math.max(1, Math.floor((width - Kirigami.Units.largeSpacing) / (cardWidth + Kirigami.Units.largeSpacing)))

        readonly property var pinned: page.memos.filter(m => m.pinned)
        readonly property var others: page.memos.filter(m => !m.pinned)

        ColumnLayout {
            id: board
            x: Math.max(0, (flick.width - implicitWidth) / 2)
            y: Kirigami.Units.largeSpacing
            spacing: Kirigami.Units.smallSpacing

            // Pinned memos get their own section on top; the headings only
            // appear when something is pinned.
            SectionLabel { visible: flick.pinned.length > 0; icon: "pin"; label: qsTr("Pinned"); count: flick.pinned.length }
            MemoGrid { visible: flick.pinned.length > 0; memos: flick.pinned }
            Item { visible: flick.pinned.length > 0; implicitHeight: Kirigami.Units.largeSpacing }
            SectionLabel { visible: flick.pinned.length > 0 && flick.others.length > 0; label: qsTr("Others"); count: flick.others.length }
            MemoGrid { memos: flick.others }
        }

        component SectionLabel: RowLayout {
            property string icon: ""
            property string label
            property int count
            Layout.leftMargin: Kirigami.Units.smallSpacing
            spacing: Kirigami.Units.smallSpacing
            Kirigami.Icon {
                visible: parent.icon !== ""
                source: parent.icon
                implicitWidth: Kirigami.Units.iconSizes.small
                implicitHeight: implicitWidth
                opacity: 0.7
            }
            Controls.Label {
                text: parent.label.toUpperCase() + "  " + parent.count
                font.pointSize: Math.max(7, Kirigami.Theme.defaultFont.pointSize * 0.8)
                font.bold: true
                font.letterSpacing: 1
                opacity: 0.7
            }
        }

        // Masonry: N columns, cards dealt out in order.
        component MemoGrid: RowLayout {
            id: grid
            property var memos: []
            spacing: Kirigami.Units.largeSpacing
            Repeater {
                model: flick.columns
                delegate: ColumnLayout {
                    id: column
                    required property int index
                    Layout.alignment: Qt.AlignTop
                    Layout.preferredWidth: flick.cardWidth
                    spacing: Kirigami.Units.largeSpacing
                    Repeater {
                        model: grid.memos.filter((m, i) => i % flick.columns === column.index)
                        delegate: MemoCard {
                            required property var modelData
                            Layout.fillWidth: true
                            memo: modelData
                            cardColor: page.colorFor(modelData.color)
                            onOpenRequested: page.edit(modelData.id)
                            onPinToggled: page.backend.setFlag(modelData.id, "pinned", modelData.pinned ? "false" : "true")
                        }
                    }
                }
            }
        }

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.gridUnit * 4
            visible: page.memos.length === 0
            icon.name: page.showArchive ? "archive-extract" : "knotes-symbolic"
            text: page.showArchive ? qsTr("No archived memos") : (search.text ? qsTr("No memos match") : qsTr("Memos you add appear here"))
        }
    }

    MemoDialog {
        id: memoDialog
        backend: page.backend
        window: page.window
        board: page
        property bool startChecklist: false
        onOpened: {
            if (startChecklist) {
                startChecklist = false
                editorHandler.toggleList("check")
            }
        }
    }
}
