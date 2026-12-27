package app.pim.mobile.ui

import androidx.compose.ui.focus.focusProperties
import androidx.compose.runtime.LaunchedEffect
import kotlinx.coroutines.delay
import androidx.compose.material.icons.outlined.Archive
import androidx.compose.material.icons.automirrored.outlined.StickyNote2
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.PushPin
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.compositeOver
import app.pim.mobile.Pim
import app.pim.mobile.io
import app.pim.mobile.objects
import app.pim.mobile.reason
import app.pim.mobile.str
import kotlinx.coroutines.launch
import org.json.JSONObject

/** Notes (section "note", with folders) or memos ("memo", with archive). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NotesScreen(section: String, modifier: Modifier, open: (String) -> Unit) {
    val rev by Pim.revision.collectAsState()
    val syncing by Pim.syncBusy.collectAsState()
    var query by rememberSaveable(section) { mutableStateOf("") }
    var folder by rememberSaveable(section) { mutableStateOf("*") }
    var archived by rememberSaveable(section) { mutableStateOf(false) }
    var searching by rememberSaveable(section) { mutableStateOf(false) }
    var menu by remember { mutableStateOf(false) }
    var picking by remember { mutableStateOf(false) }
    val ctx = LocalContext.current
    var sameSize by remember { mutableStateOf(MemoLook.sameSize(ctx)) }
    val co = rememberCoroutineScope()
    val memo = section == "memo"
    // After typing in the folder list, Android gives focus to the first text
    // field when the list closes, and the keyboard would stay over the notes.
    var canSearch by remember { mutableStateOf(true) }
    LaunchedEffect(picking) {
        if (picking) canSearch = false
        else if (!canSearch) { delay(400); canSearch = true }
    }

    val folders by produceState(emptyList<JSONObject>(), rev, section) { value = if (memo) emptyList() else io { Pim.core.noteFolders() }.objects().also { all -> if (!memo && folder != "*" && folder != "" && all.none { it.str("path") == folder }) folder = "*" } } // renamed or deleted elsewhere
    // null until loaded: an empty list would lose the place scrolled to
    val loaded by produceState<List<JSONObject>?>(null, rev, section, query, folder, archived) {
        value = io { if (memo) Pim.core.listItems("memo", query, archived) else Pim.core.listNotes(folder, query) }.objects()
    }

    val items = loaded ?: emptyList()

    Box(modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
            if (memo) CaptureBar(Modifier.padding(start = 12.dp, end = 12.dp, top = 10.dp, bottom = 4.dp))
            if (!memo || searching) {
                OutlinedTextField(
                    query, { query = it }, Modifier.focusProperties { canFocus = canSearch }.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp),
                    placeholder = { Text(if (memo) "Search memos" else "Search notes") },
                    leadingIcon = { Icon(Icons.Filled.Search, null) }, singleLine = true, shape = RoundedCornerShape(16.dp),
                )
            }
            if (memo) {
                Row(Modifier.padding(start = 12.dp, end = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Picker(
                        "Memos", listOf(Pick("open", "Memos", Icons.AutoMirrored.Outlined.StickyNote2), Pick("archived", "Archived", Icons.Outlined.Archive)),
                        setOf(if (archived) "archived" else "open"), { archived = it == "archived" }, Modifier.weight(1f),
                    )
                    IconButton(onClick = { searching = !searching; if (!searching) query = "" }) {
                        Icon(if (searching) Icons.Filled.Close else Icons.Filled.Search, if (searching) "Close search" else "Search memos")
                    }
                    Box {
                        IconButton(onClick = { menu = true }) { Icon(Icons.Filled.MoreVert, "More") }
                        DropdownMenu(menu, { menu = false }) {
                            DropdownMenuItem(
                                text = { Text("Same size cards") },
                                trailingIcon = { if (sameSize) Icon(Icons.Filled.Check, "On") },
                                onClick = { sameSize = !sameSize; MemoLook.setSameSize(ctx, sameSize); menu = false },
                            )
                        }
                    }
                }
            } else {
                FolderButton(folder, items.size, onClick = { picking = true }, onClear = { folder = "*" }, modifier = Modifier.padding(start = 12.dp, end = 12.dp, bottom = 8.dp))
            }
            PullToRefreshBox(isRefreshing = syncing, onRefresh = { Pim.syncSoon(0) }, modifier = Modifier.weight(1f)) {
                if (loaded?.isEmpty() == true) {
                    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        Text(if (query.isNotBlank()) "Nothing matches." else if (memo) "No memos yet." else "No notes here yet.", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                if (loaded == null) Box(Modifier.fillMaxSize())
                else if (memo) MemoBoard(items, sameSize, open) else key(folder) { // each folder starts at the top
                    val list = rememberLazyListState()
                    // At the top, stay there: a note just moved or changed goes
                    // first, and would be hidden above what was the first one.
                    remember(items) {
                        Snapshot.withoutReadObservation { if (list.firstVisibleItemIndex == 0 && list.firstVisibleItemScrollOffset == 0) list.requestScrollToItem(0) }
                    }
                    LazyColumn(Modifier.fillMaxSize(), list, contentPadding = PaddingValues(12.dp, 4.dp, 12.dp, 88.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        items(items, key = { it.str("id") }) { item -> HoldMenu(item, "note", { open(item.str("id")) }) { hold -> NoteCard(item, hold) { open(item.str("id")) } } }
                    }
                }
            }
        }
        FloatingActionButton(
            onClick = {
                co.launch {
                    try {
                        val id = io {
                            val id = Pim.core.createItem(section, "")
                            if (!memo && folder != "*" && folder.isNotEmpty()) Pim.core.setFolder(id, folder)
                            id
                        }
                        Pim.changed()
                        open(id)
                    } catch (e: Exception) {
                        Pim.notices.value = e.reason()
                    }
                }
            },
            modifier = Modifier.align(Alignment.BottomEnd).padding(16.dp),
        ) { Icon(Icons.Filled.Add, if (memo) "New memo" else "New note") }
    }
    if (picking) FolderSheet(folders, folder, onMoved = { from, to -> if (folder == from || folder.startsWith("$from/")) folder = if (to.isEmpty()) "*" else to + folder.removePrefix(from) }, onPick = { folder = it; picking = false }, onDismiss = { picking = false })
}

@Composable
private fun NoteCard(item: JSONObject, onHold: () -> Unit, onClick: () -> Unit) {
    val c = MaterialTheme.colorScheme
    // a card in its main folder's colour, with a bar at the left, as on the desktop
    val tint = folderColor(item.str("folder"))
    Surface(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).tapOrHold(onClick, onHold), shape = RoundedCornerShape(14.dp),
        color = tint?.copy(alpha = 0.09f)?.compositeOver(c.surfaceContainerLow) ?: c.surfaceContainerLow, border = BorderStroke(1.dp, tint?.copy(alpha = 0.3f) ?: c.outlineVariant),
    ) {
        val bar = tint ?: c.outline.copy(alpha = 0.4f)
        Column(Modifier.drawBehind {
            drawRoundRect(bar, Offset(7.dp.toPx(), 10.dp.toPx()), Size(4.dp.toPx(), size.height - 20.dp.toPx()), CornerRadius(2.dp.toPx()))
        }.padding(start = 20.dp, end = 14.dp, top = 14.dp, bottom = 14.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (item.optBoolean("pinned")) {
                    Icon(Icons.Filled.PushPin, "Pinned", Modifier.size(16.dp), tint = c.primary)
                    Spacer(Modifier.width(6.dp))
                }
                Text(item.str("title").ifBlank { "Untitled" }, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            val preview = item.optJSONArray("preview")
            val lines = if (preview != null) List(preview.length()) { preview.optString(it) } else emptyList()
            val text = lines.take(3).joinToString("\n")
            if (text.isNotBlank()) {
                Text(text, style = MaterialTheme.typography.bodyMedium, color = c.onSurfaceVariant, maxLines = 3, overflow = TextOverflow.Ellipsis)
            }
            if (item.str("folder").isNotEmpty()) {
                Text(item.str("folder").split("/").joinToString(" › "), style = MaterialTheme.typography.labelSmall, color = tint ?: c.primary)
            }
        }
    }
}
