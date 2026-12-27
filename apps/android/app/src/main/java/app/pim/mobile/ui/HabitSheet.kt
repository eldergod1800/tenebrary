package app.pim.mobile.ui

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Loop
import androidx.compose.material.icons.outlined.Repeat
import androidx.compose.material.icons.outlined.DateRange
import androidx.compose.material.icons.outlined.Today
import androidx.compose.material.icons.outlined.Timer
import androidx.compose.material.icons.outlined.Numbers
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Card
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.pim.mobile.Display
import app.pim.mobile.Pim
import app.pim.mobile.io
import app.pim.mobile.obj
import app.pim.mobile.reason
import app.pim.mobile.str
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

private val colors = listOf("" to "Default", "red" to "Red", "orange" to "Orange", "yellow" to "Yellow", "green" to "Green", "blue" to "Blue", "purple" to "Purple")
/** As shown, Sunday first; the numbers are the saved ones (1 = Monday). */
private val weekdays = listOf(7 to "S", 1 to "M", 2 to "T", 3 to "W", 4 to "T", 5 to "F", 6 to "S")

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HabitSheet(id: String, onDismiss: () -> Unit) {
    val rev by Pim.revision.collectAsState()
    val h by produceState<JSONObject?>(null, rev, id) { value = io { Pim.core.habitDetail(id, 18) }.obj() }
    val co = rememberCoroutineScope()
    var title by remember(id) { mutableStateOf<String?>(null) }
    var note by remember(id) { mutableStateOf<String?>(null) }
    var reminder by remember { mutableStateOf("") }
    var pickDay by remember { mutableStateOf<JSONObject?>(null) }

    fun patch(p: JSONObject) = co.launch {
        try {
            io { Pim.core.updateHabit(id, p.toString()) }
            Pim.changed()
        } catch (e: Exception) {
            Pim.notices.value = e.reason()
        }
    }

    fun saveText() {
        val cur = h ?: return
        title?.trim()?.let { if (it.isNotEmpty() && it != cur.str("title")) patch(JSONObject().put("title", it)) }
        note?.let { if (it != cur.str("noteToday")) habitAct(id, "", "note", it) }
    }

    DisposableEffect(id) {
        val draft: suspend () -> Unit = {
            val cur = h
            val new = title?.trim().orEmpty()
            if (cur != null && new.isNotEmpty() && new != cur.str("title")) {
                io { Pim.core.updateHabit(id, JSONObject().put("title", new).toString()) }
                Pim.changed()
            }
            val n = note
            if (cur != null && n != null && n != cur.str("noteToday")) {
                io { Pim.core.habitCheck(id, "", "note", n) }
                Pim.changed()
            }
        }
        Pim.drafts.add(draft)
        onDispose { Pim.drafts.remove(draft) }
    }

    ModalBottomSheet(onDismissRequest = { saveText(); onDismiss() }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        val hb = h
        if (hb == null || !hb.has("id")) {
            Text("Loading…", Modifier.padding(24.dp))
            return@ModalBottomSheet
        }
        LaunchedEffect(hb.str("id")) {
            if (title == null) title = hb.str("title")
            if (note == null) note = hb.str("noteToday")
        }
        val color = habitColor(hb.str("color"))
        val goal = hb.str("goal")
        Column(
            Modifier.fillMaxWidth().imePadding().verticalScroll(rememberScrollState()).padding(horizontal = 20.dp).padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            OutlinedTextField(
                title ?: "", { title = it }, Modifier.fillMaxWidth(), label = { Text("Habit") }, singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { saveText() }),
            )

            // Today
            Row(verticalAlignment = Alignment.CenterVertically) {
                HabitButton(hb, size = 56)
                Spacer(Modifier.width(16.dp))
                Column(Modifier.weight(1f)) {
                    Text(hb.str("progressText").ifEmpty { if (hb.optBoolean("doneToday")) "Done today" else "Not done yet today" })
                    Text(hb.str("scheduleText"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                if (goal != "check") {
                    val step = num(hb.optDouble("step", 1.0))
                    TextButton(onClick = { habitAct(id, "", "add", "-$step") }) { Text("−$step") }
                    TextButton(onClick = { habitAct(id, "", "add", step) }) { Text("+$step") }
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (hb.optBoolean("skippedToday")) OutlinedButton(onClick = { habitAct(id, "", "unskip") }) { Text("Don't skip today") }
                else OutlinedButton(onClick = { habitAct(id, "", "skip") }) { Text("Skip today") }
            }
            OutlinedTextField(
                note ?: "", { note = it }, Modifier.fillMaxWidth(), label = { Text("Note for today") },
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { saveText() }),
            )

            // Stats
            val st = hb.optJSONObject("stats") ?: JSONObject()
            val unit = when (st.str("unit")) { "weeks" -> "week"; "months" -> "month"; else -> "day" }
            val cur = st.optInt("current")
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Stat("Streak", "$cur $unit${if (cur == 1) "" else "s"}", Modifier.weight(1f))
                Stat("Best", "${st.optInt("best")}", Modifier.weight(1f))
                Stat("30 days", "${(st.optDouble("rate30", 0.0) * 100).toInt()}%", Modifier.weight(1f))
                Stat("Times", "${st.optInt("total")}", Modifier.weight(1f))
            }

            // History: columns are weeks (Sun–Sat), newest on the right.
            Text("History", style = MaterialTheme.typography.titleSmall)
            val days = hb.optJSONArray("history")
            if (days != null) {
                val weeks = days.length() / 7
                val dot = (16 * LocalDensity.current.fontScale.coerceIn(1f, 1.7f)).toInt() // as tall as the letters
                Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        for ((_, d) in weekdays) Text(d, style = MaterialTheme.typography.labelSmall, modifier = Modifier.size(dot.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Row(Modifier.horizontalScroll(rememberScrollState(Int.MAX_VALUE)), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    for (w in 0 until weeks) Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        for (r in 0 until 7) {
                            val day = days.getJSONObject(w * 7 + r)
                            val state = day.str("state")
                            DayDot(state, color, dot, Modifier.clickable(enabled = state != "out") { pickDay = day })
                        }
                    }
                    }
                }
                Text("Tap a day to change it.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }

            // Settings
            Text("Goal", style = MaterialTheme.typography.titleSmall)
            Picker(
                "Goal", listOf(Pick("check", "Yes / no", Icons.Outlined.CheckCircle), Pick("count", "A number", Icons.Outlined.Numbers), Pick("minutes", "Minutes", Icons.Outlined.Timer)),
                setOf(goal), { patch(JSONObject().put("goal", it)) },
            )
            if (goal != "check") {
                var target by remember(hb.optDouble("rawTarget")) { mutableStateOf(num(hb.optDouble("rawTarget", 1.0))) }
                var unitText by remember(hb.str("rawUnit")) { mutableStateOf(hb.str("rawUnit")) }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedTextField(
                        target, { target = it }, Modifier.weight(1f), label = { Text(if (goal == "minutes") "Minutes a day" else "How many a day") }, singleLine = true,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal, imeAction = ImeAction.Done),
                        keyboardActions = KeyboardActions(onDone = { target.toDoubleOrNull()?.let { patch(JSONObject().put("target", it)) } }),
                    )
                    if (goal == "count") OutlinedTextField(
                        unitText, { unitText = it }, Modifier.weight(1f), label = { Text("Unit (glasses …)") }, singleLine = true,
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                        keyboardActions = KeyboardActions(onDone = { patch(JSONObject().put("unit", unitText)) }),
                    )
                }
            }

            Text("How often", style = MaterialTheme.typography.titleSmall)
            val sched = hb.optJSONObject("schedule") ?: JSONObject().put("kind", "daily")
            val kind = sched.str("kind")
            Picker(
                "How often",
                listOf(
                    Pick("daily", "Every day", Icons.Outlined.Today), Pick("weekdays", "Some days", Icons.Outlined.DateRange),
                    Pick("per_week", "Times a week", Icons.Outlined.Repeat), Pick("every_n_days", "Every few days", Icons.Outlined.Loop),
                ),
                setOf(kind),
                { k ->
                    val next = JSONObject().put("kind", k)
                    when (k) {
                        "weekdays" -> next.put("days", JSONArray(listOf(1, 2, 3, 4, 5)))
                        "per_week" -> next.put("times", 3)
                        "every_n_days" -> next.put("n", 2)
                    }
                    if (k != kind) patch(JSONObject().put("schedule", next)) // keeps the days set
                },
            )
            when (kind) {
                "weekdays" -> {
                    val on = sched.optJSONArray("days")?.let { a -> List(a.length()) { a.optInt(it) } } ?: emptyList()
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        for ((d, letter) in weekdays) {
                            val sel = d in on
                            Surface(
                                shape = CircleShape,
                                color = if (sel) color else MaterialTheme.colorScheme.surfaceVariant,
                                modifier = Modifier.size(38.dp).clickable {
                                    val next = if (sel) on - d else (on + d).sorted()
                                    if (next.isNotEmpty()) patch(JSONObject().put("schedule", JSONObject().put("kind", "weekdays").put("days", JSONArray(next))))
                                },
                            ) {
                                Text(letter, Modifier.fillMaxWidth().wrapContentHeight(), textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                                    color = if (sel) MaterialTheme.colorScheme.surface else MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        }
                    }
                }
                "per_week", "every_n_days" -> {
                    val key = if (kind == "per_week") "times" else "n"
                    val n = sched.optInt(key, 1)
                    val max = if (kind == "per_week") 7 else 365
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        TextButton(enabled = n > 1, onClick = { patch(JSONObject().put("schedule", JSONObject().put("kind", kind).put(key, n - 1))) }) { Text("−") }
                        Text(if (kind == "per_week") "$n times a week" else "Every $n days")
                        TextButton(enabled = n < max, onClick = { patch(JSONObject().put("schedule", JSONObject().put("kind", kind).put(key, n + 1))) }) { Text("+") }
                    }
                }
            }

            Text("Reminders", style = MaterialTheme.typography.titleSmall)
            val times = hb.optJSONArray("reminders")?.let { a -> List(a.length()) { a.optString(it) } } ?: emptyList()
            Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                for (t in times) FilterChip(true, { patch(JSONObject().put("reminders", JSONArray(times - t))) }, { Text("${Display.time(t)}  ✕") })
                OutlinedTextField(
                    reminder, { reminder = it }, Modifier.width(150.dp), placeholder = { Text(Display.time("08:30")) }, singleLine = true,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = {
                        val t = Pim.core.parseTime(reminder.trim().let { if (Regex("^\\d{4}$").matches(it)) it.substring(0, 2) + ":" + it.substring(2) else it })
                        if (t.isNotEmpty()) {
                            patch(JSONObject().put("reminders", JSONArray(times + t)))
                            reminder = ""
                        } else Pim.notices.value = "Use a time like 8:30 AM or 21:15."
                    }),
                )
            }

            Text("Color", style = MaterialTheme.typography.titleSmall)
            Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for ((c, label) in colors) {
                    Surface(
                        shape = CircleShape,
                        color = if (c.isEmpty()) MaterialTheme.colorScheme.primary else habitColor(c),
                        border = if (hb.str("color") == c) androidx.compose.foundation.BorderStroke(3.dp, MaterialTheme.colorScheme.onSurface) else null,
                        modifier = Modifier.size(34.dp).clickable { patch(JSONObject().put("color", c)) },
                    ) {}
                }
            }

            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                val archived = hb.optBoolean("archived")
                OutlinedButton(onClick = { patch(JSONObject().put("archived", !archived)) }) { Text(if (archived) "Unarchive" else "Archive") }
                OutlinedButton(onClick = {
                    co.launch {
                        Pim.saveDrafts()
                        trash(hb)
                        onDismiss()
                    }
                }) { Text("Delete", color = MaterialTheme.colorScheme.error) }
            }
        }
    }

    pickDay?.let { day -> DayDialog(id, day, h, onDone = { pickDay = null }) }
}

