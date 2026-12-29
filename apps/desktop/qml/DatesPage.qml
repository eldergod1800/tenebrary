// SPDX-License-Identifier: GPL-3.0-or-later
// Important dates: views (sidebar) | dates with how long until and since |
// the selected one (DateDetailPage, the next column in the page stack).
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
    // "all" | "soon" | a kind
    property string scope: "all"
    property var overview: ({})
    property var dates: []

    readonly property var kinds: [
        { key: "birthday", label: qsTr("Birthdays"), one: qsTr("Birthday"), icon: "view-calendar-birthday", tint: Ink.warning },
        { key: "anniversary", label: qsTr("Anniversaries"), one: qsTr("Anniversary"), icon: "emblem-favorite-symbolic", tint: Ink.plum },
        { key: "death", label: qsTr("In memory"), one: qsTr("In memory"), icon: "weather-clear-night-symbolic", tint: Ink.info },
        { key: "event", label: qsTr("Other dates"), one: qsTr("Other"), icon: "view-calendar-day", tint: Ink.success }
    ]
    readonly property var views: [
        { key: "all", label: qsTr("All dates"), icon: "view-list-details" },
        { key: "soon", label: qsTr("Next 30 days"), icon: "go-jump-today" }
    ].concat(kinds)
    function kindOf(key) { return kinds.find(k => k.key === key) || kinds[3] }

    title: (views.find(v => v.key === scope) || views[0]).label
    padding: 0
    readonly property PaneWidth paneWidth: PaneWidth {
        of: page
        minimum: 420
        maximum: 720
        preferred: 560
        least: 320
    }

    function refresh() {
        const y = list.contentY
        overview = JSON.parse(backend.dateOverview())
        dates = JSON.parse(backend.listDates(scope, search.text))
        list.contentY = y
    }
    onScopeChanged: refresh()

    function open(id) {
        currentId = id
        const dp = pageStack.depth > 1 ? pageStack.get(1) : null
        if (id && dp && dp.showDate) {
            dp.showDate(id)
            return
        }
        while (pageStack.depth > 1)
            pageStack.pop()
        if (id)
            pageStack.push(Qt.resolvedUrl("DateDetailPage.qml"), { backend: backend, window: window, itemId: id, datesPage: page })
    }
    function add() {
        if (!quick.text.trim()) return
        const id = backend.createDate(quick.text)
        if (!id) { applicationWindow().showPassiveNotification(backend.lastError); return }
        quick.text = ""
        scope = "all"
        refresh()
        open(id)
    }

    Connections {
        target: page.backend
        function onRevisionChanged() { refreshTimer.restart() }
    }
    Timer { id: refreshTimer; interval: 150; onTriggered: page.refresh() }
    // a new day moves every count along
    Timer { interval: 60000; repeat: true; running: true; onTriggered: page.refresh() }

    Component.onCompleted: {
        refresh()
        if (openId) open(openId)
        quick.forceActiveFocus()
    }

    property alias itemMenu: itemMenu
    ItemMenu { id: itemMenu; host: page }

    ExportDialog {
        id: exportDialog
        backend: page.backend
        section: "date"
        onFinished: message => applicationWindow().showPassiveNotification(message, "long")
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
                    count: (page.overview[modelData.key] || 0) > 0 ? String(page.overview[modelData.key]) : ""
                    onClicked: page.scope = modelData.key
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
                Controls.Label {
                    text: page.title
                    color: Ink.bandText
                    font.pointSize: Ink.sizeHeading
                    font.weight: Font.Bold
                }
                Controls.Label {
                    Layout.fillWidth: true
                    text: new Date().toLocaleDateString(Qt.locale(), "dddd, MMMM d")
                    color: Ink.bandMuted
                    elide: Text.ElideRight
                }
                Controls.ToolButton {
                    icon.name: "overflow-menu"
                    display: Controls.AbstractButton.IconOnly
                    text: qsTr("More")
                    onClicked: moreMenu.popup()
                    Controls.Menu {
                        id: moreMenu
                        Controls.MenuItem { text: qsTr("Export dates…"); icon.name: "document-export"; onTriggered: exportDialog.open() }
                    }
                }
            }
            Controls.TextField {
                id: quick
                Layout.fillWidth: true
                leftPadding: 40
                rightPadding: 14
                topPadding: 11
                bottomPadding: 11
                color: Ink.text
                placeholderTextColor: Ink.textFaint
                placeholderText: qsTr("Add a date — e.g. “Mom's birthday 3/14/1958”")
                background: Rectangle {
                    radius: Ink.radiusLarge
                    color: Ink.field
                    border.width: 1
                    border.color: quick.activeFocus ? Ink.selectedRing : Ink.line
                    Kirigami.Icon {
                        x: 14
                        anchors.verticalCenter: parent.verticalCenter
                        source: "list-add"
                        isMask: true
                        color: Ink.accent
                        implicitWidth: 16
                        implicitHeight: 16
                    }
                }
                onAccepted: page.add()
            }
            Kirigami.SearchField {
                id: search
                Layout.fillWidth: true
                visible: (page.overview.all || 0) > 6 || text !== ""
                placeholderText: qsTr("Search dates…")
                onTextChanged: page.refresh()
            }
            ListView {
                id: list
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                spacing: 8
                boundsBehavior: Flickable.StopAtBounds
                model: page.dates
                Controls.ScrollBar.vertical: Controls.ScrollBar { id: listBar }
                delegate: Controls.AbstractButton {
                    id: row
                    required property var modelData
                    readonly property var kind: page.kindOf(modelData.kind)
                    readonly property bool selected: modelData.id === page.currentId
                    width: ListView.view.width - (listBar.size < 1 ? listBar.width + 4 : 0)
                    hoverEnabled: true
                    padding: 14
                    Accessible.name: modelData.title + ", " + (modelData.next ? modelData.next.text : modelData.since ? modelData.since.calendar + " ago" : "")
                    onClicked: page.open(modelData.id)
                    TapHandler {
                        acceptedButtons: Qt.RightButton
                        onTapped: itemMenu.popupFor(row.modelData)
                    }
                    background: Rectangle {
                        radius: Ink.radiusLarge
                        color: row.selected ? Ink.selected : Ink.surface
                        border.width: 1
                        border.color: row.selected ? Ink.selectedRing : row.hovered || row.visualFocus ? Ink.accent : Ink.line
                    }
                    contentItem: RowLayout {
                        spacing: 14
                        // the number that matters: days until, else days since
                        Rectangle {
                            Layout.preferredWidth: Ink.px(78)
                            Layout.preferredHeight: Ink.px(58)
                            radius: Ink.radiusSmall + 2
                            color: Qt.alpha(row.kind.tint, 0.15)
                            ColumnLayout {
                                anchors.centerIn: parent
                                spacing: 0
                                Controls.Label {
                                    Layout.alignment: Qt.AlignHCenter
                                    readonly property var c: row.modelData.next || row.modelData.since
                                    text: !c || c.days === 0 ? qsTr("Today") : Number(c.days).toLocaleString(Qt.locale(), "f", 0)
                                    color: row.kind.tint
                                    font.pointSize: Ink.pt(text.length > 5 ? 12 : 15)
                                    font.weight: Font.Bold
                                }
                                Controls.Label {
                                    Layout.alignment: Qt.AlignHCenter
                                    visible: text !== ""
                                    text: row.modelData.next ? (row.modelData.next.days === 0 ? "" : row.modelData.next.days === 1 ? qsTr("day to go") : qsTr("days to go"))
                                        : row.modelData.since ? (row.modelData.since.days === 1 ? qsTr("day ago") : qsTr("days ago")) : ""
                                    color: Ink.textMuted
                                    font.pointSize: Ink.sizeLabel
                                }
                            }
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 2
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 7
                                Kirigami.Icon { source: row.kind.icon; isMask: true; color: row.kind.tint; implicitWidth: 15; implicitHeight: 15 }
                                Controls.Label {
                                    Layout.fillWidth: true
                                    text: row.modelData.title
                                    color: Ink.textStrong
                                    font.weight: Font.DemiBold
                                    elide: Text.ElideRight
                                }
                            }
                            Controls.Label {
                                Layout.fillWidth: true
                                text: [row.modelData.dateText, row.modelData.next ? row.modelData.next.years : ""].filter(x => x).join(" · ")
                                color: Ink.textSecondary
                                elide: Text.ElideRight
                            }
                            Controls.Label {
                                Layout.fillWidth: true
                                visible: !!row.modelData.since
                                text: row.modelData.since ? qsTr("%1 ago").arg(row.modelData.since.calendar) : ""
                                color: Ink.textFaint
                                font.pointSize: Ink.sizeSmall
                                elide: Text.ElideRight
                            }
                        }
                    }
                }
                Kirigami.PlaceholderMessage {
                    anchors.centerIn: parent
                    width: parent.width - Kirigami.Units.gridUnit * 2
                    visible: list.count === 0
                    icon.name: "view-calendar-birthday"
                    text: search.text ? qsTr("No dates match") : page.scope === "soon" ? qsTr("Nothing in the next 30 days") : qsTr("No dates here yet")
                    explanation: search.text || (page.overview.all || 0) > 0 ? "" : qsTr("Type what it is and when in the box above, and press Enter. Leave out the year if you don't know it.")
                }
            }
        }
    }
}
