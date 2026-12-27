// SPDX-License-Identifier: GPL-3.0-or-later
// About: which version this is, what the app is, and how to donate.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.ScrollablePage {
    id: page
    required property var backend
    readonly property var about: JSON.parse(backend.about())
    header: InkHeader { forPage: page }
    background: Rectangle { color: Ink.list }
    title: qsTr("About")

    component Body: Controls.Label {
        Layout.fillWidth: true
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        color: Ink.textBody
    }

    ColumnLayout {
        spacing: Ink.pad
        ColumnLayout {
            Layout.alignment: Qt.AlignHCenter
            Layout.maximumWidth: 460
            Layout.topMargin: Ink.padLarge
            spacing: Ink.pad

            Image {
                Layout.alignment: Qt.AlignHCenter
                source: "qrc:/qt/qml/org/pim/desktop/icons/tenebrary.svg"
                sourceSize: Qt.size(96, 96)
            }
            Controls.Label {
                Layout.alignment: Qt.AlignHCenter
                text: "Tenebrary"
                color: Ink.textStrong
                font.pointSize: Ink.sizeDisplay
                font.weight: Font.DemiBold
            }
            Controls.TextField {
                id: version
                Layout.alignment: Qt.AlignHCenter
                // a field, so it can be selected and copied
                readOnly: true
                background: null
                horizontalAlignment: Text.AlignHCenter
                color: Ink.textMuted
                text: qsTr("Version %1").arg(page.about.version)
            }
            Body { text: page.about.summary }

            ColumnLayout {
                visible: page.about.donate !== ""
                Layout.fillWidth: true
                Layout.topMargin: Ink.pad
                spacing: Ink.pad
                Body { text: qsTr("If Tenebrary is useful to you, you can help keep it going.") }
                InkButton {
                    Layout.alignment: Qt.AlignHCenter
                    accent: true
                    icon.name: "love"
                    text: qsTr("Donate")
                    onClicked: Qt.openUrlExternally(page.about.donate)
                }
                Rectangle {
                    // always dark on white, with a quiet edge: scanners need both
                    Layout.alignment: Qt.AlignHCenter
                    readonly property int cell: 5
                    readonly property int n: page.about.qr.length
                    implicitWidth: (n + 8) * cell
                    implicitHeight: implicitWidth
                    radius: Ink.radiusSmall
                    color: "white"
                    Accessible.role: Accessible.Graphic
                    Accessible.name: qsTr("QR code of the donation link")
                    Grid {
                        anchors.centerIn: parent
                        columns: parent.n
                        Repeater {
                            model: page.about.qr.join("").split("")
                            Rectangle {
                                required property string modelData
                                width: 5; height: 5
                                color: modelData === "1" ? "black" : "white"
                            }
                        }
                    }
                }
                Body { text: page.about.donate; color: Ink.textFaint; font.pointSize: Ink.sizeSmall }
            }

            Kirigami.Separator { Layout.fillWidth: true; Layout.topMargin: Ink.pad }
            Body { text: page.about.audit; color: Ink.textMuted }
            Body { text: page.about.license; color: Ink.textFaint; font.pointSize: Ink.sizeSmall }
        }
    }
}
