package app.pim.mobile.ui

import android.text.format.DateUtils
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.DeleteForever
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.pim.mobile.Pim
import app.pim.mobile.io
import app.pim.mobile.objects
import app.pim.mobile.reason
import app.pim.mobile.str
import kotlinx.coroutines.launch
import org.json.JSONObject

private val names = mapOf("note" to "Note", "memo" to "Memo", "task" to "To-do", "habit" to "Habit", "journal" to "Journal", "date" to "Date")

/** What was deleted: put it back, or delete it for good. */
@Composable
fun TrashScreen(modifier: Modifier) {
    val rev by Pim.revision.collectAsState()
    val items by produceState<List<JSONObject>?>(null, rev) { value = io { Pim.core.trashItems() }.objects() }
    // what's asked about: one item, or all of them (no id)
    var ask by remember { mutableStateOf<JSONObject?>(null) }

    fun run(block: () -> Unit) = Pim.scope.launch {
        Pim.undo.value = null // its message may be about one of these
        try { block(); Pim.changed() } catch (e: Exception) { Pim.notices.value = e.reason() }
    }

    val list = items ?: return
    if (list.isEmpty()) {
        Text("Trash is empty.", modifier.padding(24.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
        return
    }
    LazyColumn(modifier.fillMaxSize()) {
        item {
            Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(if (list.size == 1) "1 item" else "${list.size} items", Modifier.weight(1f), color = MaterialTheme.colorScheme.onSurfaceVariant)
                TextButton(onClick = { ask = JSONObject() }) { Text("Empty trash", color = MaterialTheme.colorScheme.error) }
            }
        }
        items(list, key = { it.str("id") }) { t ->
            Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp, top = 6.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(nameOf(t), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(
                        "${names[t.str("section")] ?: ""} · ${DateUtils.getRelativeTimeSpanString(t.optLong("updated"))}",
                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                TextButton(onClick = { run { Pim.core.restoreItem(t.str("id")); Pim.notices.value = "Restored “${nameOf(t)}”" } }) { Text("Restore") }
                IconButton(onClick = { ask = t }) { Icon(Icons.Outlined.DeleteForever, "Delete forever", tint = MaterialTheme.colorScheme.error) }
            }
            HorizontalDivider()
        }
    }
    ask?.let { t ->
        val one = t.has("id")
        AlertDialog(
            onDismissRequest = { ask = null },
            title = { Text(if (one) "Delete “${nameOf(t)}” forever?" else "Empty the trash?") },
            text = { Text((if (one) "It" else if (list.size == 1) "1 item" else "${list.size} items") + " will be deleted on all your devices. This can't be undone.") },
            confirmButton = {
                TextButton(onClick = {
                    ask = null
                    run { if (one) Pim.core.purgeItem(t.str("id")) else Pim.core.emptyTrash() }
                }) { Text("Delete forever", color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { ask = null }) { Text("Cancel") } },
        )
    }
}
