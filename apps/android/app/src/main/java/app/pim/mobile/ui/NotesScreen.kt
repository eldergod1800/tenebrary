package app.pim.mobile.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.horizontalScroll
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
import androidx.compose.foundation.rememberScrollState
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
import androidx.compose.material3.FilterChip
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
    val ctx = LocalContext.current
    var sameSize by remember { mutableStateOf(MemoLook.sameSize(ctx)) }
    val co = rememberCoroutineScope()
    val memo = section == "memo"

    val folders by produceState(emptyList<JSONObject>(), rev, section) { value = if (memo) emptyList() else io { Pim.core.noteFolders() }.objects() }
    val items by produceState(emptyList<JSONObject>(), rev, section, query, folder, archived) {
        value = io { if (memo) Pim.core.listItems("memo", query, archived) else Pim.core.listNotes(folder, query) }.objects()
    }

    Box(modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
            if (memo) CaptureBar(Modifier.padding(start = 12.dp, end = 12.dp, top = 10.dp, bottom = 4.dp))
            if (!memo || searching) {
                OutlinedTextField(
                    query, { query = it }, Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp),
                    placeholder = { Text(if (memo) "Search memos" else "Search notes") },
                    leadingIcon = { Icon(Icons.Filled.Search, null) }, singleLine = true, shape = RoundedCornerShape(16.dp),
                )
            }
            if (memo) {
                Row(Modifier.padding(start = 12.dp, end = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    FilterChip(!archived, { archived = false }, { Text("Memos") })
                    FilterChip(archived, { archived = true }, { Text("Archived") })
                    Spacer(Modifier.weight(1f))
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
                Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilterChip(folder == "*", { folder = "*" }, { Text("All notes") })
                    for (f in folders) {
                        val path = f.str("path")
                        val indent = "  ".repeat(f.optInt("depth"))
                        FilterChip(folder == path, { folder = path }, { Text(indent + f.str("name")) })
                    }
                }
            }
            PullToRefreshBox(isRefreshing = syncing, onRefresh = { Pim.syncSoon(0) }, modifier = Modifier.weight(1f)) {
                if (items.isEmpty()) {
                    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        Text(if (query.isNotBlank()) "Nothing matches." else if (memo) "No memos yet." else "No notes here yet.", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                if (memo) MemoBoard(items, sameSize, open) else LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(12.dp, 4.dp, 12.dp, 88.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    items(items, key = { it.str("id") }) { item -> NoteCard(item) { open(item.str("id")) } }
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
}

@Composable
private fun NoteCard(item: JSONObject, onClick: () -> Unit) {
    val c = MaterialTheme.colorScheme
    Surface(onClick = onClick, modifier = Modifier.fillMaxWidth(), shape = RoundedCornerShape(14.dp), color = c.surfaceContainerLow, border = BorderStroke(1.dp, c.outlineVariant)) {
        Column(Modifier.padding(14.dp)) {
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
                Text(item.str("folder"), style = MaterialTheme.typography.labelSmall, color = c.primary)
            }
        }
    }
}
