// SPDX-License-Identifier: GPL-3.0-or-later
// Pick a time: common ones on top, then hour, minute and (12-hour) AM/PM.
// Emits picked("HH:MM", 24-hour), or cleared().
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls

Controls.Popup {
    id: pop
    property string selected: ""      // "HH:MM" or ""
    signal picked(string time)
    signal cleared()

    padding: 12
    margins: 8        // stay inside the window
    focus: true
    closePolicy: Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutside
    background: Rectangle { radius: Ink.radiusLarge; color: Ink.raised; border.width: 1; border.color: Ink.border }

    function show(time) {
        const p = /^(\d\d):(\d\d)/.exec(time)
        // nothing set yet: start at the next full hour
        const h = p ? Number(p[1]) : (new Date().getHours() + 1) % 24
        hourBox.currentIndex = Ink.clock24 ? h : (h + 11) % 12
        minuteBox.value = p ? Number(p[2]) : 0
        halfBox.currentIndex = h < 12 ? 0 : 1
    }
    function current() {
        const h = Ink.clock24 ? hourBox.currentIndex : (hourBox.currentIndex + 1) % 12 + (halfBox.currentIndex === 1 ? 12 : 0)
        return String(h).padStart(2, "0") + ":" + String(minuteBox.value).padStart(2, "0")
    }
    function hourText(i) { return Ink.clock24 ? String(i).padStart(2, "0") : String(i + 1) }
    function choose(time) { close(); picked(time) }
    onAboutToShow: show(selected)

    contentItem: ColumnLayout {
        spacing: 10
        RowLayout {
            spacing: 6
            Repeater {
                model: [{ label: Ink.time("09:00"), time: "09:00" }, { label: qsTr("Noon"), time: "12:00" },
                        { label: Ink.time("17:00"), time: "17:00" }, { label: Ink.time("20:00"), time: "20:00" }]
                delegate: InkButton {
                    required property var modelData
                    text: modelData.label
                    onClicked: pop.choose(modelData.time)
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            spacing: 6
            Controls.ComboBox {
                id: hourBox
                Layout.fillWidth: true
                Layout.preferredWidth: Ink.px(70)
                model: Ink.clock24 ? 24 : 12
                displayText: pop.hourText(currentIndex)
                delegate: Controls.ItemDelegate {
                    required property int index
                    width: ListView.view ? ListView.view.width : implicitWidth
                    text: pop.hourText(index)
                    highlighted: hourBox.highlightedIndex === index
                }
                Accessible.name: qsTr("Hour")
            }
            Controls.Label { text: ":"; color: Ink.text }
            Controls.SpinBox {
                id: minuteBox
                Layout.fillWidth: true
                from: 0
                to: 59
                stepSize: 5
                editable: true
                wrap: true
                textFromValue: v => String(v).padStart(2, "0")
                valueFromText: t => Number(t) || 0
                Accessible.name: qsTr("Minute")
            }
            Controls.ComboBox {
                id: halfBox
                visible: !Ink.clock24
                Layout.fillWidth: true
                Layout.preferredWidth: Ink.px(70)
                model: [qsTr("AM"), qsTr("PM")]
                Accessible.name: qsTr("AM or PM")
            }
        }
        RowLayout {
            Layout.fillWidth: true
            InkButton {
                visible: pop.selected !== ""
                text: qsTr("No time")
                onClicked: { pop.close(); pop.cleared() }
            }
            Item { Layout.fillWidth: true }
            InkButton {
                accent: true
                text: qsTr("Set time")
                onClicked: pop.choose(pop.current())
            }
        }
    }
}
