// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Controls.AbstractButton {
    id: card
    property var memo: ({})
    property color cardColor: "transparent"
    signal openRequested()
    signal pinToggled()

    hoverEnabled: true
    padding: Kirigami.Units.largeSpacing
    onClicked: openRequested()

    background: Rectangle {
        radius: Kirigami.Units.cornerRadius * 2
        color: card.cardColor.a > 0 ? card.cardColor : Kirigami.Theme.backgroundColor
        border.width: 1
        border.color: card.hovered ? Kirigami.Theme.focusColor
                                   : Kirigami.ColorUtils.linearInterpolation(Kirigami.Theme.backgroundColor, Kirigami.Theme.textColor, 0.15)
    }

    contentItem: ColumnLayout {
        spacing: Kirigami.Units.smallSpacing
        RowLayout {
            Layout.fillWidth: true
            visible: (card.memo.title || "").length > 0 || card.hovered || card.memo.pinned
            Controls.Label {
                Layout.fillWidth: true
                text: card.memo.title || ""
                font.bold: true
                wrapMode: Text.Wrap
                maximumLineCount: 3
                elide: Text.ElideRight
            }
            Controls.ToolButton {
                icon.name: "pin"
                checkable: true
                checked: !!card.memo.pinned
                opacity: card.memo.pinned || card.hovered ? 1 : 0
                display: Controls.AbstractButton.IconOnly
                text: card.memo.pinned ? qsTr("Unpin") : qsTr("Pin")
                Controls.ToolTip.text: text
                Controls.ToolTip.visible: hovered
                onClicked: card.pinToggled()
            }
        }
        // The text, cut to about 7 lines so cards stay a similar size.
        Item {
            id: clipBox
            readonly property real maxHeight: lineMetrics.height * 7
            readonly property bool cut: lines.implicitHeight > maxHeight + 1 || !!card.memo.more
            visible: (card.memo.preview || []).length > 0
            Layout.fillWidth: true
            implicitHeight: Math.min(lines.implicitHeight, maxHeight)
            clip: true
            FontMetrics { id: lineMetrics; font: Kirigami.Theme.defaultFont }
            ColumnLayout {
                id: lines
                width: parent.width
                spacing: Kirigami.Units.smallSpacing
                Repeater {
                    model: card.memo.preview || []
                    delegate: Controls.Label {
                        required property string modelData
                        Layout.fillWidth: true
                        text: modelData
                        wrapMode: Text.Wrap
                        font.strikeout: modelData.startsWith("☑")
                        opacity: modelData.startsWith("☑") ? 0.6 : 1
                    }
                }
            }
            // fade the last line out when there's more
            Rectangle {
                visible: clipBox.cut
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                height: lineMetrics.height * 1.5
                gradient: Gradient {
                    GradientStop { position: 0; color: "transparent" }
                    GradientStop { position: 1; color: card.background.color }
                }
            }
        }
        Controls.Label {
            visible: clipBox.cut
            text: qsTr("Read more")
            color: Kirigami.Theme.linkColor
            font.underline: moreHover.hovered
            HoverHandler { id: moreHover; cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: card.openRequested() }
        }
        Controls.Label {
            visible: (card.memo.preview || []).length === 0 && !(card.memo.title || "")
            text: qsTr("Empty memo")
            opacity: 0.5
        }
    }
}
