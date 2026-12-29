// SPDX-License-Identifier: GPL-3.0-or-later
// Journal: views and a month calendar (sidebar) | entries, newest first,
// grouped by month | the open entry (JournalEntryPage, next column).
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.Page {
    id: page
    required property var backend
    required property var window
    property string openId: ""
    property string currentId: ""
    // "all" | "onthisday" | "starred" | "day:YYYY-MM-DD" | "month:YYYY-MM"
    property string scope: "all"
    property var overview: ({})
    property var entries: []
    // the sidebar calendar's month, "YYYY-MM"
    property string calMonth: isoDay(new Date()).slice(0, 7)
    property var calDays: ({})

    readonly property var views: [
        { key: "all", label: qsTr("Timeline"), icon: "view-list-text" },
        { key: "onthisday", label: qsTr("On this day"), icon: "view-calendar-day" },
        { key: "starred", label: qsTr("Starred"), icon: "starred-symbolic" }
    ]
    // mood 1–5
    readonly property var moodColors: [Ink.danger, Ink.warning, Ink.textFaint, Ink.success, Ink.accent]
    readonly property var moodNames: [qsTr("Awful"), qsTr("Bad"), qsTr("Okay"), qsTr("Good"), qsTr("Great")]

    function isoDay(d) {
        return d.getFullYear() + "-" + String(d.getMonth() + 1).padStart(2, "0") + "-" + String(d.getDate()).padStart(2, "0")
    }
    function dateOf(iso) { return new Date(iso + "T12:00:00") }
    // n with the right word (no translation catalog is loaded, so qsTr's %n plurals don't resolve)
    function plural(n, one, many) { return n + " " + (n === 1 ? one : many) }


    title: scope.startsWith("day:") ? dateOf(scope.slice(4)).toLocaleDateString(Qt.locale(), "MMMM d, yyyy")
         : scope.startsWith("month:") ? dateOf(scope.slice(6) + "-01").toLocaleDateString(Qt.locale(), "MMMM yyyy")
         : (views.find(v => v.key === scope) || {}).label || qsTr("Journal")
    padding: 0
    readonly property PaneWidth paneWidth: PaneWidth {
        of: page
        minimum: 380
        maximum: 640
        preferred: 480
        least: 320
    }

    function refresh() {
        const y = list.contentY
        overview = JSON.parse(backend.journalOverview())
        entries = JSON.parse(backend.listJournal(scope, search.text))
        calDays = JSON.parse(backend.journalDays(calMonth))
        list.contentY = y
    }
    onScopeChanged: refresh()
    onCalMonthChanged: calDays = JSON.parse(backend.journalDays(calMonth))

    function open(id) {
        currentId = id
        const dp = pageStack.depth > 1 ? pageStack.get(1) : null
        if (id && dp && dp.showEntry) {
            dp.showEntry(id)
            return
        }
        while (pageStack.depth > 1)
            pageStack.pop()
        if (id)
            pageStack.push(Qt.resolvedUrl("JournalEntryPage.qml"), { backend: backend, window: window, itemId: id, journalPage: page })
    }

    // A new entry: on the day being looked at, else today.
    function write() {
        const day = scope.startsWith("day:") ? scope.slice(4) : ""
        const id = backend.createJournalEntry(day)
        if (!id) { applicationWindow().showPassiveNotification(backend.lastError); return }
        if (scope !== "all" && !scope.startsWith("day:")) scope = "all"
        refresh()
        open(id)
        Qt.callLater(() => { if (pageStack.depth > 1) pageStack.get(1).startWriting() })
    }

    function shiftMonth(n) {
        const d = dateOf(calMonth + "-01")
        d.setMonth(d.getMonth() + n)
        calMonth = isoDay(d).slice(0, 7)
    }

    Connections {
        target: page.backend
        function onRevisionChanged() { refreshTimer.restart() }
    }
    Timer { id: refreshTimer; interval: 200; onTriggered: page.refresh() }

    Component.onCompleted: {
        refresh()
        if (openId) open(openId)
    }

    property Component sidebarContent: Component {
        ColumnLayout {
            spacing: 2
            SectionLabel { text: qsTr("Views") }
            Repeater {
                model: page.views
                delegate: NavItem {
                    required property var modelData
                    Layout.fillWidth: true
                    text: modelData.label
                    iconName: modelData.icon
                    selected: page.scope === modelData.key
                    count: modelData.key === "all" ? "" : ((page.overview[modelData.key === "onthisday" ? "onThisDay" : "starred"] || 0) > 0
                           ? String(page.overview[modelData.key === "onthisday" ? "onThisDay" : "starred"]) : "")
                    onClicked: page.scope = modelData.key
                }
            }
            SectionLabel { text: qsTr("Calendar") }
            // month calendar: dots on days with entries (mood-colored)
            ColumnLayout {
                Layout.fillWidth: true
                Layout.leftMargin: 6
                Layout.rightMargin: 6
                spacing: 4
                RowLayout {
                    Layout.fillWidth: true
                    Controls.ToolButton { icon.name: "go-previous"; display: Controls.AbstractButton.IconOnly; text: qsTr("Previous month"); flat: true; implicitWidth: Ink.px(26); implicitHeight: Ink.px(26); onClicked: page.shiftMonth(-1) }
                    Controls.AbstractButton {
                        Layout.fillWidth: true
                        hoverEnabled: true
                        text: page.dateOf(page.calMonth + "-01").toLocaleDateString(Qt.locale(), "MMMM yyyy")
                        contentItem: Controls.Label {
                            text: parent.text
                            horizontalAlignment: Text.AlignHCenter
                            color: page.scope === "month:" + page.calMonth ? Ink.selectedText : parent.hovered ? Ink.text : Ink.textSecondary
                            font.weight: Font.DemiBold
                        }
                        onClicked: page.scope = "month:" + page.calMonth
                        Controls.ToolTip.text: qsTr("Show this month's entries")
                        Controls.ToolTip.visible: hovered
                        Controls.ToolTip.delay: 600
                    }
                    Controls.ToolButton { icon.name: "go-next"; display: Controls.AbstractButton.IconOnly; text: qsTr("Next month"); flat: true; implicitWidth: Ink.px(26); implicitHeight: Ink.px(26); onClicked: page.shiftMonth(1) }
                }
                GridLayout {
                    id: calGrid
                    Layout.fillWidth: true
                    columns: 7
                    columnSpacing: 0
                    rowSpacing: 0
                    readonly property var first: page.dateOf(page.calMonth + "-01")
                    readonly property int lead: (first.getDay() - Ink.firstDay + 7) % 7
                    readonly property int days: new Date(first.getFullYear(), first.getMonth() + 1, 0).getDate()
                    Repeater {
                        model: 7
                        delegate: Controls.Label {
                            required property int index
                            Layout.fillWidth: true
                            horizontalAlignment: Text.AlignHCenter
                            text: Qt.locale().dayName((Ink.firstDay + index) % 7, Locale.NarrowFormat)
                            color: Ink.textFaint
                            font.pointSize: Ink.sizeLabel
                        }
                    }
                    Repeater {
                        model: calGrid.lead + calGrid.days
                        delegate: Controls.AbstractButton {
                            id: dayCell
                            required property int index
                            readonly property int dayNo: index - calGrid.lead + 1
                            readonly property string iso: page.calMonth + "-" + String(dayNo).padStart(2, "0")
                            readonly property var info: page.calDays[iso]
                            readonly property bool isToday: iso === page.isoDay(new Date())
                            readonly property bool on: page.scope === "day:" + iso
                            Layout.fillWidth: true
                            implicitHeight: Ink.px(28)
                            enabled: dayNo >= 1
                            opacity: dayNo >= 1 ? 1 : 0
                            hoverEnabled: true
                            background: Rectangle {
                                anchors.centerIn: parent
                                width: Ink.px(26); height: Ink.px(26); radius: 7
                                color: dayCell.on ? Ink.selectedNav : dayCell.hovered ? Ink.hover : "transparent"
                                border.width: dayCell.isToday ? 1 : 0
                                border.color: Ink.accent
                            }
                            contentItem: Item {
                                Controls.Label {
                                    anchors.centerIn: parent
                                    anchors.verticalCenterOffset: -2
                                    text: dayCell.dayNo
                                    color: dayCell.info ? Ink.text : Ink.textFaint
                                    font.pointSize: Ink.sizeSmall
                                    font.weight: dayCell.info ? Font.DemiBold : Font.Normal
                                }
                                Rectangle {
                                    visible: !!dayCell.info
                                    anchors.horizontalCenter: parent.horizontalCenter
                                    anchors.bottom: parent.bottom
                                    anchors.bottomMargin: 2
                                    width: 5; height: 5; radius: 2.5
                                    color: dayCell.info && dayCell.info.mood > 0 ? page.moodColors[dayCell.info.mood - 1] : Ink.accent
                                }
                            }
                            onClicked: page.scope = "day:" + iso
                            Controls.ToolTip.text: info ? page.plural(info.count, qsTr("entry"), qsTr("entries")) : ""
                            Controls.ToolTip.visible: hovered && !!info
                            Controls.ToolTip.delay: 500
                        }
                    }
                }
            }
            Item { Layout.fillHeight: true }
        }
    }

    Rectangle {
        anchors.fill: parent
        color: Ink.list
        HeaderBand {}
        ColumnLayout {
            anchors.fill: parent
            anchors.leftMargin: 18
            anchors.rightMargin: 18
            spacing: 10
            RowLayout {
                Layout.fillWidth: true
                Layout.leftMargin: 4
                Layout.preferredHeight: Ink.bandHeight
                Layout.bottomMargin: 4
                spacing: 12
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 0
                    Controls.Label {
                        Layout.fillWidth: true
                        text: page.title
                        color: Ink.bandText
                        font.pointSize: Ink.sizeHeading
                        font.weight: Font.Bold
                        elide: Text.ElideRight
                    }
                    Controls.Label {
                        Layout.fillWidth: true
                        text: {
                            const parts = []
                            const o = page.overview
                            if (o.streak > 0) parts.push(qsTr("%1-day streak").arg(o.streak))
                            if (o.thisMonth > 0) parts.push(qsTr("%1 this month").arg(o.thisMonth))
                            parts.push(page.plural(o.all || 0, qsTr("entry"), qsTr("entries")))
                            return parts.join(" · ")
                        }
                        color: Ink.bandMuted
                        elide: Text.ElideRight
                    }
                }
                InkButton {
                    icon.name: "document-edit"
                    accent: true
                    text: page.scope.startsWith("day:") && page.scope.slice(4) !== page.isoDay(new Date()) ? qsTr("Write for this day")
                        : page.overview.wroteToday ? qsTr("New entry") : qsTr("Write today")
                    onClicked: page.write()
                }
                Controls.ToolButton {
                    icon.name: "overflow-menu"
                    display: Controls.AbstractButton.IconOnly
                    text: qsTr("More")
                    onClicked: moreMenu.popup()
                    Controls.Menu {
                        id: moreMenu
                        Controls.MenuItem { text: qsTr("Export journal…"); icon.name: "document-export"; onTriggered: exportDialog.open() }
                    }
                }
            }
            Kirigami.SearchField {
                id: search
                Layout.fillWidth: true
                placeholderText: qsTr("Search the journal…")
                onTextChanged: page.refresh()
            }
            ListView {
                id: list
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                spacing: 4
                boundsBehavior: Flickable.StopAtBounds
                model: page.entries
                Controls.ScrollBar.vertical: Controls.ScrollBar { id: listBar }
                delegate: ColumnLayout {
                    id: box
                    required property var modelData
                    required property int index
                    width: ListView.view.width - (listBar.size < 1 ? listBar.width + 4 : 0)
                    spacing: 4
                    readonly property string month: modelData.date.slice(0, 7)
                    readonly property bool firstOfMonth: index === 0 || page.entries[index - 1].date.slice(0, 7) !== month
                    Controls.Label {
                        visible: box.firstOfMonth && !page.scope.startsWith("day:")
                        Layout.leftMargin: 4
                        Layout.topMargin: box.index === 0 ? 2 : 12
                        text: page.dateOf(box.modelData.date).toLocaleDateString(Qt.locale(), "MMMM yyyy").toUpperCase()
                        color: Ink.textMuted
                        font.pointSize: Ink.sizeSmall
                        font.weight: Font.DemiBold
                        font.letterSpacing: 0.6
                    }
                    EntryCard {
                        Layout.fillWidth: true
                        entry: box.modelData
                    }
                }
                Kirigami.PlaceholderMessage {
                    anchors.centerIn: parent
                    width: parent.width - Kirigami.Units.gridUnit * 2
                    visible: list.count === 0
                    icon.name: "view-pim-journal"
                    text: search.text ? qsTr("No entries match")
                        : page.scope === "onthisday" ? qsTr("Nothing from this day in earlier years")
                        : page.scope === "starred" ? qsTr("No starred entries")
                        : page.scope.startsWith("day:") || page.scope.startsWith("month:") ? qsTr("No entries then")
                        : qsTr("Your journal is empty")
                    explanation: page.scope === "all" && !search.text ? qsTr("Press “Write today” to start.")
                        : page.scope === "onthisday" ? qsTr("Entries written on %1 in past years show up here.").arg(new Date().toLocaleDateString(Qt.locale(), "MMMM d")) : ""
                }
            }
        }
    }

    component EntryCard: Controls.ItemDelegate {
        id: card
        required property var entry
        readonly property bool selected: entry.id === page.currentId
        hoverEnabled: true
        leftPadding: 12
        rightPadding: 12
        topPadding: 10
        bottomPadding: 10
        onClicked: page.open(entry.id)
        TapHandler {
            acceptedButtons: Qt.RightButton
            onTapped: itemMenu.popupFor(card.entry)
        }
        background: Rectangle {
            radius: Ink.radiusLarge
            color: card.selected ? Ink.selected : card.hovered ? Ink.hover : Qt.alpha(Ink.surface, 0.6)
            border.width: card.selected ? 1 : 0
            border.color: Ink.selectedRing
        }
        contentItem: RowLayout {
            spacing: 14
            // the day
            ColumnLayout {
                Layout.alignment: Qt.AlignTop
                Layout.preferredWidth: Ink.px(40)
                spacing: -2
                Controls.Label {
                    Layout.alignment: Qt.AlignHCenter
                    text: page.dateOf(card.entry.date).toLocaleDateString(Qt.locale(), "ddd").toUpperCase()
                    color: Ink.textFaint
                    font.pointSize: Ink.sizeLabel
                    font.weight: Font.DemiBold
                }
                Controls.Label {
                    Layout.alignment: Qt.AlignHCenter
                    text: page.dateOf(card.entry.date).getDate()
                    color: Ink.textStrong
                    font.pointSize: Ink.sizeHeading
                    font.weight: Font.Bold
                }
                Rectangle {
                    visible: card.entry.mood > 0
                    Layout.alignment: Qt.AlignHCenter
                    Layout.topMargin: 4
                    implicitWidth: Ink.px(18); implicitHeight: 4; radius: 2
                    color: card.entry.mood > 0 ? page.moodColors[card.entry.mood - 1] : "transparent"
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 3
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 6
                    Controls.Label {
                        Layout.fillWidth: true
                        text: card.entry.title || (card.entry.preview[0] || qsTr("Empty entry"))
                        color: card.entry.title || card.entry.preview[0] ? Ink.text : Ink.textFaint
                        font.weight: Font.DemiBold
                        elide: Text.ElideRight
                    }
                    Kirigami.Icon {
                        visible: card.entry.starred
                        source: "starred-symbolic"
                        implicitWidth: 14; implicitHeight: 14
                        isMask: true
                        color: Ink.warning
                    }
                    Controls.Label {
                        visible: page.scope === "onthisday"
                        text: card.entry.yearsAgo === 1 ? qsTr("a year ago") : qsTr("%1 years ago").arg(card.entry.yearsAgo)
                        color: Ink.accentSoft
                        font.pointSize: Ink.sizeSmall
                    }
                }
                Controls.Label {
                    Layout.fillWidth: true
                    visible: text !== ""
                    text: (card.entry.title ? card.entry.preview : card.entry.preview.slice(1)).slice(0, 2).join("  ")
                    color: Ink.textMuted
                    wrapMode: Text.Wrap
                    maximumLineCount: 2
                    elide: Text.ElideRight
                }
                Flow {
                    Layout.fillWidth: true
                    spacing: 10
                    Meta { visible: !!card.entry.time; icon: "chronometer"; text: Ink.time(card.entry.time) }
                    Meta { visible: card.entry.mood > 0; icon: ""; text: card.entry.moodLabel; tint: card.entry.mood > 0 ? page.moodColors[card.entry.mood - 1] : Ink.textFaint }
                    Meta { visible: !!card.entry.location; icon: "mark-location"; text: card.entry.location }
                    Meta { visible: !!card.entry.weather; icon: "weather-few-clouds-symbolic"; text: card.entry.weather }
                    Meta { visible: card.entry.images; icon: "view-preview"; text: "" }
                    Meta { visible: card.entry.words > 0; icon: ""; text: page.plural(card.entry.words, qsTr("word"), qsTr("words")) }
                    Repeater {
                        model: card.entry.tags || []
                        delegate: Meta { required property string modelData; icon: ""; text: "#" + modelData }
                    }
                }
            }
        }
    }

    component Meta: RowLayout {
        property string icon
        property alias text: lbl.text
        property color tint: Ink.textFaint
        spacing: 3
        Kirigami.Icon {
            visible: parent.icon !== ""
            source: parent.icon
            implicitWidth: 13
            implicitHeight: implicitWidth
            isMask: true
            color: parent.tint
        }
        Controls.Label { id: lbl; visible: text !== ""; font.pointSize: Ink.sizeSmall; color: parent.tint }
    }

    property alias itemMenu: itemMenu
    ItemMenu { id: itemMenu; host: page }

    ExportDialog {
        id: exportDialog
        backend: page.backend
        section: "journal"
        onFinished: message => applicationWindow().showPassiveNotification(message, "long")
    }
}
