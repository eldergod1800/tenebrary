// SPDX-License-Identifier: GPL-3.0-or-later
// Month calendar of to-dos: each day lists what's due (repeating tasks on
// their future dates too). Click a task to open it; click a day to pick it
// for quick add.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

ColumnLayout {
    id: cal
    required property var backend
    property date month: new Date(new Date().getFullYear(), new Date().getMonth(), 1)
    property string selected: iso(new Date())
    property string currentId: ""
    property var days: ({})
    signal openTask(string id)

    spacing: 0
    readonly property int firstDay: Qt.locale().firstDayOfWeek % 7   // 0 = Sunday
    readonly property date gridStart: {
        const d = new Date(month.getFullYear(), month.getMonth(), 1)
        d.setDate(d.getDate() - ((d.getDay() - firstDay + 7) % 7))
        return d
    }
    readonly property string todayIso: iso(new Date())

    function iso(d) {
        return d.getFullYear() + "-" + String(d.getMonth() + 1).padStart(2, "0") + "-" + String(d.getDate()).padStart(2, "0")
    }
    function dayAt(i) {
        const d = new Date(gridStart)
        d.setDate(d.getDate() + i)
        return d
    }
    function refresh() {
        days = JSON.parse(backend.tasksCalendar(iso(dayAt(0)), iso(dayAt(41))))
    }
    function shift(n) {
        month = new Date(month.getFullYear(), month.getMonth() + n, 1)
    }
    onMonthChanged: refresh()
    Component.onCompleted: refresh()

    // header: ‹ December 2026 › Today
    RowLayout {
        Layout.fillWidth: true
        Layout.margins: Kirigami.Units.smallSpacing
        Controls.ToolButton { icon.name: "go-previous"; display: Controls.AbstractButton.IconOnly; text: qsTr("Previous month"); onClicked: cal.shift(-1) }
        Kirigami.Heading {
            level: 3
            text: cal.month.toLocaleDateString(Qt.locale(), "MMMM yyyy")
            Layout.preferredWidth: Kirigami.Units.gridUnit * 9
            horizontalAlignment: Text.AlignHCenter
        }
        Controls.ToolButton { icon.name: "go-next"; display: Controls.AbstractButton.IconOnly; text: qsTr("Next month"); onClicked: cal.shift(1) }
        Item { Layout.fillWidth: true }
        Controls.Button {
            text: qsTr("Today")
            onClicked: { const n = new Date(); cal.month = new Date(n.getFullYear(), n.getMonth(), 1); cal.selected = cal.todayIso }
        }
    }

    // weekday names
    RowLayout {
        Layout.fillWidth: true
        spacing: 0
        Repeater {
            model: 7
            delegate: Controls.Label {
                required property int index
                Layout.fillWidth: true
                Layout.preferredWidth: 1
                horizontalAlignment: Text.AlignHCenter
                text: Qt.locale().dayName((cal.firstDay + index) % 7, Locale.ShortFormat)
                font: Kirigami.Theme.smallFont
                opacity: 0.7
                bottomPadding: Kirigami.Units.smallSpacing
            }
        }
    }

    GridLayout {
        Layout.fillWidth: true
        Layout.fillHeight: true
        columns: 7
        rowSpacing: 0
        columnSpacing: 0
        Repeater {
            model: 42
            delegate: Rectangle {
                id: cell
                required property int index
                readonly property date day: cal.dayAt(index)
                readonly property string key: cal.iso(day)
                readonly property bool inMonth: day.getMonth() === cal.month.getMonth()
                readonly property var items: cal.days[key] || []
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredWidth: 1
                Layout.preferredHeight: 1
                color: cal.selected === key ? Qt.alpha(Kirigami.Theme.highlightColor, 0.18)
                     : inMonth ? "transparent" : Qt.alpha(Kirigami.Theme.textColor, 0.03)
                border.width: 0.5
                border.color: Qt.alpha(Kirigami.Theme.textColor, 0.12)
                clip: true

                TapHandler { onTapped: cal.selected = cell.key }

                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 3
                    spacing: 2
                    // day number (today in a filled circle)
                    Rectangle {
                        Layout.alignment: Qt.AlignRight
                        implicitWidth: Math.max(dayNum.implicitWidth + 8, dayNum.implicitHeight + 2)
                        implicitHeight: dayNum.implicitHeight + 2
                        radius: height / 2
                        color: cell.key === cal.todayIso ? Kirigami.Theme.highlightColor : "transparent"
                        Controls.Label {
                            id: dayNum
                            anchors.centerIn: parent
                            text: cell.day.getDate()
                            font: Kirigami.Theme.smallFont
                            color: cell.key === cal.todayIso ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor
                            opacity: cell.inMonth ? 1 : 0.4
                        }
                    }
                    // up to as many tasks as fit, then "+N more"
                    readonly property int fits: Math.max(0, Math.floor((cell.height - dayNum.implicitHeight - 10) / (Kirigami.Units.gridUnit + 2)))
                    Repeater {
                        model: cell.items.slice(0, cell.items.length > parent.fits ? Math.max(0, parent.fits - 1) : parent.fits)
                        delegate: Rectangle {
                            id: chip
                            required property var modelData
                            Layout.fillWidth: true
                            implicitHeight: Kirigami.Units.gridUnit
                            radius: 3
                            color: modelData.id === cal.currentId ? Kirigami.Theme.highlightColor
                                 : Qt.alpha([Kirigami.Theme.textColor, "#3daee9", "#f67400", "#da4453"][modelData.priority || 0], modelData.repeat ? 0.10 : 0.20)
                            opacity: modelData.done ? 0.5 : 1
                            Rectangle {   // priority bar
                                width: 3; height: parent.height; radius: 1.5
                                color: [Kirigami.Theme.disabledTextColor, "#3daee9", "#f67400", "#da4453"][chip.modelData.priority || 0]
                            }
                            Controls.Label {
                                anchors.fill: parent
                                anchors.leftMargin: 6
                                verticalAlignment: Text.AlignVCenter
                                text: (chip.modelData.repeat ? "↻ " : "") + chip.modelData.title
                                font.pointSize: Kirigami.Theme.smallFont.pointSize
                                font.strikeout: chip.modelData.done
                                elide: Text.ElideRight
                                color: chip.modelData.id === cal.currentId ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor
                            }
                            HoverHandler { id: chipHover; cursorShape: Qt.PointingHandCursor }
                            TapHandler { onTapped: { cal.selected = cell.key; cal.openTask(chip.modelData.id) } }
                            Controls.ToolTip.text: (chip.modelData.time ? chip.modelData.time + "  " : "") + chip.modelData.title
                                                   + (chip.modelData.repeat ? "\n" + qsTr("(repeats)") : "")
                            Controls.ToolTip.visible: chipHover.hovered
                            Controls.ToolTip.delay: 500
                        }
                    }
                    Controls.Label {
                        readonly property int hidden: cell.items.length - Math.max(0, cell.items.length > parent.fits ? parent.fits - 1 : parent.fits)
                        visible: hidden > 0
                        text: qsTr("+%1 more").arg(hidden)
                        font: Kirigami.Theme.smallFont
                        opacity: 0.7
                        TapHandler { onTapped: cal.selected = cell.key }
                    }
                    Item { Layout.fillHeight: true }
                }
            }
        }
    }
}
