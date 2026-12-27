// SPDX-License-Identifier: GPL-3.0-or-later
// A memo on the board: title on a strip in the memo's color, then its text.
// A checklist shows what's left to do and how far along it is.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Controls.AbstractButton {
    id: card
    property var memo: ({})
    property color cardColor: "transparent"
    // a set height: longer text fades out, and a checklist's progress stays
    // at the bottom
    property bool uniform: false
    readonly property int uniformHeight: Kirigami.Units.gridUnit * 11
    signal openRequested()
    signal pinToggled()

    readonly property bool colored: cardColor.a > 0
    readonly property bool titled: (memo.title || "") !== ""
    readonly property int ticked: (memo.checks || [0, 0])[0]
    readonly property int checks: (memo.checks || [0, 0])[1]
    // ticked items are only counted
    readonly property var shown: (memo.preview || []).filter(l => !l.startsWith("☑"))
    // the memo's color, readable on the card's own background
    readonly property color tone: !colored ? Ink.accent : Ink.dark ? Qt.lighter(cardColor, 2.2) : Qt.darker(cardColor, 1.7)

    padding: 0
    hoverEnabled: true
    focusPolicy: Qt.TabFocus
    onClicked: openRequested()
    Accessible.name: memo.title || shown.join(" ")

    background: Rectangle {
        radius: Ink.radiusLarge + 2
        color: card.colored ? Qt.tint(Ink.surface, Qt.alpha(card.cardColor, Ink.dark ? 0.3 : 0.45)) : Ink.surface
        border.width: 1
        border.color: card.hovered || card.visualFocus ? Ink.accent : card.colored ? Qt.alpha(card.tone, 0.45) : Ink.border
    }

    component PinButton: Controls.AbstractButton {
        implicitWidth: Ink.px(26)
        implicitHeight: Ink.px(26)
        opacity: card.memo.pinned || card.hovered || activeFocus ? 1 : 0
        text: card.memo.pinned ? qsTr("Unpin") : qsTr("Pin")
        Controls.ToolTip.text: text
        Controls.ToolTip.visible: hovered
        onClicked: card.pinToggled()
        background: Rectangle { radius: Ink.radiusSmall; color: parent.hovered ? Qt.alpha(Ink.textStrong, 0.12) : "transparent" }
        contentItem: Item {
            Kirigami.Icon {
                anchors.centerIn: parent
                implicitWidth: 16
                implicitHeight: 16
                source: "pin"
                isMask: true
                color: card.memo.pinned ? Ink.accent : Ink.textSecondary
            }
        }
    }

    contentItem: ColumnLayout {
        spacing: 0
        // title strip
        Rectangle {
            visible: card.titled
            Layout.fillWidth: true
            Layout.leftMargin: 1
            Layout.rightMargin: 1
            Layout.topMargin: 1
            implicitHeight: titleRow.implicitHeight + 20
            topLeftRadius: Ink.radiusLarge + 1
            topRightRadius: Ink.radiusLarge + 1
            color: card.colored ? Qt.tint(Ink.surface, Qt.alpha(card.cardColor, 0.9)) : Ink.raised
            Rectangle {
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                height: 1
                color: card.colored ? Qt.alpha(card.tone, 0.6) : Ink.border
            }
            RowLayout {
                id: titleRow
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                anchors.leftMargin: 15
                anchors.rightMargin: 9
                spacing: 6
                Controls.Label {
                    Layout.fillWidth: true
                    text: card.memo.title || ""
                    color: Ink.textStrong
                    font.pointSize: Ink.pt(12)
                    font.weight: Font.DemiBold
                    wrapMode: Text.Wrap
                    maximumLineCount: 2
                    elide: Text.ElideRight
                }
                PinButton { Layout.alignment: Qt.AlignTop }
            }
        }
        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: card.uniform
            Layout.margins: 16
            Layout.topMargin: card.titled ? 12 : 14
            spacing: 8
            RowLayout {
                Layout.fillWidth: true
                Layout.fillHeight: card.uniform
                spacing: 6
                // The text, cut to about 9 lines so cards stay a similar size.
                Item {
                    id: clipBox
                    readonly property real maxHeight: lineMetrics.height * 9
                    readonly property bool cut: card.uniform ? lines.implicitHeight > height + 1 : lines.implicitHeight > maxHeight + 1 || !!card.memo.more
                    visible: card.shown.length > 0
                    Layout.fillWidth: true
                    Layout.fillHeight: card.uniform
                    implicitHeight: card.uniform ? 0 : Math.min(lines.implicitHeight, maxHeight)
                    clip: true
                    FontMetrics { id: lineMetrics; font: Kirigami.Theme.defaultFont }
                    ColumnLayout {
                        id: lines
                        width: parent.width
                        spacing: 5
                        Repeater {
                            model: card.shown
                            delegate: RowLayout {
                                id: line
                                required property string modelData
                                readonly property bool check: modelData.startsWith("☐")
                                Layout.fillWidth: true
                                spacing: 9
                                Rectangle {
                                    visible: line.check
                                    Layout.alignment: Qt.AlignTop
                                    Layout.topMargin: 2
                                    implicitWidth: 14
                                    implicitHeight: 14
                                    radius: 4
                                    color: "transparent"
                                    border.width: 1.5
                                    border.color: Ink.textMuted
                                }
                                Controls.Label {
                                    Layout.fillWidth: true
                                    text: line.check ? line.modelData.slice(1).trim() : line.modelData
                                    textFormat: Text.PlainText
                                    color: Ink.textBody
                                    wrapMode: Text.Wrap
                                }
                            }
                        }
                        // more than the preview holds, though it all fits
                        Controls.Label { visible: card.uniform && !!card.memo.more; text: "…"; color: Ink.textFaint }
                    }
                    // fade the last line out when there's more
                    Rectangle {
                        visible: clipBox.cut
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                        height: lineMetrics.height * 1.5
                        gradient: Gradient {
                            GradientStop { position: 0; color: Qt.alpha(card.background.color, 0) }
                            GradientStop { position: 1; color: card.background.color }
                        }
                    }
                }
                Item { visible: !clipBox.visible; Layout.fillWidth: true }
                PinButton { visible: !card.titled; Layout.alignment: Qt.AlignTop; Layout.rightMargin: -6 }
            }
            Controls.Label {
                visible: !card.uniform && clipBox.visible && clipBox.cut
                text: qsTr("Read more")
                color: Ink.link
                font.underline: moreHover.hovered
                HoverHandler { id: moreHover; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: card.openRequested() }
            }
            Controls.Label {
                visible: card.ticked > 0
                text: "✓  " + (card.ticked === 1 ? qsTr("1 ticked item") : qsTr("%1 ticked items").arg(card.ticked))
                color: Ink.textFaint
            }
            Rectangle {
                visible: card.checks > 0
                Layout.fillWidth: true
                implicitHeight: 4
                radius: 2
                color: Qt.alpha(Ink.textStrong, 0.1)
                Rectangle {
                    width: card.checks > 0 ? parent.width * card.ticked / card.checks : 0
                    height: parent.height
                    radius: 2
                    color: card.tone
                }
            }
            Flow {
                visible: (card.memo.tags || []).length > 0
                Layout.fillWidth: true
                spacing: 6
                Repeater {
                    model: card.memo.tags || []
                    delegate: Rectangle {
                        required property string modelData
                        implicitWidth: tagLabel.implicitWidth + 18
                        implicitHeight: tagLabel.implicitHeight + 6
                        radius: height / 2
                        color: Qt.alpha(card.tone, 0.16)
                        Controls.Label {
                            id: tagLabel
                            anchors.centerIn: parent
                            text: "#" + parent.modelData
                            color: Ink.textSecondary
                            font.pointSize: Ink.sizeSmall
                        }
                    }
                }
            }
            Controls.Label {
                visible: (card.memo.preview || []).length === 0 && !card.titled
                text: qsTr("Empty memo")
                color: Ink.textFaint
            }
            // keeps the text at the top of a card with room to spare
            Item { visible: card.uniform && !clipBox.visible; Layout.fillHeight: true }
        }
    }
}
