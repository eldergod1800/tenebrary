// SPDX-License-Identifier: GPL-3.0-or-later
// Make a recovery key: shows its 24 words once, then checks that two of them
// were written down before the key starts to work.
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.Dialog {
    id: dlg
    required property var backend
    property bool replacing: false
    property string words: ""
    property var ask: [0, 0]
    property bool checking: false
    property string error: ""
    readonly property var list: words.length > 0 ? words.split(" ") : []
    // for the self-test
    readonly property var fields: [first, second, pw]
    signal made()

    title: replacing ? qsTr("New recovery key") : qsTr("Recovery key")
    padding: Kirigami.Units.largeSpacing
    preferredWidth: Kirigami.Units.gridUnit * 32
    standardButtons: Kirigami.Dialog.Cancel
    customFooterActions: [
        Kirigami.Action {
            text: qsTr("Show the words again")
            icon.name: "go-previous"
            visible: dlg.checking
            onTriggered: { dlg.checking = false; dlg.error = "" }
        },
        Kirigami.Action {
            text: dlg.checking ? qsTr("Turn on") : qsTr("I wrote them down")
            icon.name: dlg.checking ? "dialog-ok" : "go-next"
            enabled: !dlg.checking || (first.text.length > 0 && second.text.length > 0 && pw.text.length > 0)
            onTriggered: dlg.next()
        }
    ]

    onAboutToShow: {
        words = backend.newRecoveryWords()
        const a = Math.floor(Math.random() * 12)
        ask = [a, 12 + Math.floor(Math.random() * 12)]
        checking = false
        clear()
    }
    onClosed: { words = ""; clear() }
    function clear() { error = ""; first.text = ""; second.text = ""; pw.text = "" }

    function next() {
        if (!checking) {
            checking = true
            first.forceActiveFocus()
            return
        }
        const typed = [first.text, second.text]
        const wrong = ask.filter((n, i) => typed[i].trim().toLowerCase() !== list[n])
        if (wrong.length > 0) {
            error = wrong.length === 2 ? qsTr("Those words don't match. Compare what you wrote down with the words shown.")
                                       : qsTr("Word %1 doesn't match. Compare what you wrote down with the words shown.").arg(wrong[0] + 1)
            return
        }
        if (!backend.setRecoveryKey(pw.text, words)) {
            error = backend.lastError
            pw.text = ""
            return
        }
        words = "" // not only once the dialog has faded out
        close()
        made()
    }

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing
        Controls.Label {
            Layout.fillWidth: true
            visible: !dlg.checking
            wrapMode: Text.Wrap
            text: qsTr("Write these 24 words on paper, in this order. If you forget your password, they open your vault and let you set a new one. They are shown only now.")
        }
        GridLayout {
            visible: !dlg.checking
            Layout.fillWidth: true
            columns: 4
            rows: 6
            flow: GridLayout.TopToBottom
            columnSpacing: 8
            rowSpacing: 8
            Repeater {
                model: dlg.list
                delegate: Rectangle {
                    required property int index
                    required property string modelData
                    Layout.fillWidth: true
                    Layout.preferredWidth: 1
                    implicitHeight: word.implicitHeight + 12
                    radius: 6
                    color: Ink.field
                    Controls.Label {
                        id: number
                        anchors { left: parent.left; leftMargin: 8; baseline: word.baseline }
                        width: Ink.px(18)
                        horizontalAlignment: Text.AlignRight
                        text: index + 1
                        color: Ink.textFaint
                        font.pointSize: Ink.sizeSmall
                    }
                    Controls.Label {
                        id: word
                        anchors { left: number.right; leftMargin: 8; right: parent.right; rightMargin: 4; verticalCenter: parent.verticalCenter }
                        text: modelData
                        color: Ink.textStrong
                        font.weight: Font.DemiBold
                        elide: Text.ElideRight
                    }
                }
            }
        }
        Controls.Label {
            Layout.fillWidth: true
            visible: !dlg.checking
            wrapMode: Text.Wrap
            color: Ink.textMuted
            text: (dlg.replacing ? qsTr("The words you had before stop working once you finish.") + " " : "")
                  + qsTr("Anyone who has these words and a copy of your vault can read all of it. Keep the paper somewhere safe, and don't store the words in a photo or a file.")
        }

        Controls.Label {
            Layout.fillWidth: true
            visible: dlg.checking
            wrapMode: Text.Wrap
            text: qsTr("Enter two of the words from your paper, and your vault password.")
        }
        GridLayout {
            visible: dlg.checking
            Layout.fillWidth: true
            columns: 2
            columnSpacing: 12
            Controls.Label { text: qsTr("Word %1:").arg(dlg.ask[0] + 1) }
            Controls.TextField { id: first; Layout.fillWidth: true; inputMethodHints: Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase | Qt.ImhSensitiveData; onAccepted: second.forceActiveFocus() }
            Controls.Label { text: qsTr("Word %1:").arg(dlg.ask[1] + 1) }
            Controls.TextField { id: second; Layout.fillWidth: true; inputMethodHints: Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase | Qt.ImhSensitiveData; onAccepted: pw.forceActiveFocus() }
            Controls.Label { text: qsTr("Vault password:") }
            Kirigami.PasswordField { id: pw; Layout.fillWidth: true; onAccepted: if (first.text.length > 0 && second.text.length > 0 && text.length > 0) dlg.next() }
        }
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            type: Kirigami.MessageType.Error
            text: dlg.error
            visible: text.length > 0
        }
    }
}
