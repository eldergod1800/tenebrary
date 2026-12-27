// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls as Controls

// An item's title, on one line. Text set from outside leaves the cursor at its
// end, and a long title would then show only its end: this goes to the start.
// (`source` instead of `text`, so what is typed isn't taken for a new title.)
Controls.TextField {
    property string source: ""
    function showStart() { cursorPosition = 0 }
    onSourceChanged: if (text !== source) { text = source; showStart() }
    background: null
}
