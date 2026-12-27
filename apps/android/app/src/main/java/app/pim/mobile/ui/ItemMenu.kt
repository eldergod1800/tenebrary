package app.pim.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.DriveFileMove
import androidx.compose.material.icons.automirrored.outlined.ListAlt
import androidx.compose.material.icons.automirrored.outlined.OpenInNew
import androidx.compose.material.icons.automirrored.outlined.StickyNote2
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.outlined.AutoStories
import androidx.compose.material.icons.outlined.Cake
import androidx.compose.material.icons.outlined.CreateNewFolder
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Folder
import androidx.compose.material.icons.outlined.Inbox
import androidx.compose.material.icons.outlined.Loop
import androidx.compose.material.icons.outlined.ShoppingCart
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.AssistChip
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.pim.mobile.Pim
import app.pim.mobile.io
import app.pim.mobile.obj
import app.pim.mobile.objects
import app.pim.mobile.str
import kotlinx.coroutines.launch
import org.json.JSONObject

/** An item to be moved, and the section it's in ("note", "memo", "task", …). */
class Moving(val item: JSONObject, val section: String)

/** Opens the "Move to" sheet; the main screen has it. */
val LocalMove = compositionLocalOf<(Moving) -> Unit> { {} }

/** Moves it to the trash; the message has an Undo. */
fun trash(item: JSONObject) {
    val id = item.str("id")
    Pim.undoable("Moved “${nameOf(item)}” to the trash", { Pim.core.deleteItem(id) }, { Pim.core.restoreItem(id) })
}

internal fun nameOf(item: JSONObject): String {
    val t = item.str("title").ifBlank { item.optJSONArray("preview")?.optString(0).orEmpty() }.ifBlank { "Untitled" }
    return if (t.length > 40) t.take(39) + "…" else t
}

/** Tap, or press and hold. */
@OptIn(ExperimentalFoundationApi::class)
fun Modifier.tapOrHold(onTap: () -> Unit, onHold: () -> Unit) = composed {
    val haptic = LocalHapticFeedback.current
    combinedClickable(onLongClickLabel = "More", onLongClick = { haptic.performHapticFeedback(HapticFeedbackType.LongPress); onHold() }, onClick = onTap)
}

/** A row or card with a menu; `content` gets what to call when it's held. */
@Composable
fun HoldMenu(item: JSONObject, section: String, onOpen: () -> Unit, modifier: Modifier = Modifier, content: @Composable (onHold: () -> Unit) -> Unit) {
    var menu by remember { mutableStateOf(false) }
    val move = LocalMove.current
    Box(modifier) {
        content { menu = true }
        DropdownMenu(menu, { menu = false }) {
            DropdownMenuItem(text = { Text("Open") }, leadingIcon = { Icon(Icons.AutoMirrored.Outlined.OpenInNew, null) }, onClick = { menu = false; onOpen() })
            DropdownMenuItem(text = { Text("Move to…") }, leadingIcon = { Icon(Icons.AutoMirrored.Outlined.DriveFileMove, null) }, onClick = { menu = false; move(Moving(item, section)) })
            DropdownMenuItem(text = { Text("Move to trash") }, leadingIcon = { Icon(Icons.Outlined.Delete, null) }, onClick = {
                menu = false
                trash(item)
            })
        }
    }
}

/** `path`: a note folder or a to-do list, "" = none / the Inbox. */
private class Place(val section: String, val path: String, val label: String, val icon: ImageVector, val name: String = label, val depth: Int = 0, val parent: Boolean = false)

private val sections = listOf(
    Place("note", "", "Notes", Icons.Outlined.Description), Place("memo", "", "Memos", Icons.AutoMirrored.Outlined.StickyNote2),
    Place("task", "", "To-dos", Icons.Outlined.Inbox, "the Inbox"), Place("habit", "", "Habits", Icons.Outlined.Loop),
    Place("journal", "", "Journal", Icons.Outlined.AutoStories), Place("date", "", "Important dates", Icons.Outlined.Cake),
)

