package app.pim.mobile.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.outlined.Repeat
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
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
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.pim.mobile.Pim
import app.pim.mobile.io
import app.pim.mobile.obj
import app.pim.mobile.objects
import app.pim.mobile.reason
import app.pim.mobile.str
import kotlinx.coroutines.launch
import org.json.JSONObject

private val views = listOf("view:today" to "Today", "view:inbox" to "Inbox", "view:next7" to "Next 7 days", "view:all" to "All", "view:completed" to "Completed")

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TodosScreen(modifier: Modifier) {
    val rev by Pim.revision.collectAsState()
    val syncing by Pim.syncBusy.collectAsState()
    var scope by rememberSaveable { mutableStateOf("view:today") }
    var line by rememberSaveable { mutableStateOf("") }
    var open by rememberSaveable { mutableStateOf<String?>(null) }
    val co = rememberCoroutineScope()

    val overview by produceState(JSONObject(), rev) { value = io { Pim.core.taskOverview() }.obj() }
    val tasks by produceState(emptyList<JSONObject>(), rev, scope) { value = io { Pim.core.listTasks(scope, "") }.objects() }

    // tasks and, under each open one, its subtasks: (depth, task)
    val rows = remember(tasks) {
        buildList {
            fun walk(t: JSONObject, depth: Int) {
                add(depth to t)
                if (!t.optBoolean("collapsed")) t.optJSONArray("subtaskItems")?.let { for (i in 0 until it.length()) walk(it.getJSONObject(i), depth + 1) }
            }
            tasks.forEach { walk(it, 0) }
        }
    }

    fun collapse(t: JSONObject, collapsed: Boolean) {
        co.launch {
            try {
                io { Pim.core.setTaskCollapsed(t.str("id"), collapsed) }
                Pim.changed()
            } catch (e: Exception) {
                Pim.notices.value = e.reason()
            }
        }
    }

    fun add() {
        val text = line.trim()
        if (text.isEmpty()) return
        co.launch {
            try {
                io { Pim.core.quickAddTask(text, scope) }
                line = ""
                Pim.changed()
            } catch (e: Exception) {
                Pim.notices.value = e.reason()
            }
        }
    }

    Column(modifier.fillMaxSize().imePadding()) {
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            val counts = overview.optJSONObject("views") ?: JSONObject()
            for ((key, label) in views) {
                val n = counts.optInt(key.removePrefix("view:"), 0)
                FilterChip(scope == key, { scope = key }, { Text(if (n > 0 && key != "view:completed") "$label $n" else label) })
            }
            val lists = overview.optJSONArray("lists")
            if (lists != null) for (i in 0 until lists.length()) {
                val l = lists.getJSONObject(i)
                val key = "list:" + l.str("name")
                FilterChip(scope == key, { scope = key }, { Text(l.str("name")) })
            }
        }
        PullToRefreshBox(isRefreshing = syncing, onRefresh = { Pim.syncSoon(0) }, modifier = Modifier.weight(1f)) {
            if (tasks.isEmpty()) {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Text(if (scope == "view:completed") "Nothing completed yet." else "Nothing to do here.", color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            LazyColumn(Modifier.fillMaxSize()) {
                items(rows, key = { it.second.str("id") }) { (depth, t) ->
                    TaskRow(t, depth, onOpen = {
                        open = t.str("id")
                        // opening a folded task also unfolds its subtasks
                        if (t.optBoolean("collapsed") && t.optInt("subtasks") > 0) collapse(t, false)
                    }, onCollapse = { collapse(t, !t.optBoolean("collapsed")) }, onToggle = { done ->
                        co.launch {
                            try {
                                val msg = io { Pim.core.setTaskDone(t.str("id"), done) }
                                if (msg.isNotEmpty()) Pim.notices.value = msg
                                Pim.changed()
                            } catch (e: Exception) {
                                Pim.notices.value = e.reason()
                            }
                        }
                    })
                    HorizontalDivider(Modifier.padding(start = 72.dp + 28.dp * depth))
                }
            }
        }
        Surface(tonalElevation = 3.dp) {
            Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                OutlinedTextField(
                    line, { line = it }, Modifier.weight(1f),
                    placeholder = { Text("Add a task: “Call mom fri 5pm !2”") },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { add() }),
                )
                IconButton(onClick = { add() }, enabled = line.isNotBlank()) { Icon(Icons.AutoMirrored.Filled.Send, "Add") }
            }
        }
    }

    open?.let { id -> TaskSheet(id, onDismiss = { open = null }) }
}

@Composable
fun TaskCheck(done: Boolean, priority: Int, onToggle: (Boolean) -> Unit) {
    val color = priorityColor(priority) ?: MaterialTheme.colorScheme.outline
    Surface(
        shape = CircleShape,
        border = BorderStroke(2.dp, color),
        color = if (done) color else MaterialTheme.colorScheme.surface,
        modifier = Modifier.size(24.dp).clickable { onToggle(!done) },
    ) {
        if (done) Icon(Icons.Filled.Check, "Done", tint = MaterialTheme.colorScheme.surface, modifier = Modifier.padding(2.dp))
    }
}

@Composable
private fun TaskRow(t: JSONObject, depth: Int, onOpen: () -> Unit, onCollapse: () -> Unit, onToggle: (Boolean) -> Unit) {
    val done = t.optBoolean("done")
    Row(Modifier.fillMaxWidth().clickable(onClick = onOpen).padding(start = 28.dp * depth, end = 16.dp, top = 4.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        // the arrow's space stays, so the checkboxes line up
        Box(Modifier.width(36.dp).height(44.dp), contentAlignment = Alignment.Center) {
            if (t.optInt("subtasks") > 0) {
                val closed = t.optBoolean("collapsed")
                IconButton(onClick = onCollapse) {
                    Icon(
                        if (closed) Icons.AutoMirrored.Filled.KeyboardArrowRight else Icons.Filled.KeyboardArrowDown,
                        if (closed) "Show subtasks" else "Hide subtasks",
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
        TaskCheck(done, t.optInt("priority"), onToggle)
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(
                t.str("title").ifBlank { "Untitled" },
                maxLines = 2, overflow = TextOverflow.Ellipsis,
                textDecoration = if (done) TextDecoration.LineThrough else null,
                color = if (done) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface,
            )
            t.str("noteLine").takeIf { it.isNotEmpty() }?.let {
                Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            val bits = buildList {
                t.str("dueText").takeIf { it.isNotEmpty() }?.let { add(it) }
                if (depth == 0) t.str("list").takeIf { it.isNotEmpty() }?.let { add(it) }
            }
            if (bits.isNotEmpty() || t.str("repeat").isNotEmpty()) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    if (t.str("repeat").isNotEmpty()) {
                        Icon(Icons.Outlined.Repeat, null, Modifier.size(14.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                        Spacer(Modifier.width(4.dp))
                    }
                    Text(
                        bits.joinToString(" · "),
                        style = MaterialTheme.typography.bodySmall,
                        color = if (t.optBoolean("overdue")) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}
