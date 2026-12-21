package app.pim.mobile.ui

import androidx.compose.foundation.clickable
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
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.PushPin
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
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
    val co = rememberCoroutineScope()
    val memo = section == "memo"

    val folders by produceState(emptyList<JSONObject>(), rev, section) { value = if (memo) emptyList() else io { Pim.core.noteFolders() }.objects() }
    val items by produceState(emptyList<JSONObject>(), rev, section, query, folder, archived) {
        value = io { if (memo) Pim.core.listItems("memo", query, archived) else Pim.core.listNotes(folder, query) }.objects()
    }

    Box(modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
            OutlinedTextField(
                query, { query = it }, Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp),
                placeholder = { Text(if (memo) "Search memos" else "Search notes") },
                leadingIcon = { Icon(Icons.Filled.Search, null) }, singleLine = true,
            )
            Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (memo) {
                    FilterChip(!archived, { archived = false }, { Text("Memos") })
                    FilterChip(archived, { archived = true }, { Text("Archived") })
                } else {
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
                LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(12.dp, 4.dp, 12.dp, 88.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    items(items, key = { it.str("id") }) { item -> ItemCard(item, memo) { open(item.str("id")) } }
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

private fun memoColor(name: String): Color? = when (name) {
    "red" -> Color(0x33E57373); "orange" -> Color(0x33FFB74D); "yellow" -> Color(0x33FFF176)
    "green" -> Color(0x3381C784); "blue" -> Color(0x3364B5F6); "purple" -> Color(0x33BA68C8)
    "" -> null
    else -> runCatching { Color(android.graphics.Color.parseColor(name)).copy(alpha = 0.2f) }.getOrNull()
}

@Composable
private fun ItemCard(item: JSONObject, memo: Boolean, onClick: () -> Unit) {
    val tint = memoColor(item.str("color"))
    Card(
        Modifier.fillMaxWidth().clickable(onClick = onClick),
        colors = if (tint != null) CardDefaults.cardColors(containerColor = tint) else CardDefaults.cardColors(),
    ) {
        Column(Modifier.padding(14.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (item.optBoolean("pinned")) {
                    Icon(Icons.Filled.PushPin, "Pinned", Modifier.size(16.dp), tint = MaterialTheme.colorScheme.primary)
                    Spacer(Modifier.width(6.dp))
                }
                val title = item.str("title")
                if (title.isNotBlank() || !memo) {
                    Text(title.ifBlank { "Untitled" }, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            val preview = item.optJSONArray("preview")
            val lines = if (preview != null) List(preview.length()) { preview.optString(it) } else emptyList()
            val text = lines.take(if (memo) 8 else 3).joinToString("\n")
            if (text.isNotBlank()) {
                Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = if (memo) 8 else 3, overflow = TextOverflow.Ellipsis)
            }
            if (item.str("folder").isNotEmpty() && !memo) {
                Text(item.str("folder"), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
            }
        }
    }
}
