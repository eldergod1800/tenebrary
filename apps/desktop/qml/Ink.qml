// SPDX-License-Identifier: GPL-3.0-or-later
// Ink: pim's design tokens. One place for colors, corners and spacing so
// every screen matches. (Stock controls get the same colors from
// theme/*.colors and the palette in cpp/theme.h.)
pragma Singleton
import QtQuick
import org.pim.desktop

QtObject {
    // light, dark, or whatever the desktop uses (Settings → Appearance)
    readonly property AppTheme control: AppTheme {}
    readonly property bool dark: control.dark
    // surfaces, back to front
    readonly property color app: dark ? "#121316" : "#e6e6ed"
    readonly property color sidebar: dark ? "#17181c" : "#f0f0f5"
    readonly property color list: dark ? "#191a1f" : "#f7f7fa"
    readonly property color surface: dark ? "#1d1f24" : "#ffffff"
    readonly property color tabStrip: dark ? "#16171b" : "#ebebf1"
    readonly property color field: dark ? "#202228" : "#ececf2"
    readonly property color raised: dark ? "#24262d" : "#f3f3f7"
    readonly property color line: dark ? "#2c2e36" : "#dddde6"
    readonly property color border: dark ? "#33363e" : "#c9cad6"
    // the band behind a page's title, left to right
    readonly property color bandFrom: dark ? "#4a3f8f" : "#cfc6ff"
    readonly property color bandMid: dark ? "#3a3f7d" : "#d3d4fb"
    readonly property color bandTo: dark ? "#27506f" : "#c3e0f3"
    readonly property color bandText: dark ? "#ffffff" : "#1b1838"
    readonly property color bandMuted: dark ? "#d3d2ea" : "#47456a"
    readonly property int bandHeight: px(64)
    // selection
    readonly property color selected: dark ? "#26243a" : "#e9e6ff"
    readonly property color selectedNav: dark ? "#2a2840" : "#dedaff"
    readonly property color selectedRing: dark ? "#3d3966" : "#b3a9f3"
    readonly property color hover: dark ? "#202228" : "#ebebf2"
    // text
    readonly property color textStrong: dark ? "#f4f4f6" : "#16171b"
    readonly property color text: dark ? "#e8e8ec" : "#24262d"
    readonly property color textBody: dark ? "#d4d5da" : "#33353d"
    readonly property color textSecondary: dark ? "#c4c6cd" : "#43454f"
    readonly property color textMuted: dark ? "#a9abb4" : "#585b67"
    readonly property color textFaint: dark ? "#8b8e99" : "#686b77"
    readonly property color selectedText: dark ? "#e8e5ff" : "#35298f"
    // accents
    readonly property color accent: dark ? "#9b8cff" : "#6a58e0"
    // text on a habit's own color (those are the same in both themes)
    readonly property color tintInk: "#121316"
    readonly property color accentInk: dark ? "#121316" : "#ffffff"
    readonly property color accentSoft: dark ? "#c9c3ff" : "#4b3cbc"
    readonly property color link: dark ? "#b7adff" : "#5544cc"
    readonly property color danger: dark ? "#f2766b" : "#c5352a"
    readonly property color warning: dark ? "#e8a25a" : "#a05c0c"
    readonly property color info: dark ? "#6ea8fe" : "#2a68c8"
    readonly property color success: dark ? "#5fb3a1" : "#23766a"
    readonly property color plum: dark ? "#d07fd6" : "#9a3fa2"
    // note folders: one per main folder (neighbours are easy to tell apart)
    readonly property var folderColors: dark
        ? ["#6ea8fe", "#e8a25a", "#5fb38a", "#d07fd6", "#f2766b", "#4fc1d0", "#d9c04f", "#9b8cff", "#f08bb0", "#9ac45a", "#c79a78", "#8fa3bf"]
        : ["#2a68c8", "#b8650a", "#23805a", "#9a3fa2", "#c5352a", "#0f7f92", "#8f7400", "#6a58e0", "#c03a72", "#55801a", "#8a5a36", "#53687f"]
    // priority 0–3
    readonly property var priority: dark ? ["#5d606b", "#6ea8fe", "#e8a25a", "#f2766b"] : ["#8b8e99", "#2a68c8", "#c4741a", "#c5352a"]
    // shape
    readonly property int radiusSmall: 8
    readonly property int radius: 10
    readonly property int radiusLarge: 12
    // spacing
    readonly property int gap: 4
    readonly property int pad: 12
    readonly property int padLarge: 18
    // type (point sizes relative to the base 10 pt), all times the text size
    // chosen in Settings. px(): for what has to grow along with its text.
    readonly property real scale: control.textScale
    function pt(size) { return size * scale }
    function px(size) { return Math.round(size * scale) }
    readonly property real sizeSmall: pt(8.5)
    readonly property real sizeLabel: pt(7.75)
    readonly property real sizeTitle: pt(13)
    readonly property real sizeHeading: pt(18)
    readonly property real sizeDisplay: pt(24)
    // times and weeks (Settings → Appearance; the week as the system has it)
    readonly property bool clock24: control.clock24
    readonly property int firstDay: Qt.locale().firstDayOfWeek % 7   // 0 = Sunday
    /// "21:15" → "9:15 PM", or as it is
    function time(hhmm) {
        const p = /^(\d{1,2}):(\d\d)/.exec(hhmm || "")
        return p ? timeOf(new Date(2000, 0, 1, Number(p[1]), Number(p[2]))) : ""
    }
    function timeOf(date) { return date.toLocaleTimeString(Qt.locale("en_US"), clock24 ? "HH:mm" : "h:mm AP") }
    function dateTime(ms) {
        const d = new Date(ms)
        return d.toLocaleDateString(Qt.locale(), Locale.ShortFormat) + " " + timeOf(d)
    }
    readonly property string fontFamily: Qt.application.font.family
}
