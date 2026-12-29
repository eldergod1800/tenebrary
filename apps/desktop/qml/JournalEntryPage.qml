// SPDX-License-Identifier: GPL-3.0-or-later
// One journal entry: its day, time, mood, place and weather above the
// full rich editor (pictures, tables, links), and what links to it.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.Page {
    header: InkHeader { forPage: page; showTitle: false }
    background: Rectangle { color: Ink.surface }
    id: page
    required property var backend
    required property var window
    required property string itemId
    property var journalPage: null
    property var e: ({})
    property var linkedFrom: []
    readonly property var moodColors: [Ink.danger, Ink.warning, Ink.textFaint, Ink.success, Ink.accent]
    readonly property var moodNames: [qsTr("Awful"), qsTr("Bad"), qsTr("Okay"), qsTr("Good"), qsTr("Great")]
    readonly property int sideMargin: Math.max(Kirigami.Units.gridUnit * 2, Math.floor((width - editor.columnWidth) / 2))

    title: editor.title || (e.date ? new Date(e.date + "T12:00:00").toLocaleDateString(Qt.locale(), "MMMM d") : qsTr("Entry"))
    padding: 0
    Kirigami.ColumnView.fillWidth: true
    readonly property bool narrow: width < Ink.px(430)

    /// For something just made: the cursor goes where one starts typing.
    function startWriting() { editor.textArea.forceActiveFocus() }
    function reload() {
        const j = JSON.parse(backend.journalEntry(itemId))
        if (!j.id) return
        e = j
        if (!timeField.activeFocus) timeField.text = Ink.time(e.time)
        if (!placeField.activeFocus) placeField.text = e.location || ""
        if (!weatherField.activeFocus) weatherField.text = e.weather || ""
        if (!tagsField.activeFocus) tagsField.text = (e.tags || []).map(x => "#" + x).join(" ")
        for (const f of [timeField, placeField, weatherField, tagsField])
            if (!f.activeFocus) f.cursorPosition = 0
        linkedFrom = JSON.parse(backend.backlinks(itemId))
    }
    function showEntry(id) {
        if (id === itemId) return
        editor.save()
        itemId = id
        reload()
    }
    function saveNow() { editor.save() }
    function patch(p) {
        editor.save()
        if (!backend.updateJournal(itemId, JSON.stringify(p)))
            applicationWindow().showPassiveNotification(backend.lastError || qsTr("Couldn't save that."))
        reload()
    }
    function setDay(text) {
        const d = backend.parseJournalDate(text)
        if (!d) {
            applicationWindow().showPassiveNotification(qsTr("Couldn't read that date. Try “yesterday”, “dec 20” or “12/20”."))
            return false
        }
        patch({ date: d })
        return true
    }

    // self-test hook: give the entry a title and some text, then save
    property string editor_title_for_test: ""
    onEditor_title_for_testChanged: {
        editor.title = editor_title_for_test
        editor.textArea.insert(0, "Shoveled the driveway twice.")
        editor.save()
    }
    Component.onCompleted: reload()
    Component.onDestruction: editor.save()
    Connections {
        target: page.backend
        function onRevisionChanged() { reloadTimer.restart() }
    }
    Timer { id: reloadTimer; interval: 300; onTriggered: page.reload() }

    actions: [
        Kirigami.Action {
            icon.name: "window-close"
            text: qsTr("Close")
            displayHint: Kirigami.DisplayHint.IconOnly
            tooltip: qsTr("Close this pane")
            onTriggered: { editor.save(); if (page.journalPage) Qt.callLater(page.journalPage.open, ""); else page.Kirigami.PageStack.pop() }
        },
        Kirigami.Action {
            icon.name: page.e.starred ? "starred-symbolic" : "non-starred-symbolic"
            text: page.e.starred ? qsTr("Starred") : qsTr("Star")
            checkable: true
            checked: !!page.e.starred
            onTriggered: page.patch({ starred: checked })
        },
        Kirigami.Action {
            icon.name: "edit-copy"
            text: qsTr("Copy link to this entry")
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: { clip.text = "pim://journal/" + page.itemId; clip.selectAll(); clip.copy() }
        },
        Kirigami.Action {
            icon.name: "edit-delete"
            text: qsTr("Move to trash")
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: {
                editor.save()
                page.backend.deleteItem(page.itemId)
                if (page.journalPage) Qt.callLater(page.journalPage.open, "")
                else page.Kirigami.PageStack.pop()
            }
        }
    ]
    TextEdit { id: clip; visible: false }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // the day, big; click to change it
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: page.sideMargin
            Layout.rightMargin: page.sideMargin
            Layout.topMargin: 8
            spacing: 10
            Controls.AbstractButton {
                id: dayButton
                hoverEnabled: true
                visible: !dayEdit.visible
                contentItem: ColumnLayout {
                    spacing: 0
                    Controls.Label {
                        text: page.e.date ? new Date(page.e.date + "T12:00:00").toLocaleDateString(Qt.locale(), "dddd").toUpperCase() : ""
                        color: Ink.accentSoft
                        font.pointSize: Ink.sizeSmall
                        font.weight: Font.DemiBold
                        font.letterSpacing: 0.8
                    }
                    Controls.Label {
                        text: page.e.date ? new Date(page.e.date + "T12:00:00").toLocaleDateString(Qt.locale(), page.narrow ? "MMM d, yyyy" : "MMMM d, yyyy") : ""
                        color: dayButton.hovered ? Ink.textStrong : Ink.text
                        font.pointSize: Ink.sizeTitle + Ink.pt(2)
                        font.weight: Font.Bold
                    }
                }
                background: null
                onClicked: { dayEdit.text = ""; dayEdit.visible = true; dayEdit.forceActiveFocus() }
                Controls.ToolTip.text: qsTr("Change the day")
                Controls.ToolTip.visible: hovered
                Controls.ToolTip.delay: 600
            }
            Controls.TextField {
                id: dayEdit
                visible: false
                implicitWidth: Kirigami.Units.gridUnit * 14
                placeholderText: qsTr("yesterday, dec 20, 12/20…")
                onAccepted: if (page.setDay(text)) visible = false
                onActiveFocusChanged: if (!activeFocus) visible = false
                Keys.onEscapePressed: visible = false
            }
            Item { Layout.fillWidth: true }
            Kirigami.Icon {
                source: "chronometer"
                implicitWidth: 15; implicitHeight: 15
                isMask: true
                color: Ink.textFaint
            }
            MetaField {
                id: timeField
                implicitWidth: Ink.px(84)
                placeholderText: qsTr("time")
                onEditingFinished: if (text.trim() !== Ink.time(page.e.time)) page.patch({ time: text.trim() })
            }
        }

        // mood, place, weather, tags
        Flow {
            Layout.fillWidth: true
            Layout.leftMargin: page.sideMargin
            Layout.rightMargin: page.sideMargin
            Layout.topMargin: 10
            spacing: 6
            Repeater {
                model: 5
                delegate: Controls.AbstractButton {
                    id: moodBtn
                    required property int index
                    readonly property int mood: index + 1
                    readonly property bool on: page.e.mood === mood
                    hoverEnabled: true
                    implicitHeight: Ink.px(28)
                    implicitWidth: moodLabel.implicitWidth + 26
                    background: Rectangle {
                        radius: 14
                        color: moodBtn.on ? Qt.alpha(page.moodColors[moodBtn.index], 0.25) : moodBtn.hovered ? Ink.field : "transparent"
                        border.width: 1
                        border.color: moodBtn.on ? page.moodColors[moodBtn.index] : Ink.line
                    }
                    contentItem: RowLayout {
                        spacing: 6
                        Rectangle { Layout.leftMargin: 4; implicitWidth: 8; implicitHeight: 8; radius: 4; color: page.moodColors[moodBtn.index] }
                        Controls.Label {
                            id: moodLabel
                            text: page.moodNames[moodBtn.index]
                            color: moodBtn.on ? Ink.textStrong : Ink.textMuted
                            font.pointSize: Ink.sizeSmall
                            font.weight: moodBtn.on ? Font.DemiBold : Font.Normal
                        }
                    }
                    onClicked: page.patch({ mood: on ? 0 : mood })
                    Controls.ToolTip.text: on ? qsTr("Clear mood") : qsTr("Mood: %1").arg(page.moodNames[index])
                    Controls.ToolTip.visible: hovered
                    Controls.ToolTip.delay: 700
                }
            }
        }
        GridLayout {
            Layout.fillWidth: true
            Layout.leftMargin: page.sideMargin
            Layout.rightMargin: page.sideMargin
            Layout.topMargin: 6
            columnSpacing: 14
            rowSpacing: 4
            columns: page.narrow ? 1 : 3
            RowLayout {
                spacing: 4
                Kirigami.Icon { source: "mark-location"; implicitWidth: 15; implicitHeight: 15; isMask: true; color: Ink.textFaint }
                MetaField {
                    id: placeField
                    Layout.preferredWidth: Kirigami.Units.gridUnit * 7
                    placeholderText: qsTr("Add a place")
                    onEditingFinished: if (text.trim() !== (page.e.location || "")) page.patch({ location: text })
                }
            }
            RowLayout {
                spacing: 4
                Kirigami.Icon { source: "weather-few-clouds-symbolic"; implicitWidth: 15; implicitHeight: 15; isMask: true; color: Ink.textFaint }
                MetaField {
                    id: weatherField
                    Layout.preferredWidth: Kirigami.Units.gridUnit * 7
                    placeholderText: qsTr("Add weather")
                    onEditingFinished: if (text.trim() !== (page.e.weather || "")) page.patch({ weather: text })
                }
            }
            RowLayout {
                Layout.fillWidth: true
                spacing: 4
                Kirigami.Icon { source: "tag"; implicitWidth: 15; implicitHeight: 15; isMask: true; color: Ink.textFaint }
                MetaField {
                    id: tagsField
                    Layout.fillWidth: true
                    Layout.minimumWidth: Kirigami.Units.gridUnit * 6
                    placeholderText: qsTr("#tags")
                    onEditingFinished: {
                        const tags = text.split(/[\s,]+/).map(t => t.replace(/^#/, "").trim()).filter(t => t)
                        if (tags.join(" ") !== (page.e.tags || []).join(" ")) page.patch({ tags: tags })
                    }
                }
            }
        }

        TitleField {
            id: titleField
            Layout.fillWidth: true
            Layout.leftMargin: page.sideMargin - leftPadding
            Layout.rightMargin: page.sideMargin
            Layout.topMargin: 14
            placeholderText: qsTr("Title (optional)")
            color: Ink.textStrong
            placeholderTextColor: Ink.textFaint
            font.pointSize: Ink.sizeTitle + Ink.pt(4)
            font.weight: Font.Bold
            source: editor.title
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
                    icon.name: ({ note: "view-pim-notes", memo: "knotes-symbolic", task: "view-task", habit: "view-calendar-day", journal: "view-pim-journal" })[modelData.section]
                    onClicked: page.window.openLink("pim://" + modelData.section + "/" + modelData.id)
                }
            }
        }
    }

    component MetaField: Controls.TextField {
        id: mf
        leftPadding: 4
        rightPadding: 4
        topPadding: 3
        bottomPadding: 3
        color: Ink.textSecondary
        placeholderTextColor: Ink.textFaint
        font.pointSize: Ink.sizeSmall + 0.5
        background: Rectangle { radius: 6; color: mf.activeFocus || mf.hovered ? Ink.field : "transparent"; border.width: mf.activeFocus ? 1 : 0; border.color: Ink.selectedRing }
    }
}
