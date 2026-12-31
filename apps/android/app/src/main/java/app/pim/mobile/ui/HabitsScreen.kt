package app.pim.mobile.ui

import androidx.compose.material.icons.outlined.Archive
import androidx.compose.material.icons.outlined.Loop
import androidx.compose.material.icons.outlined.Today
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.pim.mobile.Pim
import app.pim.mobile.io
import app.pim.mobile.obj
import app.pim.mobile.objects
import app.pim.mobile.reason
import app.pim.mobile.str
import kotlinx.coroutines.launch
import org.json.JSONObject

/** A habit's colour (its own, or the theme's). */
@Composable
fun habitColor(name: String): Color =
    runCatching { if (name.isBlank()) null else Color(android.graphics.Color.parseColor(name)) }.getOrNull()
        ?: when (name) {
            "red" -> Color(0xFFE57373); "orange" -> Color(0xFFFFB74D); "yellow" -> Color(0xFFFDD835)
            "green" -> Color(0xFF66BB6A); "blue" -> Color(0xFF42A5F5); "purple" -> Color(0xFFAB47BC)
            else -> MaterialTheme.colorScheme.primary
        }

/** Number without a pointless ".0". */
fun num(d: Double): String = if (d == Math.floor(d)) d.toLong().toString() else "%.1f".format(d)

fun habitAct(id: String, date: String, action: String, value: String = "") = Pim.scope.launch {
    try {
        io { Pim.core.habitCheck(id, date, action, value) }
        Pim.changed()
    } catch (e: Exception) {
        Pim.notices.value = e.reason()
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HabitsScreen(modifier: Modifier) {
    val rev by Pim.revision.collectAsState()
    val syncing by Pim.syncBusy.collectAsState()
    var scope by rememberSaveable { mutableStateOf("today") }
    var open by rememberSaveable { mutableStateOf<String?>(null) }
    var adding by remember { mutableStateOf(false) }
    val co = rememberCoroutineScope()
    val overview by produceState(JSONObject(), rev) { value = io { Pim.core.habitOverview() }.obj() }
    val loaded by produceState(emptyList<JSONObject>(), rev, scope) { value = io { Pim.core.listHabits(scope, "") }.objects() }
    // Keep rows where they first appeared: checking one off would otherwise
    // move it (done ones sort last) and the next tap would hit another habit.
    val firstSeen = remember(scope) { mutableMapOf<String, Int>() }
    val habits = loaded.onEach { firstSeen.getOrPut(it.str("id")) { firstSeen.size } }.sortedBy { firstSeen[it.str("id")] }

    Box(modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
            Picker(
                "Habits",
                listOf(
                    Pick("today", "Today", Icons.Outlined.Today, overview.optInt("today")), Pick("all", "All habits", Icons.Outlined.Loop, overview.optInt("all")),
                    Pick("archived", "Archived", Icons.Outlined.Archive, overview.optInt("archived")),
                ),
                setOf(scope), { scope = it }, Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
            )
            PullToRefreshBox(isRefreshing = syncing, onRefresh = { Pim.syncSoon(0) }, modifier = Modifier.weight(1f)) {
                if (habits.isEmpty()) {
                    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        Text(
                            when (scope) { "today" -> "Nothing left for today."; "archived" -> "No archived habits."; else -> "No habits yet. Tap + to start one." },
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 88.dp)) {
                    items(habits, key = { it.str("id") }) { h ->
                        HoldMenu(h, "habit", { open = h.str("id") }) { hold -> HabitRow(h, hold, onOpen = { open = h.str("id") }) }
                        HorizontalDivider(Modifier.padding(start = 76.dp))
                    }
                }
            }
        }
        FloatingActionButton(onClick = { adding = true }, modifier = Modifier.align(Alignment.BottomEnd).padding(16.dp)) {
            Icon(Icons.Filled.Add, "New habit")
        }
    }

    if (adding) {
        var name by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { adding = false },
            title = { Text("New habit") },
            text = { OutlinedTextField(name, { name = it }, singleLine = true, placeholder = { Text("“Stretch”, “Drink water”, “Read”") }) },
            confirmButton = {
                TextButton(enabled = name.isNotBlank(), onClick = {
                    val n = name.trim()
                    adding = false
                    co.launch {
                        try {
                            val id = io { Pim.core.createHabit(n) }
                            Pim.changed()
                            open = id
                        } catch (e: Exception) {
                            Pim.notices.value = e.reason()
                        }
                    }
                }) { Text("Create") }
            },
            dismissButton = { TextButton(onClick = { adding = false }) { Text("Cancel") } },
        )
    }
    open?.let { id -> HabitSheet(id, onDismiss = { open = null }) }
}