/** Asks where to, warns if something would be lost, and moves. */
@Composable
fun MoveFlow(moving: Moving, onDone: () -> Unit) {
    var ask by remember(moving) { mutableStateOf<Pair<Place, String>?>(null) }
    val co = rememberCoroutineScope()
    val id = moving.item.str("id")
    fun move(p: Place) {
        Pim.undoable("Moved “${nameOf(moving.item)}” to ${p.name}", { Pim.core.moveItem(id, p.section, p.path) }, { Pim.core.undoMoveItem(id) })
        onDone()
    }
    val a = ask
    if (a == null) MoveSheet(moving, onPick = { p ->
        co.launch {
            val warning = io { Pim.core.moveWarning(id, p.section) }
            if (warning.isEmpty()) move(p) else ask = p to warning
        }
    }, onDismiss = onDone)
    else AlertDialog(
        onDismissRequest = onDone,
        title = { Text("Move to ${a.first.name}?") },
        text = { Text(a.second) },
        confirmButton = { TextButton(onClick = { move(a.first) }) { Text("Move") } },
        dismissButton = { TextButton(onClick = onDone) { Text("Cancel") } },
    )
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
private fun MoveSheet(moving: Moving, onPick: (Place) -> Unit, onDismiss: () -> Unit) {
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val co = rememberCoroutineScope()
    val keyboard = LocalSoftwareKeyboardController.current
    val focus = LocalFocusManager.current
    var find by remember { mutableStateOf("") }
    var folded by remember { mutableStateOf(emptySet<String>()) }
    val from = moving.section
    // a subtask isn't in its list by itself: it can be moved there to stand alone
    val here = when (from) { "note" -> moving.item.str("folder"); "task" -> moving.item.str("list"); else -> "" }
    val subtask = moving.item.str("parent").isNotEmpty()
    fun isHere(p: Place) = p.section == from && p.path == here && !subtask

    val places by produceState(emptyList<Place>()) {
        value = io {
            val notes = listOf(sections[0]) + Pim.core.noteFolders().objects().map { f ->
                Place("note", f.str("path"), f.str("name"), Icons.Outlined.Folder, f.str("path").split("/").joinToString(" › "), f.optInt("depth") + 1, f.optBoolean("hasChildren"))
            }
            val lists = Pim.core.taskOverview().obj().optJSONArray("lists")?.toString()?.objects() ?: emptyList()
            val tasks = listOf(Place("task", "", "To-dos (Inbox)", Icons.Outlined.Inbox, "the Inbox")) + lists.map { l ->
                Place("task", l.str("name"), l.str("name"), if (l.optBoolean("shopping")) Icons.Outlined.ShoppingCart else Icons.AutoMirrored.Outlined.ListAlt, depth = 1)
            }
            // where it is now comes first: that's the usual move
            if (from == "task") tasks + notes else notes + tasks
        }
    }
    fun pick(p: Place) {
        keyboard?.hide() // or it stays up and covers the list
        focus.clearFocus()
        co.launch { sheet.hide(); if (isHere(p)) onDismiss() else onPick(p) }
    }

    val q = find.trim()
    val typed = find.split("/").map { it.trim() }.filter { it.isNotEmpty() }.joinToString("/")
    val shown = if (q.isEmpty()) places.filter { p -> p.section != "note" || folded.none { p.path.startsWith("$it/") } }
    else (places + sections.filter { it.section != "note" && it.section != "task" }).filter { it.label.contains(q, true) || it.path.contains(q, true) || it.name.contains(q, true) }
    val isNew = typed.isNotEmpty() && places.none { it.section == "note" && it.path.equals(typed, true) }

    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheet) {
        BackHandler(enabled = find.isNotEmpty()) { find = "" }
        Text("Move “${nameOf(moving.item)}” to", Modifier.padding(horizontal = 20.dp), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold, maxLines = 2, overflow = TextOverflow.Ellipsis)
        OutlinedTextField(
            find, { find = it }, Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 10.dp),
            placeholder = { Text("Find a folder, list or section") }, leadingIcon = { Icon(Icons.Filled.Search, null) }, singleLine = true, shape = RoundedCornerShape(16.dp),
        )
        LazyColumn(Modifier.fillMaxWidth(), contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 10.dp, bottom = 28.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            if (q.isEmpty()) item("sections") {
                FlowRow(Modifier.fillMaxWidth().padding(horizontal = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (s in sections) if (s.section != from) AssistChip(onClick = { pick(s) }, label = { Text(s.label) }, leadingIcon = { Icon(s.icon, null, Modifier.size(18.dp)) })
                }
            }
            items(shown, key = { it.section + ":" + it.path }) { p ->
                val isFolded = p.path in folded
                PickRow(
                    if (q.isEmpty()) p.label else if (p.path.isEmpty()) p.label else p.name, isHere(p), { pick(p) }, p.icon, tint = if (p.section == "note" && p.path.isNotEmpty()) folderColor(p.path) else null,
                    depth = if (q.isEmpty()) p.depth else 0,
                    fold = if (q.isEmpty() && p.parent) isFolded else null, onFold = { folded = if (isFolded) folded - p.path else folded + p.path },
                )
            }
            if (isNew) item("new") {
                val name = typed.split("/").joinToString(" › ")
                PickRow("New note folder “$name”", false, { pick(Place("note", typed, typed, Icons.Outlined.Folder, name)) }, Icons.Outlined.CreateNewFolder, MaterialTheme.colorScheme.primary)
            }
        }
    }
}
