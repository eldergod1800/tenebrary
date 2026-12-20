// SPDX-License-Identifier: GPL-3.0-or-later
// Ink: pim's design tokens. One place for colors, corners and spacing so
// every screen matches. (Stock controls get the same colors from
// theme/Ink.colors and the palette set at startup.)
pragma Singleton
import QtQuick

QtObject {
    // surfaces, back to front
    readonly property color app: "#121316"
    readonly property color sidebar: "#17181c"
    readonly property color list: "#191a1f"
    readonly property color surface: "#1d1f24"
    readonly property color tabStrip: "#16171b"
    readonly property color field: "#202228"
    readonly property color raised: "#24262d"
    readonly property color line: "#2c2e36"
    readonly property color border: "#33363e"
    // selection
    readonly property color selected: "#26243a"
    readonly property color selectedNav: "#2a2840"
    readonly property color selectedRing: "#3d3966"
    readonly property color hover: "#202228"
    // text
    readonly property color textStrong: "#f4f4f6"
    readonly property color text: "#e8e8ec"
    readonly property color textBody: "#d4d5da"
    readonly property color textSecondary: "#c4c6cd"
    readonly property color textMuted: "#a9abb4"
    readonly property color textFaint: "#8b8e99"
    readonly property color selectedText: "#e8e5ff"
    // accents
    readonly property color accent: "#9b8cff"
    readonly property color accentInk: "#121316"
    readonly property color accentSoft: "#c9c3ff"
    readonly property color link: "#b7adff"
    readonly property color danger: "#f2766b"
    readonly property color warning: "#e8a25a"
    readonly property color info: "#6ea8fe"
    readonly property color success: "#5fb3a1"
    readonly property color plum: "#d07fd6"
    // priority 0–3
    readonly property var priority: ["#5d606b", "#6ea8fe", "#e8a25a", "#f2766b"]
    // shape
    readonly property int radiusSmall: 8
    readonly property int radius: 10
    readonly property int radiusLarge: 12
    // spacing
    readonly property int gap: 4
    readonly property int pad: 12
    readonly property int padLarge: 18
    // type (point sizes relative to the base 10 pt)
    readonly property real sizeSmall: 8.5
    readonly property real sizeLabel: 7.75
    readonly property real sizeTitle: 13
    readonly property real sizeHeading: 18
    readonly property real sizeDisplay: 24
    readonly property string fontFamily: Qt.application.font.family
}
