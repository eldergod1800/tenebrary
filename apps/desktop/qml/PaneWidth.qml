// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import org.kde.kirigami as Kirigami

/// How wide a list pane is. Older Kirigami (6.13, in Debian 13) has no
/// preferred, minimum and maximum width for a column. There this shares out
/// the room: the list gets its preferred width, or less (down to its minimum)
/// when the page beside it would be too narrow.
QtObject {
    id: pane
    required property Item of
    property real minimum: 0
    property real maximum: 0
    property real preferred: 0

    readonly property var column: of?.Kirigami.ColumnView ?? null
    readonly property bool older: column !== null && !("preferredWidth" in column)
    readonly property var view: older ? column.view : null
    readonly property int count: view ? view.count : 0
    readonly property real besideMin: 400
    readonly property real share: count > 1 ? Math.max(minimum, Math.min(preferred, view.width - besideMin)) : preferred

    onMinimumChanged: apply()
    onMaximumChanged: apply()
    onPreferredChanged: apply()
    onShareChanged: apply()
    onCountChanged: apply()
    onViewChanged: apply()
    Component.onCompleted: apply()

    function apply() {
        if (!column) return
        if (!older) {
            column.minimumWidth = minimum
            column.maximumWidth = maximum
            column.preferredWidth = preferred
            return
        }
        of.implicitWidth = share
        if (!view) return
        view.columnWidth = Math.min(share, 300) // also the least a page beside gets
        for (const page of view.contentChildren)
            if (page !== of) page.Kirigami.ColumnView.reservedSpace = share
    }
}