@Composable
private fun Stat(label: String, value: String, modifier: Modifier) {
    Card(modifier) {
        Column(Modifier.padding(10.dp)) {
            Text(value, style = MaterialTheme.typography.titleMedium)
            Text(label, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/** Change one past day: done / not done, an amount, skipped. */
@Composable
private fun DayDialog(id: String, day: JSONObject, h: JSONObject?, onDone: () -> Unit) {
    val date = day.str("date")
    val goal = h?.str("goal") ?: "check"
    var amount by remember { mutableStateOf(num(day.optDouble("value", 0.0)).takeIf { it != "0" } ?: "") }
    androidx.compose.material3.AlertDialog(
        onDismissRequest = onDone,
        title = { Text(java.time.LocalDate.parse(date).format(java.time.format.DateTimeFormatter.ofPattern("EEE, MMM d"))) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (goal == "check") {
                    FilledTonalButton(onClick = { habitAct(id, date, "toggle"); onDone() }) {
                        Text(if (day.str("state") == "done") "Mark not done" else "Mark done")
                    }
                } else {
                    OutlinedTextField(
                        amount, { amount = it }, label = { Text(if (goal == "minutes") "Minutes" else "Amount") }, singleLine = true,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal),
                    )
                    FilledTonalButton(onClick = { habitAct(id, date, "set", amount.ifBlank { "0" }); onDone() }) { Text("Save") }
                }
                if (day.str("state") == "skipped") TextButton(onClick = { habitAct(id, date, "unskip"); onDone() }) { Text("Don't skip this day") }
                else TextButton(onClick = { habitAct(id, date, "skip"); onDone() }) { Text("Skip this day (keeps the streak)") }
                TextButton(onClick = { habitAct(id, date, "clear"); onDone() }) { Text("Clear") }
            }
        },
        confirmButton = { TextButton(onClick = onDone) { Text("Close") } },
    )
}
