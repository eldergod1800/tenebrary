// SPDX-License-Identifier: GPL-3.0-or-later
// One important date: how long until and since, then the day, its kind,
// whether it comes every year, reminders and a description.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.Page {
    id: page
    header: InkHeader { page: page; showTitle: false }
    background: Rectangle { color: Ink.surface }
    required property var backend
    required property var window
    required property string itemId
    property var datesPage: null
    property var d: ({})
    readonly property var kinds: datesPage ? datesPage.kinds : []
    readonly property color tint: datesPage ? datesPage.kindOf(d.kind).tint : Ink.accent
    readonly property var aheadChoices: [
        { days: 0, label: qsTr("On the day") }, { days: 1, label: qsTr("1 day before") }, { days: 3, label: qsTr("3 days") },
        { days: 7, label: qsTr("1 week") }, { days: 14, label: qsTr("2 weeks") }, { days: 30, label: qsTr("30 days") }
    ]

    title: d.title || qsTr("Date")
    padding: 0
    Kirigami.ColumnView.fillWidth: true

    function reload() {
        const j = JSON.parse(backend.dateDetail(itemId))
        if (!j.id) return
        d = j
        if (!titleField.activeFocus) { titleField.text = d.title; titleField.cursorPosition = 0 } // or a long one shows its end
        if (!dateField.activeFocus) dateField.text = d.dateText
        if (!descArea.activeFocus) descArea.text = d.description
    }
    function showDate(id) {
        if (id === itemId) return
        saveText()
        itemId = id
        dateField.text = ""
        reload()
        titleField.text = d.title; titleField.cursorPosition = 0; dateField.text = d.dateText; descArea.text = d.description
    }
    function saveNow() { saveText(); reload() }
    function patch(p) {
        const ok = backend.updateDate(itemId, JSON.stringify(p))
        if (!ok) applicationWindow().showPassiveNotification(backend.lastError || qsTr("Couldn't save that."))
        reload()
        return ok
    }
    function setDay(text) {
        if (text.trim() === "" || text.trim() === d.dateText) { dateField.text = d.dateText; return }
        patch({ date: text })
        dateField.text = d.dateText
    }
    // typed text saves when it loses focus, or when the pane changes
    function saveText() {
        if (!d.id || backend.sectionOf(itemId) !== "date") return   // moved elsewhere
        const p = {}
        if (titleField.text.trim() && titleField.text.trim() !== d.title) p.title = titleField.text
        if (descArea.text.trim() !== d.description) p.description = descArea.text
        if (Object.keys(p).length) backend.updateDate(itemId, JSON.stringify(p))
        if (dateField.text.trim() && dateField.text.trim() !== d.dateText) backend.updateDate(itemId, JSON.stringify({ date: dateField.text }))
    }
    function toggleAhead(days) {
        const r = d.reminders || []
        patch({ reminders: r.indexOf(days) >= 0 ? r.filter(x => x !== days) : r.concat([days]) })
    }
    function clock(hhmm) {
        const p = (hhmm || "09:00").split(":")
        return new Date(2000, 0, 1, Number(p[0]), Number(p[1])).toLocaleTimeString(Qt.locale(), Locale.ShortFormat)
    }
    function close() { if (datesPage) Qt.callLater(datesPage.open, ""); else page.Kirigami.PageStack.pop() }

    Component.onCompleted: reload()
    Component.onDestruction: saveText()
    Connections {
        target: page.backend
        function onAboutToLock() { page.saveText() }
        function onRevisionChanged() { reloadTimer.restart() }
    }
    Timer { id: reloadTimer; interval: 250; onTriggered: page.reload() }
    Timer { interval: 60000; repeat: true; running: true; onTriggered: page.reload() }

    actions: [
        Kirigami.Action {
            icon.name: "window-close"
            text: qsTr("Close")
            displayHint: Kirigami.DisplayHint.IconOnly
            tooltip: qsTr("Close this pane")
            onTriggered: { page.saveText(); page.close() }
        },
        Kirigami.Action {
            icon.name: "edit-delete"
            text: qsTr("Move to trash")
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: { page.saveText(); page.backend.deleteItem(page.itemId); page.close() }
        }
    ]

    component Caption: Controls.Label {
        color: Ink.textFaint
        font.pointSize: Ink.sizeLabel
        font.weight: Font.DemiBold
        font.letterSpacing: 0.6
    }
    component Tile: Rectangle {
        property string label
        default property alias content: box.data
        Layout.fillWidth: true
        Layout.fillHeight: true
        implicitHeight: box.implicitHeight + 34
        radius: Ink.radiusSmall + 2
        color: Ink.raised
        Caption { x: 12; y: 10; text: parent.label.toUpperCase() }
        ColumnLayout { id: box; anchors { left: parent.left; right: parent.right; top: parent.top; leftMargin: 12; rightMargin: 12; topMargin: 27 } spacing: 6 }
    }
    // a big count with the same time put in other ways
    component Count: Rectangle {
        id: cnt
        property string label
        property string big
        property var lines: []
        Layout.fillWidth: true
        Layout.fillHeight: true
        implicitHeight: countBox.implicitHeight + 28
        radius: Ink.radiusLarge
        color: Qt.alpha(page.tint, 0.12)
        border.width: 1
        border.color: Qt.alpha(page.tint, 0.4)
        ColumnLayout {
            id: countBox
            anchors { left: parent.left; right: parent.right; top: parent.top; margins: 14 }
            spacing: 2
            Caption { text: cnt.label.toUpperCase() }
            Controls.Label { Layout.fillWidth: true; text: cnt.big; color: Ink.textStrong; font.pointSize: 18; font.weight: Font.Bold; wrapMode: Text.Wrap }
            Repeater {
                model: cnt.lines
                delegate: Controls.Label { required property string modelData; Layout.fillWidth: true; text: modelData; color: Ink.textSecondary; wrapMode: Text.Wrap }
            }
        }
    }

    Controls.ScrollView {
        id: scroller
        anchors.fill: parent
        contentWidth: availableWidth
        Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff
        ColumnLayout {
            width: Math.min(scroller.availableWidth, 860)
            spacing: 0

            Controls.TextField {
                id: titleField
                Layout.fillWidth: true
                Layout.leftMargin: 20 - leftPadding
                Layout.rightMargin: 20
                Layout.topMargin: 4
                placeholderText: qsTr("What the date is for")
                color: Ink.textStrong
                placeholderTextColor: Ink.textFaint
                font.pointSize: 16
                font.weight: Font.Bold
                background: null
                onEditingFinished: page.saveText()
            }

            GridLayout {
                Layout.fillWidth: true
                Layout.leftMargin: 20
                Layout.rightMargin: 20
                Layout.topMargin: 10
                columns: width > 460 ? 2 : 1
                columnSpacing: 8
                rowSpacing: 8
                Count {
                    visible: !!page.d.next
                    label: qsTr("Until")
                    big: !page.d.next ? "" : page.d.next.days === 0 ? qsTr("Today") : page.d.next.days === 1 ? qsTr("1 day") : qsTr("%1 days").arg(Number(page.d.next.days).toLocaleString(Qt.locale(), "f", 0))
                    lines: !page.d.next ? [] : [page.d.next.dateText + (page.d.next.years ? " · " + page.d.next.years : "")]
                        .concat(page.d.next.days >= 7 ? [page.d.next.weeks] : []).concat(page.d.next.days >= 31 ? [page.d.next.calendar] : [])
                }
                Count {
                    visible: !!page.d.since
                    label: qsTr("Since")
                    big: page.d.since ? page.d.since.calendar : ""
                    lines: !page.d.since ? [] : [page.d.since.daysText].concat(page.d.since.days >= 7 ? [page.d.since.weeks] : []).concat(page.d.since.days >= 31 ? [page.d.since.months] : [])
                }
            }

            GridLayout {
                Layout.fillWidth: true
                Layout.leftMargin: 20
                Layout.rightMargin: 20
                Layout.topMargin: 14
                columns: width > 440 ? 2 : 1
                columnSpacing: 8
                rowSpacing: 8
                Tile {
                    label: qsTr("Date")
                    RowLayout {
                        Layout.fillWidth: true
                        Controls.TextField {
                            id: dateField
                            Layout.fillWidth: true
                            placeholderText: qsTr("3/14/1958 or March 14")
                            color: Ink.text
                            onAccepted: page.setDay(text)
                            onActiveFocusChanged: if (!activeFocus) page.setDay(text)
                        }
                        Controls.ToolButton {
                            icon.name: "view-calendar"
                            display: Controls.AbstractButton.IconOnly
                            text: qsTr("Pick a day")
                            Controls.ToolTip.text: text
                            Controls.ToolTip.visible: hovered
                            onClicked: picker.open()
                            DatePickerPopup {
                                id: picker
                                y: parent.height
                                selected: page.d.date || ""
                                onPicked: date => { picker.close(); page.patch({ date: date }); dateField.text = page.d.dateText }
                            }
                        }
                    }
                    Controls.Label { Layout.fillWidth: true; text: qsTr("Leave out the year if you don't know it."); color: Ink.textFaint; font.pointSize: Ink.sizeSmall; wrapMode: Text.Wrap }
                }
                Tile {
                    label: qsTr("Kind")
                    Controls.ComboBox {
                        Layout.fillWidth: true
                        model: page.kinds.map(k => k.one)
                        currentIndex: Math.max(0, page.kinds.findIndex(k => k.key === page.d.kind))
                        onActivated: index => page.patch({ kind: page.kinds[index].key })
                    }
                    Controls.CheckBox {
                        text: qsTr("Comes every year")
                        enabled: !page.d.noYear
                        checked: !!page.d.yearly
                        onToggled: { page.patch({ yearly: checked }); checked = Qt.binding(() => !!page.d.yearly) }
                    }
                }
            }
            Tile {
                Layout.fillHeight: false
                Layout.leftMargin: 20
                Layout.rightMargin: 20
                Layout.topMargin: 8
                label: qsTr("Remind me")
                Flow {
                    Layout.fillWidth: true
                    spacing: 6
                    Repeater {
                        // the usual ones, and any other this date has
                        model: page.aheadChoices.concat((page.d.reminders || []).filter(r => !page.aheadChoices.some(c => c.days === r)).map(r => ({ days: r, label: qsTr("%1 days").arg(r) })))
                        delegate: InkButton {
                            required property var modelData
                            readonly property bool on: (page.d.reminders || []).indexOf(modelData.days) >= 0
                            accent: on
                            text: modelData.label
                            Accessible.checkable: true
                            Accessible.checked: on
                            onClicked: page.toggleAhead(modelData.days)
                        }
                    }
                }
                RowLayout {
                    visible: (page.d.reminders || []).length > 0
                    Controls.Label { text: qsTr("at"); color: Ink.textMuted }
                    InkButton {
                        id: timeButton
                        text: page.clock(page.d.time)
                        icon.name: "clock"
                        onClicked: timePicker.open()
                        TimePickerPopup {
                            id: timePicker
                            y: parent.height
                            selected: page.d.time || ""
                            onPicked: time => page.patch({ time: time })
                            onCleared: page.patch({ time: "09:00" })
                        }
                    }
                }
            }

            Caption { Layout.leftMargin: 20; Layout.topMargin: 16; text: qsTr("DESCRIPTION") }
            Controls.TextArea {
                id: descArea
                Layout.fillWidth: true
                Layout.leftMargin: 20
                Layout.rightMargin: 20
                Layout.topMargin: 6
                Layout.bottomMargin: 24
                Layout.minimumHeight: 110
                wrapMode: TextEdit.Wrap
                textFormat: TextEdit.PlainText
                placeholderText: qsTr("Anything worth remembering: gift ideas, how it happened, who was there…")
                color: Ink.textBody
                placeholderTextColor: Ink.textFaint
                background: Rectangle { radius: Ink.radiusSmall; color: Ink.field; border.width: 1; border.color: descArea.activeFocus ? Ink.selectedRing : Ink.line }
                onActiveFocusChanged: if (!activeFocus) page.saveText()
            }
        }
    }
}
