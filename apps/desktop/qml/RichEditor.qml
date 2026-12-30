// SPDX-License-Identifier: GPL-3.0-or-later
//
// The rich-text editor shared by Notes (full toolbar) and Memos (compact).
// Loads/saves through Backend; formatting goes through DocumentHandler.
import QtCore
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as Controls
import QtQuick.Dialogs as Dialogs
import org.kde.kirigami as Kirigami
import org.pim.desktop

ColumnLayout {
    id: editor
    spacing: 0

    required property var backend
    property var window
    property string itemId: ""
    property bool compact: false
    property string title: ""
    property alias textArea: area
    property alias handler: handler
    property bool loading: false
    property bool dirty: false
    property color paperColor: "transparent"
    // widest line of text, in pixels (wider panes get even margins)
    property int columnWidth: 720

    signal saved()

    function load() {
        if (!itemId)
            return
        loading = true
        const it = JSON.parse(backend.loadItem(itemId))
        title = it.title || ""
        handler.setHtml(it.html || "")
        // open at the top, not wherever setting the text left the cursor
        area.cursorPosition = 0
        scroll.contentItem.contentY = 0
        Qt.callLater(() => { if (scroll.contentItem) scroll.contentItem.contentY = 0 })
        dirty = false
        loading = false
    }

    function save() {
        if (!itemId || loading || !dirty)
            return
        saveTimer.stop()
        backend.saveItem(itemId, title, handler.html(), area.font.family)
        dirty = false
        saved()
    }

    function markDirty() {
        if (loading)
            return
        dirty = true
        saveTimer.restart()
    }

    onItemIdChanged: load()
    onTitleChanged: markDirty()
    Component.onCompleted: load()
    Component.onDestruction: save()
    // by the time the page closes, the vault is locked
    Connections { target: editor.backend; function onAboutToLock() { editor.save() } }

    Timer {
        id: saveTimer
        interval: 700
        onTriggered: editor.save()
    }

    DocumentHandler {
        id: handler
        document: area.textDocument
        cursorPosition: area.cursorPosition
        selectionStart: area.selectionStart
        selectionEnd: area.selectionEnd
        linkColor: Kirigami.Theme.linkColor
    }

    // ───────────── toolbar ─────────────
    Kirigami.ActionToolBar {
        id: toolbar
        Layout.fillWidth: true
        Layout.margins: Kirigami.Units.smallSpacing
        alignment: Qt.AlignLeft
        display: Controls.AbstractButton.IconOnly
        actions: editor.compact ? compactActions : fullActions

        property list<Kirigami.Action> compactActions: [
            Kirigami.Action {
                icon.name: "checkbox"; text: qsTr("Checklist")
                checkable: true; checked: handler.listStyle === "check"
                onTriggered: { handler.toggleList("check"); area.forceActiveFocus() }
            },
            Kirigami.Action {
                icon.name: "format-text-bold"; text: qsTr("Bold")
                checkable: true; checked: handler.bold
                onTriggered: { handler.toggleBold(); area.forceActiveFocus() }
            },
            Kirigami.Action {
                icon.name: "format-text-italic"; text: qsTr("Italic")
                checkable: true; checked: handler.italic
                onTriggered: { handler.toggleItalic(); area.forceActiveFocus() }
            },
            Kirigami.Action {
                icon.name: "format-list-unordered"; text: qsTr("Bulleted list")
                checkable: true; checked: handler.listStyle === "bullet"
                onTriggered: { handler.toggleList("bullet"); area.forceActiveFocus() }
            },
            Kirigami.Action {
                icon.name: "insert-image"; text: qsTr("Insert image…")
                onTriggered: imageDialog.open()
            },
            Kirigami.Action {
                icon.name: "mail-attachment"; text: qsTr("Attach a file…")
                onTriggered: attachDialog.open()
            },
            Kirigami.Action {
                icon.name: "insert-link"; text: qsTr("Link to an item…")
                onTriggered: linkPicker.openAt(false)
            }
        ]

        property list<Kirigami.Action> fullActions: [
            Kirigami.Action {
                text: qsTr("Style")
                icon.name: "draw-text"
                displayHint: Kirigami.DisplayHint.KeepVisible
                Kirigami.Action { text: qsTr("Normal text"); checkable: true; checked: handler.headingLevel === 0; shortcut: "Ctrl+0"; onTriggered: { handler.setHeading(0); area.forceActiveFocus() } }
                Kirigami.Action { text: qsTr("Heading 1"); checkable: true; checked: handler.headingLevel === 1; shortcut: "Ctrl+Alt+1"; onTriggered: { handler.setHeading(1); area.forceActiveFocus() } }
                Kirigami.Action { text: qsTr("Heading 2"); checkable: true; checked: handler.headingLevel === 2; shortcut: "Ctrl+Alt+2"; onTriggered: { handler.setHeading(2); area.forceActiveFocus() } }
                Kirigami.Action { text: qsTr("Heading 3"); checkable: true; checked: handler.headingLevel === 3; shortcut: "Ctrl+Alt+3"; onTriggered: { handler.setHeading(3); area.forceActiveFocus() } }
                Kirigami.Action { text: qsTr("Heading 4"); checkable: true; checked: handler.headingLevel === 4; onTriggered: { handler.setHeading(4); area.forceActiveFocus() } }
            },
            Kirigami.Action {
                icon.name: "format-text-bold"; text: qsTr("Bold"); shortcut: StandardKey.Bold
                checkable: true; checked: handler.bold
                onTriggered: { handler.toggleBold(); area.forceActiveFocus() }
            },
            Kirigami.Action {
                icon.name: "format-text-italic"; text: qsTr("Italic"); shortcut: StandardKey.Italic
                checkable: true; checked: handler.italic
                onTriggered: { handler.toggleItalic(); area.forceActiveFocus() }
            },
            Kirigami.Action {
                icon.name: "format-text-underline"; text: qsTr("Underline"); shortcut: StandardKey.Underline
                checkable: true; checked: handler.underline
                onTriggered: { handler.toggleUnderline(); area.forceActiveFocus() }
            },
            Kirigami.Action {
                icon.name: "format-text-strikethrough"; text: qsTr("Strikethrough"); shortcut: "Ctrl+Shift+X"
                checkable: true; checked: handler.strike
                onTriggered: { handler.toggleStrike(); area.forceActiveFocus() }
            },
            Kirigami.Action {
                icon.name: "format-text-code"; text: qsTr("Inline code"); shortcut: "Ctrl+E"
                checkable: true; checked: handler.code
                onTriggered: { handler.toggleCode(); area.forceActiveFocus() }
            },
            Kirigami.Action { separator: true },
            Kirigami.Action {
                icon.name: "format-list-unordered"; text: qsTr("Bulleted list"); shortcut: "Ctrl+Shift+8"
                checkable: true; checked: handler.listStyle === "bullet"
                onTriggered: { handler.toggleList("bullet"); area.forceActiveFocus() }
            },
            Kirigami.Action {
                icon.name: "format-list-ordered"; text: qsTr("Numbered list"); shortcut: "Ctrl+Shift+7"
                checkable: true; checked: handler.listStyle === "numbered"
                onTriggered: { handler.toggleList("numbered"); area.forceActiveFocus() }
            },
            Kirigami.Action {
                icon.name: "checkbox"; text: qsTr("Checklist"); shortcut: "Ctrl+Shift+9"
                checkable: true; checked: handler.listStyle === "check"
                onTriggered: { handler.toggleList("check"); area.forceActiveFocus() }
            },
            Kirigami.Action {
                icon.name: "format-text-blockquote"; text: qsTr("Quote")
                checkable: true; checked: handler.quote
                onTriggered: { handler.toggleQuote(); area.forceActiveFocus() }
            },
            Kirigami.Action {
                icon.name: "format-text-code"; text: qsTr("Code block")
                checkable: true; checked: handler.codeBlock
                displayHint: Kirigami.DisplayHint.AlwaysHide
                onTriggered: { handler.toggleCodeBlock(); area.forceActiveFocus() }
            },
            Kirigami.Action { separator: true },
            Kirigami.Action {
                icon.name: "insert-link"; text: qsTr("Link to an item…"); shortcut: "Ctrl+Shift+K"
                onTriggered: linkPicker.openAt(false)
            },
            Kirigami.Action {
                icon.name: "link"; text: qsTr("Web link…"); shortcut: "Ctrl+K"
                displayHint: Kirigami.DisplayHint.AlwaysHide
                onTriggered: { urlField.text = handler.link; urlSheet.open() }
            },
            Kirigami.Action {
                icon.name: "insert-image"; text: qsTr("Insert image…")
                onTriggered: imageDialog.open()
            },
            Kirigami.Action {
                icon.name: "mail-attachment"; text: qsTr("Attach a file…")
                onTriggered: attachDialog.open()
            },
            Kirigami.Action {
                icon.name: "insert-table"; text: qsTr("Table")
                Kirigami.Action { text: qsTr("Insert 3 × 3 table"); enabled: !handler.inTable; onTriggered: { handler.insertTable(3, 3); area.forceActiveFocus() } }
                Kirigami.Action { text: qsTr("Row above"); enabled: handler.inTable; onTriggered: handler.tableInsertRow(false) }
                Kirigami.Action { text: qsTr("Row below"); enabled: handler.inTable; onTriggered: handler.tableInsertRow(true) }
                Kirigami.Action { text: qsTr("Column left"); enabled: handler.inTable; onTriggered: handler.tableInsertColumn(false) }
                Kirigami.Action { text: qsTr("Column right"); enabled: handler.inTable; onTriggered: handler.tableInsertColumn(true) }
                Kirigami.Action { text: qsTr("Delete row"); enabled: handler.inTable; onTriggered: handler.tableRemoveRow() }
                Kirigami.Action { text: qsTr("Delete column"); enabled: handler.inTable; onTriggered: handler.tableRemoveColumn() }
            },
            Kirigami.Action {
                icon.name: "newline"; text: qsTr("Divider")
                displayHint: Kirigami.DisplayHint.AlwaysHide
                onTriggered: { handler.insertHorizontalRule(); area.forceActiveFocus() }
            },
            Kirigami.Action {
                icon.name: "format-text-color"; text: qsTr("Text color")
                displayHint: Kirigami.DisplayHint.AlwaysHide
                Kirigami.Action { text: qsTr("Default"); onTriggered: handler.setTextColor("") }
                Kirigami.Action { text: qsTr("Red"); onTriggered: handler.setTextColor("#da4453") }
                Kirigami.Action { text: qsTr("Orange"); onTriggered: handler.setTextColor("#f67400") }
                Kirigami.Action { text: qsTr("Green"); onTriggered: handler.setTextColor("#27ae60") }
                Kirigami.Action { text: qsTr("Blue"); onTriggered: handler.setTextColor("#2980b9") }
                Kirigami.Action { text: qsTr("Purple"); onTriggered: handler.setTextColor("#8e44ad") }
                Kirigami.Action { text: qsTr("Gray"); onTriggered: handler.setTextColor("#7f8c8d") }
            },
            Kirigami.Action {
                icon.name: "format-fill-color"; text: qsTr("Highlight")
                displayHint: Kirigami.DisplayHint.AlwaysHide
                Kirigami.Action { text: qsTr("None"); onTriggered: handler.setHighlight("") }
                Kirigami.Action { text: qsTr("Yellow"); onTriggered: handler.setHighlight("#fdf3a7") }
                Kirigami.Action { text: qsTr("Green"); onTriggered: handler.setHighlight("#c8f0c8") }
                Kirigami.Action { text: qsTr("Blue"); onTriggered: handler.setHighlight("#cde6fa") }
                Kirigami.Action { text: qsTr("Pink"); onTriggered: handler.setHighlight("#f9d0e3") }
            },
            Kirigami.Action {
                icon.name: "font"; text: qsTr("Font")
                displayHint: Kirigami.DisplayHint.AlwaysHide
                Kirigami.Action { text: qsTr("Default"); onTriggered: handler.setFontFamily("") }
                Kirigami.Action { text: "Serif"; onTriggered: handler.setFontFamily("Serif") }
                Kirigami.Action { text: "Sans Serif"; onTriggered: handler.setFontFamily("Sans Serif") }
                Kirigami.Action { text: qsTr("Handwriting"); onTriggered: handler.setFontFamily("Comic Neue") }
                Kirigami.Action { text: qsTr("Choose…"); onTriggered: fontDialog.open() }
            },
            Kirigami.Action {
                icon.name: "format-font-size-more"; text: qsTr("Text size")
                displayHint: Kirigami.DisplayHint.AlwaysHide
                Kirigami.Action { text: qsTr("Default"); onTriggered: handler.setFontSize(0) }
                Kirigami.Action { text: qsTr("Small"); onTriggered: handler.setFontSize(8) }
                Kirigami.Action { text: qsTr("Large"); onTriggered: handler.setFontSize(14) }
                Kirigami.Action { text: qsTr("Huge"); onTriggered: handler.setFontSize(20) }
            },
            Kirigami.Action {
                icon.name: "edit-clear-all"; text: qsTr("Clear formatting"); shortcut: "Ctrl+Space"
                displayHint: Kirigami.DisplayHint.AlwaysHide
                onTriggered: { handler.clearFormatting(); area.forceActiveFocus() }
            }
        ]
    }

    Rectangle { Layout.fillWidth: true; implicitHeight: 1; color: Ink.line; visible: !editor.compact }

    // ───────────── text ─────────────
    Controls.ScrollView {
        id: scroll
        Layout.fillWidth: true
        Layout.fillHeight: true
        Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff
        // never scroll sideways: text wraps to the pane. (While a page slides
        // in it is briefly narrow; without this the view stayed shifted and
        // cut off the start of every line.)
        contentWidth: availableWidth
        onWidthChanged: if (contentItem) contentItem.contentX = 0

        Controls.TextArea {
            id: area
            textFormat: TextEdit.RichText
            wrapMode: TextEdit.Wrap
            selectByMouse: true
            persistentSelection: true
            // Whole pixels: on half of one, a cursor at the start of a line isn't drawn.
            leftPadding: editor.compact ? Kirigami.Units.largeSpacing : Math.max(Kirigami.Units.gridUnit * 2, Math.floor((scroll.availableWidth - editor.columnWidth) / 2))
            rightPadding: leftPadding
            topPadding: Kirigami.Units.largeSpacing
            color: Ink.textBody
            selectionColor: Qt.alpha(Ink.accent, 0.35)
            selectedTextColor: Ink.textStrong
            // Small: Qt cuts the text off at the padding, so a tall one leaves an
            // empty strip above the window's edge while there is more to scroll to.
            bottomPadding: Kirigami.Units.largeSpacing
            placeholderText: editor.compact ? qsTr("Take a note…") : qsTr("Start writing. Type [[ to link to anything, - for a list, [] for a checklist, # for a heading.")
            background: Rectangle { color: editor.paperColor }
            property int lastLength: 0
            property bool endingLink: false

            onTextChanged: {
                if (editor.loading) {
                    lastLength = length
                    return
                }
                const added = length - lastLength
                const grew = added > 0
                if (grew && !endingLink) {
                    endingLink = true
                    handler.endFileLink(added)
                    endingLink = false
                }
                lastLength = length
                editor.markDirty()
                if (!grew || cursorPosition < 1)
                    return
                const prev = getText(cursorPosition - 1, cursorPosition)
                if (prev === " " || prev === "`") {
                    handler.autoFormat()
                } else if (prev === "[" && cursorPosition >= 2 && getText(cursorPosition - 2, cursorPosition) === "[[") {
                    linkPicker.openAt(true)
                }
            }

            onLinkHovered: link => tip.text = !link ? "" : link.startsWith("pim-blob:") ? qsTr("Click to open or save this file")
                                            : link.startsWith("pim:") ? qsTr("Click to open this item") : link + "\n" + qsTr("Click to open")
            hoverEnabled: true

            Keys.onTabPressed: event => {
                if (handler.listStyle !== "") { handler.indent(1); event.accepted = true }
                else event.accepted = false
            }
            Keys.onBacktabPressed: event => {
                if (handler.listStyle !== "") { handler.indent(-1); event.accepted = true }
            }

            TapHandler {
                id: tapper
                acceptedButtons: Qt.LeftButton
                grabPermissions: PointerHandler.TakeOverForbidden
                onTapped: (eventPoint, button) => {
                    const p = eventPoint.position
                    const pos = area.positionAt(p.x, p.y)
                    if (handler.isCheckItem(pos)) {
                        const start = area.positionToRectangle(handler.blockStart(pos))
                        if (p.x < start.x && p.x > start.x - Kirigami.Units.gridUnit * 1.5) {
                            handler.toggleCheckAt(pos)
                            editor.markDirty()
                            return
                        }
                    }
                    // the letter under the pointer (positionAt gives the nearest
                    // gap); TextArea.linkAt finds nothing with our margins
                    const gap = area.positionToRectangle(pos)
                    const at = p.x >= gap.x ? pos : pos - 1
                    const href = at >= 0 && p.y >= gap.y && p.y <= gap.y + gap.height ? handler.linkAt(at) : ""
                    if (href) {
                        // Qt selects a clicked link: typing would replace it
                        let end = at
                        while (handler.linkAt(end) === href) end++
                        Qt.callLater(() => { area.cursorPosition = end })
                        editor.linkClicked(href, handler.linkText(at), p.x, p.y, tapper.point.modifiers & Qt.ControlModifier)
                    }
                }
            }
        }
    }

    Controls.ToolTip {
        id: tip
        visible: text.length > 0 && area.hoveredLink.length > 0
        text: ""
        delay: 400
        contentItem: Controls.Label { text: tip.text }
    }

    // ───────────── links and attached files ─────────────
    readonly property alias linkBox: linkBox
    // what the last click opened; the self-test looks here instead
    property string opened: ""

    function fileUrl(path) { return "file://" + path.split("/").map(encodeURIComponent).join("/") }
    function linkClicked(href, name, x, y, direct) {
        linkBox.href = href
        linkBox.isFile = href.startsWith("pim-blob:")
        linkBox.name = name.replace(/^📎 ?/, "").trim()
        linkBox.info = linkBox.isFile ? JSON.parse(backend.fileInfo(linkBox.blob, linkBox.name)) : ({})
        if (direct && !(linkBox.isFile && linkBox.info.program)) {
            openClicked()
            return
        }
        const at = area.mapToItem(editor, x, y)
        linkBox.x = Math.max(0, Math.min(at.x - 20, editor.width - linkBox.width))
        linkBox.y = at.y + 14 + linkBox.implicitHeight > editor.height ? at.y - linkBox.implicitHeight - 14 : at.y + 14
        linkBox.open()
    }
    function openClicked() {
        linkBox.close()
        if (!linkBox.isFile) {
            opened = linkBox.href
            if (editor.window) editor.window.openLink(linkBox.href)
            return
        }
        const path = backend.openFile(linkBox.blob, linkBox.name)
        if (!path) {
            tell(backend.lastError)
            return
        }
        opened = path
        if (editor.window && editor.window.selfTesting) return
        if (!Qt.openUrlExternally(fileUrl(path)))
            tell(qsTr("No app on this computer opens this kind of file. You can save a copy instead."))
    }
    function saveClicked(path) {
        if (backend.saveFile(linkBox.blob, path)) tell(qsTr("Saved a copy of “%1”.").arg(linkBox.name))
        else tell(backend.lastError)
    }
    function attach(path) {
        const added = backend.addFile(path)
        if (!added) {
            tell(backend.lastError)
            return false
        }
        const f = JSON.parse(added)
        handler.insertFile(f.blob, f.name)
        markDirty()
        area.forceActiveFocus()
        return true
    }
    function tell(message) { if (editor.window) editor.window.showPassiveNotification(message, "long") }

    Controls.Popup {
        id: linkBox
        objectName: "linkBox"
        parent: editor
        property string href
        property string name
        property bool isFile
        property var info: ({})
        readonly property string blob: isFile ? href.slice(9) : ""
        padding: 12
        width: Math.min(Math.max(240, linkCol.implicitWidth + 2 * padding), Math.max(240, editor.width - 16), 460)
        background: Rectangle { color: Ink.raised; radius: 10; border.color: Ink.line }
        contentItem: ColumnLayout {
            id: linkCol
            spacing: 8
            Controls.Label {
                Layout.fillWidth: true
                text: linkBox.isFile || linkBox.href.startsWith("pim:") ? linkBox.name : linkBox.href
                textFormat: Text.PlainText
                elide: Text.ElideMiddle
                color: Ink.textStrong
            }
            Controls.Label {
                Layout.fillWidth: true
                visible: linkBox.isFile
                wrapMode: Text.Wrap
                color: Ink.textBody
                font.pointSize: Ink.sizeSmall
                text: !linkBox.info.here ? qsTr("This file isn't on this device yet. Sync, then try again.")
                    : linkBox.info.program ? qsTr("%1. This is a program, script or web page, so it can only be saved.").arg(Qt.locale().formattedDataSize(linkBox.info.size))
                    : Qt.locale().formattedDataSize(linkBox.info.size)
            }
            RowLayout {
                spacing: 8
                Controls.Button {
                    objectName: "linkOpen"
                    icon.name: "document-open"
                    text: qsTr("Open")
                    visible: !linkBox.isFile || (!!linkBox.info.here && !linkBox.info.program)
                    onClicked: editor.openClicked()
                }
                Controls.Button {
                    objectName: "linkSave"
                    icon.name: "document-save-as"
                    text: qsTr("Save a copy…")
                    visible: linkBox.isFile && !!linkBox.info.here
                    onClicked: {
                        linkBox.close()
                        copyDialog.selectedFile = copyDialog.currentFolder + "/" + encodeURIComponent(editor.backend.fileSaveName(linkBox.name))
                        copyDialog.open()
                    }
                }
            }
        }
    }
    Dialogs.FileDialog {
        id: copyDialog
        fileMode: Dialogs.FileDialog.SaveFile
        title: qsTr("Save a copy")
        currentFolder: StandardPaths.writableLocation(StandardPaths.DocumentsLocation)
        onAccepted: editor.saveClicked(decodeURIComponent(selectedFile.toString().replace(/^file:\/\//, "")))
    }
    Dialogs.FileDialog {
        id: attachDialog
        title: qsTr("Attach a file")
        onAccepted: editor.attach(decodeURIComponent(selectedFile.toString().replace(/^file:\/\//, "")))
    }

    // ───────────── pickers ─────────────
    LinkPicker {
        id: linkPicker
        backend: editor.backend
        excludeId: editor.itemId
        parent: Controls.Overlay.overlay
        property bool typed: false
        function openAt(fromTyping) {
            typed = fromTyping
            open()
        }
        onPicked: (href, title) => {
            if (typed)
                handler.deleteBefore(2)
            handler.insertItemLink(href, title)
            editor.markDirty()
            area.forceActiveFocus()
        }
        onClosed: area.forceActiveFocus()
    }

    Dialogs.FileDialog {
        id: imageDialog
        title: qsTr("Insert image")
        nameFilters: [qsTr("Images (*.png *.jpg *.jpeg *.gif *.webp *.bmp *.svg)")]
        onAccepted: {
            const path = decodeURIComponent(selectedFile.toString().replace(/^file:\/\//, ""))
            const url = editor.backend.addImage(path)
            if (url) {
                probe.source = url
            } else {
                editor.tell(editor.backend.lastError)
            }
        }
    }

    // Reads the image's natural size so wide photos fit the page.
    Image {
        id: probe
        visible: false
        asynchronous: false
        onStatusChanged: {
            if (status === Image.Ready && source != "") {
                const maxW = Math.max(200, area.width - area.leftPadding - area.rightPadding - 8)
                handler.insertImage(source, Math.min(sourceSize.width, maxW))
                editor.markDirty()
                source = ""
                area.forceActiveFocus()
            }
        }
    }

    Dialogs.FontDialog {
        id: fontDialog
        onAccepted: { handler.setFontFamily(selectedFont.family); editor.markDirty() }
    }

    Kirigami.Dialog {
        id: urlSheet
        title: qsTr("Web link")
        standardButtons: Kirigami.Dialog.Ok | Kirigami.Dialog.Cancel
        padding: Kirigami.Units.largeSpacing
        Controls.TextField {
            id: urlField
            implicitWidth: Kirigami.Units.gridUnit * 20
            placeholderText: "https://…"
            onAccepted: urlSheet.accept()
        }
        onAccepted: {
            const t = urlField.text.trim()
            if (t === "")
                handler.removeLink()
            else
                handler.setLink(/^[a-z][a-z0-9+.-]*:/i.test(t) ? t : "https://" + t, "")
            editor.markDirty()
        }
    }
}
