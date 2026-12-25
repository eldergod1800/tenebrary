// SPDX-License-Identifier: GPL-3.0-or-later
// The colored band behind a page's title row, across the top of its pane.
import QtQuick

Rectangle {
    anchors.left: parent.left
    anchors.right: parent.right
    anchors.top: parent.top
    height: Ink.bandHeight
    gradient: Gradient {
        orientation: Gradient.Horizontal
        GradientStop { position: 0; color: Ink.bandFrom }
        GradientStop { position: 0.45; color: Ink.bandMid }
        GradientStop { position: 1; color: Ink.bandTo }
    }
}