/** Today's button: tap = done / one more step; long press = open. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun HabitButton(h: JSONObject, size: Int = 44, onLongClick: () -> Unit = {}) {
    val color = habitColor(h.str("color"))
    val done = h.optBoolean("doneToday")
    val skipped = h.optBoolean("skippedToday")
    val check = h.str("goal") == "check"
    val value = h.optDouble("valueToday", 0.0)
    Surface(
        shape = CircleShape,
        color = if (done) color else Color.Transparent,
        border = if (h.optBoolean("offToday")) BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.6f))
            else BorderStroke(2.5.dp, if (skipped) MaterialTheme.colorScheme.outlineVariant else color),
        modifier = Modifier.size(size.dp).combinedClickable(
            onClick = {
                if (check) habitAct(h.str("id"), "", "toggle")
                else habitAct(h.str("id"), "", "add", num(h.optDouble("step", 1.0)))
            },
            onLongClick = onLongClick,
        ),
    ) {
        Box(contentAlignment = Alignment.Center) {
            when {
                done && check -> Icon(Icons.Filled.Check, "Done", tint = MaterialTheme.colorScheme.surface)
                !check && value > 0 -> Text(num(value), fontSize = 13.sp, color = if (done) MaterialTheme.colorScheme.surface else color)
                skipped -> Text("–", color = MaterialTheme.colorScheme.outline)
            }
        }
    }
}

/** A day dot: done, partial, skipped, missed, pending, off, out. */
@Composable
fun DayDot(state: String, color: Color, size: Int = 12, modifier: Modifier = Modifier) {
    val outline = MaterialTheme.colorScheme.outlineVariant
    val (fill, edge) = when (state) {
        "done" -> color to color
        "partial" -> color.copy(alpha = 0.45f) to color
        "skipped" -> outline to outline
        "missed" -> Color.Transparent to MaterialTheme.colorScheme.error.copy(alpha = 0.6f)
        "pending" -> Color.Transparent to color
        "off" -> Color.Transparent to outline.copy(alpha = 0.4f)
        else -> Color.Transparent to Color.Transparent
    }
    Box(modifier.size(size.dp).background(fill, CircleShape).border(1.5.dp, edge, CircleShape))
}

@Composable
private fun HabitRow(h: JSONObject, onHold: () -> Unit, onOpen: () -> Unit) {
    val color = habitColor(h.str("color"))
    Row(Modifier.fillMaxWidth().tapOrHold(onOpen, onHold).padding(horizontal = 16.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        HabitButton(h, onLongClick = onOpen)
        Spacer(Modifier.width(16.dp))
        Column(Modifier.weight(1f)) {
            val off = h.optBoolean("offToday")
            Text(h.str("title"), style = MaterialTheme.typography.bodyLarge, color = if (off) MaterialTheme.colorScheme.onSurfaceVariant else Color.Unspecified)
            val next = if (!off) "" else h.str("nextText").let { if (it.isEmpty()) "not today" else "next: $it" }
            val bits = listOf(h.str("progressText"), h.str("scheduleText"), next).filter { it.isNotEmpty() }
            Text(bits.joinToString(" · "), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Row(Modifier.padding(top = 6.dp), horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                val week = h.optJSONArray("week")
                if (week != null) for (i in 0 until week.length()) DayDot(week.getJSONObject(i).str("state"), color)
            }
        }
        val streak = h.optInt("streak")
        if (streak > 0) {
            val unit = when (h.str("streakUnit")) { "weeks" -> "wk"; "months" -> "mo"; else -> "d" }
            Text("$streak$unit", style = MaterialTheme.typography.titleMedium, color = color, textAlign = TextAlign.End)
        }
    }
}
