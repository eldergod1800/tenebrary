// SPDX-License-Identifier: GPL-3.0-or-later
// Pick a day: shortcuts on top, then a month calendar where the month and
// year can be chosen directly. Emits picked("YYYY-MM-DD"), or cleared().
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls

Controls.Popup {
    id: pop
    property string selected: ""      // "YYYY-MM-DD" or ""
    property var shortcuts: []        // [{ label, date }]
    signal picked(string date)
    signal cleared()

    property int year: new Date().getFullYear()
    property int month: new Date().getMonth()   // 0–11
    property string todayIso: iso(new Date())
    readonly property int firstDay: Qt.locale().firstDayOfWeek % 7   // 0 = Sunday
    readonly property date gridStart: new Date(year, month, 1 - ((new Date(year, month, 1).getDay() - firstDay + 7) % 7))

    padding: 12
    margins: 8        // stay inside the window
    focus: true
    closePolicy: Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutside
    background: Rectangle { radius: Ink.radiusLarge; color: Ink.raised; border.width: 1; border.color: Ink.border }

    function iso(d) {
        return String(d.getFullYear()).padStart(4, "0") + "-" + String(d.getMonth() + 1).padStart(2, "0") + "-" + String(d.getDate()).padStart(2, "0")
    }
    function shift(n) {
        const d = new Date(year, month + n, 1)
        if (d.getFullYear() < yearBox.from || d.getFullYear() > yearBox.to) return
        year = d.getFullYear()
        month = d.getMonth()
    }
    function show(date) {
        const p = /^(\d{4})-(\d\d)-/.exec(date)
        year = p ? Number(p[1]) : new Date().getFullYear()
        month = p ? Number(p[2]) - 1 : new Date().getMonth()
    }
    function choose(date) { close(); picked(date) }
    onAboutToShow: { todayIso = iso(new Date()); show(selected) }

    contentItem: ColumnLayout {
        spacing: 8
        RowLayout {
            spacing: 6
            Repeater {
                model: pop.shortcuts
                delegate: InkButton {
                    required property var modelData
                    text: modelData.label
                    onClicked: pop.choose(modelData.date)
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            spacing: 4
            Controls.ToolButton { icon.name: "go-previous"; display: Controls.AbstractButton.IconOnly; text: qsTr("Previous month"); onClicked: pop.shift(-1) }
            Controls.ComboBox {
                id: monthBox
                Layout.fillWidth: true
                model: Array.from({ length: 12 }, (_, i) => Qt.locale().standaloneMonthName(i, Locale.LongFormat))
                currentIndex: pop.month
                onActivated: index => pop.month = index
                Accessible.name: qsTr("Month")
                // choosing by hand drops the binding; follow ‹ › again
                Connections { target: pop; function onMonthChanged() { monthBox.currentIndex = pop.month } }
            }
            Controls.SpinBox {
                id: yearBox
                from: 1970
                to: 2199
                editable: true
                value: pop.year
                textFromValue: v => String(v)      // no thousands separator
                valueFromText: t => Number(t) || pop.year
                onValueModified: pop.year = value
                Accessible.name: qsTr("Year")
                Connections { target: pop; function onYearChanged() { yearBox.value = pop.year } }
            }
            Controls.ToolButton { icon.name: "go-next"; display: Controls.AbstractButton.IconOnly; text: qsTr("Next month"); onClicked: pop.shift(1) }
        }
        GridLayout {
            Layout.fillWidth: true
            columns: 7
            rowSpacing: 2
            columnSpacing: 2
            Repeater {
                model: 7
                delegate: Controls.Label {
                    required property int index
                    Layout.fillWidth: true
                    Layout.preferredWidth: 38
                    horizontalAlignment: Text.AlignHCenter
                    text: Qt.locale().dayName((pop.firstDay + index) % 7, Locale.ShortFormat)
                    font.pointSize: Ink.sizeSmall
                    color: Ink.textFaint
                }
            }
            Repeater {
                model: 42
                delegate: Controls.AbstractButton {
                    id: cell
                    required property int index
                    readonly property date day: new Date(pop.gridStart.getFullYear(), pop.gridStart.getMonth(), pop.gridStart.getDate() + index)
                    readonly property string key: pop.iso(day)
                    readonly property bool inMonth: day.getMonth() === pop.month
                    readonly property bool on: key === pop.selected
                    Layout.fillWidth: true
                    Layout.preferredWidth: 38
                    implicitHeight: 32
                    hoverEnabled: true
                    text: day.getDate()
                    Accessible.name: day.toLocaleDateString(Qt.locale(), Locale.LongFormat)
                    onClicked: pop.choose(key)
                    background: Rectangle {
                        radius: Ink.radiusSmall
                        color: cell.on ? Ink.accent : cell.hovered || cell.visualFocus ? Ink.selectedNav : "transparent"
                        border.width: cell.key === pop.todayIso && !cell.on ? 1 : 0
                        border.color: Ink.accent
                    }
                    contentItem: Controls.Label {
                        text: cell.text
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                        font.weight: cell.on || cell.key === pop.todayIso ? Font.Bold : Font.Normal
                        color: cell.on ? Ink.accentInk : cell.inMonth ? Ink.text : Ink.textFaint
                        opacity: cell.inMonth || cell.on ? 1 : 0.55
                    }
                }
            }
        }
        InkButton {
            Layout.alignment: Qt.AlignRight
            visible: pop.selected !== ""
            text: qsTr("No date")
            onClicked: { pop.close(); pop.cleared() }
        }
    }
}
