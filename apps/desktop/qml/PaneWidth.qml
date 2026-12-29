// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import org.kde.kirigami as Kirigami

/// How wide a list pane is. Older Kirigami (6.13, in Debian 13) has no
/// preferred, minimum and maximum width for a column. There this shares out
/// the room: the list gets its preferred width, or less (down to its minimum)
/// when the page beside it would be too narrow.
/// A width dragged by the user (PaneDivider) goes before the preferred one.
QtObject {
    id: pane
    required property Item of
    property real minimum: 0
    property real maximum: 0
    property real preferred: 0
    /// how narrow it can be dragged, and which width that is
    property real least: minimum
    property string name: "list"
    readonly property real chosen: Ink.control.widths[name] || 0
    /// how wide it can be dragged: the page beside it stays usable
    readonly property real most: Math.max(least, room - besideMin)

    readonly property real lower: chosen > 0 ? least : minimum
    readonly property real upper: chosen > 0 ? most : maximum
    readonly property real wanted: chosen > 0 ? Math.max(least, Math.min(most, chosen)) : fits
    // the normal width, or less when the sidebar or the window leaves less
    // room (but a window too narrow for both shows them one at a time)
    readonly property real room: of?.window?.pageStack.width ?? 0
    readonly property real fits: room - minimum >= besideMin - 40 ? Math.max(minimum, Math.min(preferred, room - besideMin)) : preferred

    readonly property var column: of?.Kirigami.ColumnView ?? null
    readonly property bool older: column !== null && !("preferredWidth" in column)
    readonly property var view: older ? column.view : null
    readonly property int count: view ? view.count : 0
    readonly property real besideMin: 400
    readonly property real share: count > 1 ? Math.max(lower, Math.min(wanted, view.width - besideMin)) : wanted

    onLowerChanged: apply()
    onUpperChanged: apply()
    onWantedChanged: apply()
    onShareChanged: apply()
    onCountChanged: apply()
    onViewChanged: apply()
    Component.onCompleted: apply()

    function apply() {
        if (!column) return
        if (!older) {
            column.minimumWidth = lower
            column.maximumWidth = upper
            column.preferredWidth = wanted
            return
        }
        of.implicitWidth = share
        if (!view) return
        view.columnWidth = Math.min(share, 300) // also the least a page beside gets
        for (const page of view.contentChildren)
            if (page !== of) page.Kirigami.ColumnView.reservedSpace = share
    }
}
