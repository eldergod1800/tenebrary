package app.pim.mobile.ui

import androidx.compose.material.icons.automirrored.outlined.ListAlt
import androidx.compose.material.icons.outlined.Checklist
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.DateRange
import androidx.compose.material.icons.outlined.Inbox
import androidx.compose.material.icons.outlined.Today
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.outlined.Repeat
import androidx.compose.material.icons.outlined.ShoppingCart
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.TextButton
import androidx.compose.material3.ExperimentalMaterial3Api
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

private fun viewIcon(key: String) = when (key) {
    "view:today" -> Icons.Outlined.Today
    "view:inbox" -> Icons.Outlined.Inbox
    "view:next7" -> Icons.Outlined.DateRange
    "view:completed" -> Icons.Outlined.CheckCircle
    else -> Icons.Outlined.Checklist
}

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

    val lists = overview.optJSONArray("lists")?.toString()?.objects() ?: emptyList()
    val shopping = lists.any { it.optBoolean("shopping") && scope == "list:" + it.str("name") }
    val ticked = if (shopping) tasks.count { it.optBoolean("done") } else 0
    var newList by rememberSaveable { mutableStateOf(false) }

    fun toggle(t: JSONObject, done: Boolean) {
        co.launch {
            try {
                val msg = io { Pim.core.setTaskDone(t.str("id"), done) }
                if (msg.isNotEmpty()) Pim.notices.value = msg
                Pim.changed()
            } catch (e: Exception) {
                Pim.notices.value = e.reason()
            }
        }
    }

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
        val counts = overview.optJSONObject("views") ?: JSONObject()
        Picker(
            "To-dos",
            views.map { (key, label) ->
                Pick(key, label, viewIcon(key), if (key == "view:completed") 0 else counts.optInt(key.removePrefix("view:")))
            } + lists.sortedBy { it.optBoolean("shopping") }.map { l ->
                val shop = l.optBoolean("shopping")
                Pick("list:" + l.str("name"), l.str("name"), if (shop) Icons.Outlined.ShoppingCart else Icons.AutoMirrored.Outlined.ListAlt, l.optInt("count"), group = if (shop) "Shopping lists" else "Lists")
            },
            setOf(scope), { scope = it }, Modifier.padding(horizontal = 12.dp, vertical = 8.dp), none = scope.removePrefix("list:"),
            action = Pick("", "New list", Icons.Filled.Add), onAction = { newList = true },
        )
        if (shopping) Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp).height(40.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("${tasks.size - ticked} to buy", Modifier.weight(1f), color = MaterialTheme.colorScheme.onSurfaceVariant)
            if (ticked > 0) TextButton(onClick = {
                co.launch {
                    try {
                        val n = io { Pim.core.clearTicked(scope.removePrefix("list:")) }.toInt()
                        Pim.notices.value = if (n == 1) "1 item moved to the trash." else "$n items moved to the trash."
                        Pim.changed()
                    } catch (e: Exception) {
                        Pim.notices.value = e.reason()
                    }
                }
            }) { Text("Clear ticked ($ticked)") }
        }
        PullToRefreshBox(isRefreshing = syncing, onRefresh = { Pim.syncSoon(0) }, modifier = Modifier.weight(1f)) {
            if (tasks.isEmpty()) {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Text(if (scope == "view:completed") "Nothing completed yet." else if (shopping) "Nothing to buy." else "Nothing to do here.", color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            LazyColumn(Modifier.fillMaxSize()) {
                items(rows, key = { it.second.str("id") }) { (depth, t) ->
                    fun openIt() {
                        open = t.str("id")
                        // opening a folded task also unfolds its subtasks
                        if (t.optBoolean("collapsed") && t.optInt("subtasks") > 0) collapse(t, false)
                    }
                    HoldMenu(t, "task", ::openIt) { hold ->
                        TaskRow(t, depth, onHold = hold, onOpen = ::openIt, onCollapse = { collapse(t, !t.optBoolean("collapsed")) }, onToggle = { done -> toggle(t, done) }, shopping = shopping)
                    }
                    HorizontalDivider(Modifier.padding(start = 72.dp + 28.dp * depth))
                }
            }
        }
        Surface(tonalElevation = 3.dp) {
            Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                OutlinedTextField(
                    line, { line = it }, Modifier.weight(1f),
                    placeholder = { Text(if (shopping) "Add an item" else "Add a task: “Call mom fri 5pm !2”") },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { add() }),
                )
                IconButton(onClick = { add() }, enabled = line.isNotBlank()) { Icon(Icons.AutoMirrored.Filled.Send, "Add") }
            }
        }
    }

    if (newList) {
        var name by rememberSaveable { mutableStateOf("") }
        var shop by rememberSaveable { mutableStateOf(shopping) }
        AlertDialog(
            onDismissRequest = { newList = false },
            title = { Text("New list") },
            text = {
                Column {
                    OutlinedTextField(name, { name = it }, label = { Text("List name") }, singleLine = true)
                    Row(Modifier.fillMaxWidth().clickable { shop = !shop }, verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(shop, { shop = it })
                        Text("Shopping list")
                    }
                }
            },
            confirmButton = {
                TextButton(enabled = name.isNotBlank(), onClick = {
                    co.launch {
                        try {
                            val n = io { Pim.core.addTaskList(name).also { if (shop) Pim.core.setShoppingList(it, true) } }
                            Pim.changed()
                            scope = "list:$n"
                            newList = false
                        } catch (e: Exception) {
                            Pim.notices.value = e.reason()
                        }
                    }
                }) { Text("Create") }
            },
            dismissButton = { TextButton(onClick = { newList = false }) { Text("Cancel") } },
        )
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
private fun TaskRow(t: JSONObject, depth: Int, onHold: () -> Unit, onOpen: () -> Unit, onCollapse: () -> Unit, onToggle: (Boolean) -> Unit, shopping: Boolean = false) {
    val done = t.optBoolean("done")
    // in the store the whole row ticks; the (i) opens it
    Row(Modifier.fillMaxWidth().tapOrHold({ if (shopping) onToggle(!done) else onOpen() }, onHold).padding(start = 28.dp * depth, end = 16.dp, top = 4.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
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
                if (depth == 0 && !shopping) t.str("list").takeIf { it.isNotEmpty() }?.let { add(it) }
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
        if (shopping) IconButton(onClick = onOpen) { Icon(Icons.Outlined.Info, "Details", tint = MaterialTheme.colorScheme.onSurfaceVariant) }
    }
}
