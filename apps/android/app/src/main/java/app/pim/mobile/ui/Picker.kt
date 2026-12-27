package app.pim.mobile.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.ExpandLess
import androidx.compose.material.icons.filled.ExpandMore
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch

/** One thing to choose. `group`: a heading shown above the first of a group. */
class Pick(val key: String, val label: String, val icon: ImageVector? = null, val count: Int = 0, val tint: Color? = null, val group: String = "")

/** Shows what is chosen; tapping opens the list to choose from. */
@Composable
fun PickButton(
    label: String, onClick: () -> Unit, modifier: Modifier = Modifier, icon: ImageVector? = null, tint: Color? = null, count: Int = 0, above: String = "",
    onClear: (() -> Unit)? = null, hint: String = "Choose",
) {
    val c = MaterialTheme.colorScheme
    // Holds the focus while the list is open. Without it Android gives focus to
    // the first text field once the list closes, and the keyboard pops up.
    val focus = remember { FocusRequester() }
    Box(modifier.focusRequester(focus).focusable()) {
        Surface(onClick = { focus.requestFocus(); onClick() }, modifier = Modifier.fillMaxWidth(), shape = RoundedCornerShape(14.dp), color = c.surfaceContainerHigh, border = BorderStroke(1.dp, c.outlineVariant)) {
            Row(Modifier.heightIn(min = 52.dp).padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                if (icon != null) {
                    Icon(icon, null, Modifier.size(22.dp), tint = tint ?: c.primary)
                    Spacer(Modifier.width(12.dp))
                }
                Column(Modifier.weight(1f).padding(vertical = 6.dp)) {
                    if (above.isNotEmpty()) Text(above, style = MaterialTheme.typography.labelMedium, color = c.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(label, color = c.onSurface, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
                if (count > 0) Text("$count", Modifier.padding(horizontal = 8.dp), color = c.onSurfaceVariant)
                if (onClear != null) IconButton(onClick = onClear) { Icon(Icons.Filled.Close, "Show all") }
                Icon(Icons.Filled.ExpandMore, hint, Modifier.padding(end = 10.dp))
            }
        }
    }
}

/** A line in a list to choose from. `fold`: null, or whether what's under it is hidden. `onHold`: when it's pressed and held. */
@Composable
fun PickRow(
    label: String, current: Boolean, onClick: () -> Unit, icon: ImageVector? = null, tint: Color? = null, count: Int = 0, depth: Int = 0, check: Boolean = false,
    fold: Boolean? = null, onFold: () -> Unit = {}, onHold: (() -> Unit)? = null,
) {
    val c = MaterialTheme.colorScheme
    Surface(Modifier.fillMaxWidth(), shape = RoundedCornerShape(12.dp), color = if (current) c.secondaryContainer else Color.Transparent) {
        Row(
            (if (onHold != null) Modifier.tapOrHold(onClick, onHold) else Modifier.clickable(role = if (check) Role.Checkbox else Role.Button, onClick = onClick)).semantics { selected = current }
                .heightIn(min = 52.dp).padding(start = 12.dp + 22.dp * depth.coerceAtMost(6), end = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (icon != null) {
                Icon(icon, null, Modifier.size(22.dp), tint = tint ?: if (current) c.primary else c.onSurfaceVariant)
                Spacer(Modifier.width(14.dp))
            }
            Text(label, Modifier.weight(1f), fontWeight = if (current) FontWeight.SemiBold else null, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (count > 0) Text("$count", Modifier.padding(horizontal = 8.dp), color = c.onSurfaceVariant)
            if (current && count == 0 && fold == null) Icon(Icons.Filled.Check, "Chosen", Modifier.padding(horizontal = 8.dp).size(20.dp), tint = c.primary)
            if (fold != null) IconButton(onClick = onFold) { Icon(if (fold) Icons.Filled.ExpandMore else Icons.Filled.ExpandLess, if (fold) "Show subfolders of $label" else "Hide subfolders of $label") }
            else Spacer(Modifier.width(8.dp))
        }
    }
}

/**
 * A button with what's chosen, and its list. With `multi` several can be on;
 * each tap calls onPick with the one tapped. `action`: an extra line at the end.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Picker(
    title: String, options: List<Pick>, chosen: Set<String>, onPick: (String) -> Unit, modifier: Modifier = Modifier,
    multi: Boolean = false, none: String = "None", action: Pick? = null, onAction: () -> Unit = {}, canHold: (Pick) -> Boolean = { false }, onHold: (String) -> Unit = {}, hint: String = "",
) {
    var open by remember { mutableStateOf(false) }
    val on = options.filter { it.key in chosen }
    val one = on.singleOrNull().takeIf { !multi }
    PickButton(
        if (on.isEmpty()) none else on.joinToString(", ") { it.label }, onClick = { open = true }, modifier = modifier,
        icon = one?.icon ?: options.firstOrNull()?.icon?.takeIf { multi }, tint = one?.tint, count = one?.count ?: 0, hint = "Choose: $title",
    )
    if (!open) return
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val co = rememberCoroutineScope()
    fun close(then: () -> Unit = {}) { co.launch { sheet.hide(); open = false; then() } }
    ModalBottomSheet(onDismissRequest = { open = false }, sheetState = sheet) {
        Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(title, Modifier.weight(1f), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
            if (multi) TextButton(onClick = { close() }) { Text("OK") }
        }
        if (hint.isNotEmpty()) Text(hint, Modifier.padding(start = 20.dp, end = 20.dp, top = 2.dp), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        LazyColumn(Modifier.fillMaxWidth(), contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 10.dp, bottom = 28.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            options.forEachIndexed { i, o ->
                if (o.group.isNotEmpty() && o.group != options.getOrNull(i - 1)?.group) item("g:" + o.group) {
                    Text(o.group, Modifier.padding(start = 12.dp, top = 12.dp, bottom = 4.dp), style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                item("o:" + o.key) {
                    PickRow(o.label, o.key in chosen, icon = o.icon, tint = o.tint, count = o.count, check = multi, onClick = { if (multi) onPick(o.key) else close { onPick(o.key) } }, onHold = if (canHold(o)) ({ close { onHold(o.key) } }) else null)
                }
            }
            if (action != null) item("action") { PickRow(action.label, false, icon = action.icon, tint = MaterialTheme.colorScheme.primary, onClick = { close(onAction) }) }
        }
    }
}
