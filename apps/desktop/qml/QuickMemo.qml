// SPDX-License-Identifier: GPL-3.0-or-later
// A small window to jot down a memo without opening the whole app
// (`tenebrary --quick-memo`, the tray menu or a desktop shortcut).
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls

Window {
    id: win
    required property var backend
    property alias text: area.text
    property string error: ""
    signal needsUnlock()

    title: qsTr("Quick memo")
    width: 460
    height: 280
    minimumWidth: 320
    minimumHeight: 180
    color: Ink.surface

    function present() {
        show()
        raise()
        requestActivate()
        area.forceActiveFocus()
    }

    /// Saves the text as a new memo. What was typed stays if it can't be saved.
    function save() {
        error = ""
        if (area.text.trim().length === 0) { close(); return "" }
        if (!backend.unlocked) { needsUnlock(); return "" }
        const esc = s => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
        const html = area.text.replace(/\s+$/, "").split("\n").map(l => "<p>" + esc(l) + "</p>").join("")
        const id = backend.createItem("memo", "")
        if (!id) { error = backend.lastError || qsTr("Couldn't save that."); return "" }
        if (!backend.saveItem(id, "", html, "")) {
            error = backend.lastError || qsTr("Couldn't save that.")
            backend.purgeItem(id)
            return ""
        }
        area.clear()
        close()
        return id
    }

    Shortcut { sequences: ["Ctrl+Return", "Ctrl+Enter"]; onActivated: win.save() }
    Shortcut { sequence: "Escape"; onActivated: win.close() }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 12
        spacing: 8
        Controls.ScrollView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Controls.TextArea {
                id: area
                wrapMode: TextEdit.Wrap
                textFormat: TextEdit.PlainText
                placeholderText: qsTr("What's on your mind?")
                color: Ink.text
                font.pointSize: Ink.pt(10)
                background: null
            }
        }
        RowLayout {
            Controls.Label {
                Layout.fillWidth: true
                elide: Text.ElideRight
                font.pointSize: Ink.sizeSmall
                color: win.error ? Ink.textStrong : Ink.textFaint
                text: win.error || qsTr("Ctrl+Enter saves · Esc closes and keeps the text")
            }
            InkButton {
                accent: true
                text: qsTr("Save memo")
                enabled: area.text.trim().length > 0
                onClicked: win.save()
            }
        }
    }
}
