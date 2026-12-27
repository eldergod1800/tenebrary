package app.pim.mobile.ui

import androidx.compose.material.icons.Icons
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.material.icons.automirrored.outlined.ListAlt
import androidx.compose.material.icons.outlined.Inbox
import androidx.compose.material.icons.outlined.Flag
import androidx.compose.material.icons.outlined.Notifications
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AssistChip
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.OutlinedTextField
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
import androidx.compose.ui.text.input.ImeAction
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
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.ui.platform.LocalContext
import java.time.LocalDate
import java.time.LocalTime

@OptIn(ExperimentalMaterial3Api::class, androidx.compose.foundation.layout.ExperimentalLayoutApi::class)
@Composable
fun TaskSheet(id: String, onDismiss: () -> Unit) {
    val rev by Pim.revision.collectAsState()
    val t by produceState<JSONObject?>(null, rev, id) { value = io { Pim.core.taskDetail(id) }.obj() }
    val lists by produceState(emptyList<String>(), rev) {
        value = io { Pim.core.taskOverview() }.obj().optJSONArray("lists")?.let { a -> List(a.length()) { a.getJSONObject(it).str("name") } } ?: emptyList()
    }
    val co = rememberCoroutineScope()
    val opener = LocalOpener.current
    val notes by produceState("", rev, id) {
        value = io { Pim.core.noteBlocks(id) }.obj().optJSONArray("blocks")?.toString()?.objects().orEmpty().joinToString("\n") { b ->
            val t = b.str("text")
            when (b.str("kind")) {
                "bullet", "numbered" -> "• $t"
                "check" -> (if (b.optBoolean("checked")) "☑ " else "☐ ") + t
                "table" -> "(table)"; "image" -> "(picture)"; "file" -> "📎 $t"
                else -> t
            }
        }.trim()
    }
    var title by remember(id) { mutableStateOf<String?>(null) }
    var tags by remember(id) { mutableStateOf<String?>(null) }
    var dueText by remember { mutableStateOf("") }
    var repeatText by remember { mutableStateOf("") }
    var subtask by remember { mutableStateOf("") }
    var pickDate by remember { mutableStateOf(false) }
    var pickTime by remember { mutableStateOf(false) }
    val clock24 = app.pim.mobile.Display.clock24

    fun patch(p: JSONObject, after: () -> Unit = {}) = co.launch {
        try {
            io { Pim.core.updateTask(id, p.toString()) }
            Pim.changed()
            after()
        } catch (e: Exception) {
            Pim.notices.value = e.reason()
        }
    }

    fun saveTitle() {
        val cur = t ?: return
        val new = title?.trim() ?: return
        if (new.isNotEmpty() && new != cur.str("title")) patch(JSONObject().put("title", new))
    }

    fun tagText(task: JSONObject?) = task?.optJSONArray("tags")?.let { a -> List(a.length()) { "#" + a.getString(it) } }.orEmpty().joinToString(" ")
    // what's typed, if it's something else than what's saved
    fun newTags(): JSONObject? {
        val list = (tags ?: return null).split(Regex("[\\s,]+")).map { it.trimStart('#') }.filter { it.isNotEmpty() }
        return if (list.joinToString(" ") { "#$it" } == tagText(t)) null else JSONObject().put("tags", org.json.JSONArray(list))
    }
    fun saveTags() { newTags()?.let { patch(it) } }

    DisposableEffect(id) {
        val draft: suspend () -> Unit = {
            newTags()?.let { io { Pim.core.updateTask(id, it.toString()) }; Pim.changed() }
            val new = title?.trim().orEmpty()
            if (new.isNotEmpty() && new != t?.str("title")) {
                io { Pim.core.updateTask(id, JSONObject().put("title", new).toString()) }
                Pim.changed()
            }
        }
        Pim.drafts.add(draft)
        onDispose { Pim.drafts.remove(draft) }
    }

    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(onDismissRequest = { co.launch { Pim.saveDrafts(); onDismiss() } }, sheetState = sheet) {
        val task = t
        if (task == null || !task.has("id")) {
            Text("Loading…", Modifier.padding(24.dp))
            return@ModalBottomSheet
        }
        LaunchedEffect(task.str("id")) { if (title == null) title = task.str("title"); if (tags == null) tags = tagText(task) }
        Column(
            Modifier.fillMaxWidth().imePadding().verticalScroll(rememberScrollState()).padding(horizontal = 20.dp).padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                TaskCheck(task.optBoolean("done"), task.optInt("priority")) { done ->
                    co.launch {
                        try {
                            val msg = io { Pim.core.setTaskDone(id, done) }
                            if (msg.isNotEmpty()) Pim.notices.value = msg
                            Pim.changed()
                        } catch (e: Exception) {
                            Pim.notices.value = e.reason()
                        }
                    }
                }
                Spacer(Modifier.width(12.dp))
                OutlinedTextField(
                    title ?: "", { title = it }, Modifier.weight(1f), label = { Text("Task") },
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { saveTitle() }),
                )
            }
            if (task.optBoolean("tickedToday")) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Ticked today. This is the next one.", Modifier.weight(1f), style = MaterialTheme.typography.bodySmall)
                    TextButton(onClick = {
                        co.launch {
                            runCatching { io { Pim.core.setTaskDone(id, false) } }.onFailure { Pim.notices.value = it.reason() }
                            Pim.changed()
                        }
                    }) { Text("Undo") }
                }
            }
            if (task.str("parentTitle").isNotEmpty()) {
                Text("Subtask of “${task.str("parentTitle")}”", style = MaterialTheme.typography.bodySmall)
            }

            // Due date and time
            val dueDate = task.optJSONObject("due")?.str("date").orEmpty()
            val dueTime = task.optJSONObject("due")?.takeIf { !it.isNull("time") }?.str("time").orEmpty()
            fun setDue(date: String, time: String) =
                patch(JSONObject().put("due", JSONObject().put("date", date).put("time", time.ifEmpty { JSONObject.NULL })))
            Text("Due", style = MaterialTheme.typography.titleSmall)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (task.str("dueText").isNotEmpty()) {
                    AssistChip(onClick = {}, label = { Text(task.str("dueText")) })
                    TextButton(onClick = { patch(JSONObject().put("due", JSONObject.NULL)) }) { Text("Clear") }
                }
                TextButton(onClick = { pickDate = true }) { Text("Pick a date…") }
                TextButton(onClick = { pickTime = true }) { Text(if (dueTime.isEmpty()) "Add a time…" else "Change time…") }
                if (dueTime.isNotEmpty()) TextButton(onClick = { setDue(dueDate, "") }) { Text("No time") }
                for (q in listOf("today", "tomorrow", "next week")) {
                    TextButton(onClick = {
                        co.launch {
                            val d = io { Pim.core.parseDue(q) }.obj()
                            if (d.has("date")) setDue(d.str("date"), dueTime) // a set time stays
                        }
                    }) { Text(q.replaceFirstChar { it.uppercase() }) }
                }
            }
            if (pickDate) {
                // Material's picker works in UTC midnights; month and year can be changed in it
                val cur = task.optJSONObject("due")?.str("date")?.let { runCatching { LocalDate.parse(it) }.getOrNull() }
                val state = rememberDatePickerState(initialSelectedDateMillis = (cur ?: LocalDate.now()).toEpochDay() * 86_400_000L)
                DatePickerDialog(
                    onDismissRequest = { pickDate = false },
                    confirmButton = {
                        TextButton(enabled = state.selectedDateMillis != null, onClick = {
                            state.selectedDateMillis?.let { ms ->
                                setDue(LocalDate.ofEpochDay(Math.floorDiv(ms, 86_400_000L)).toString(), dueTime) // a set time stays
                            }
                            pickDate = false
                        }) { Text("Set date") }
                    },
                    dismissButton = { TextButton(onClick = { pickDate = false }) { Text("Cancel") } },
                ) { DatePicker(state) }
            }
            if (pickTime) {
                val start = remember { runCatching { LocalTime.parse(dueTime) }.getOrNull() ?: LocalTime.of((LocalTime.now().hour + 1) % 24, 0) }
                val state = rememberTimePickerState(start.hour, start.minute, clock24)
                AlertDialog(
                    onDismissRequest = { pickTime = false },
                    title = { Text("Due time") },
                    text = { TimePicker(state) },
                    confirmButton = {
                        TextButton(onClick = {
                            val time = LocalTime.of(state.hour, state.minute)
                            // without a day yet: today, or tomorrow if that's past
                            val day = dueDate.ifEmpty { LocalDate.now().plusDays(if (time > LocalTime.now()) 0 else 1).toString() }
                            setDue(day, time.toString())
                            pickTime = false
                        }) { Text("Set time") }
                    },
                    dismissButton = { TextButton(onClick = { pickTime = false }) { Text("Cancel") } },
                )
            }
            val duePreview by produceState(JSONObject(), dueText) { value = if (dueText.isBlank()) JSONObject() else io { Pim.core.parseDue(dueText) }.obj() }
            OutlinedTextField(
                dueText, { dueText = it }, Modifier.fillMaxWidth(),
                placeholder = { Text("Type a date: “fri 5pm”, “dec 29”, “in 3 days”") },
                supportingText = { if (duePreview.has("text")) Text("→ ${duePreview.str("text")}") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = {
                    if (duePreview.has("date")) patch(JSONObject().put("due", JSONObject().put("date", duePreview.str("date")).put("time", duePreview.opt("time")))) { dueText = "" }
                }),
            )

            // Reminders (minutes before the due time)
            if (task.optJSONObject("due") != null) {
                Text("Remind me", style = MaterialTheme.typography.titleSmall)
                val current = task.optJSONArray("reminders")?.let { a -> List(a.length()) { a.optLong(it) } } ?: emptyList()
                val hasTime = task.optJSONObject("due")?.let { !it.isNull("time") && it.optString("time").isNotEmpty() } ?: false
                val options = if (hasTime) listOf(0L to "On time", 15L to "15 min before", 60L to "1 hour before", 1440L to "1 day before")
                else listOf(0L to "${app.pim.mobile.Display.time("09:00")} that day", 1440L to "${app.pim.mobile.Display.time("09:00")} the day before")
                Picker(
                    "Remind me", options.map { (m, label) -> Pick("$m", label, Icons.Outlined.Notifications) }, current.map { "$it" }.toSet(),
                    { k -> val m = k.toLong(); patch(JSONObject().put("reminders", org.json.JSONArray(if (m in current) current - m else (current + m).sorted()))) },
                    multi = true, none = "No reminder",
                )
            }

            // Repeat
            Text("Repeat", style = MaterialTheme.typography.titleSmall)
            if (task.str("repeat").isNotEmpty()) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    AssistChip(onClick = {}, label = { Text(task.str("repeat")) })
                    TextButton(onClick = { patch(JSONObject().put("repeat", JSONObject.NULL)) }) { Text("Don't repeat") }
                }
            }
            val repPreview by produceState(JSONObject(), repeatText) { value = if (repeatText.isBlank()) JSONObject() else io { Pim.core.parseRepeat(repeatText) }.obj() }
            OutlinedTextField(
                repeatText, { repeatText = it }, Modifier.fillMaxWidth(),
                placeholder = { Text("“every week”, “every 2 days”, “every month”") },
                supportingText = { if (repPreview.has("text")) Text("→ ${repPreview.str("text")}") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = {
                    repPreview.optJSONObject("rule")?.let { rule -> patch(JSONObject().put("repeat", rule)) { repeatText = "" } }
                }),
            )

            // Priority and list
            Text("Priority", style = MaterialTheme.typography.titleSmall)
            Picker(
                "Priority", listOf(0 to "None", 1 to "Low", 2 to "Medium", 3 to "High").map { (p, label) -> Pick("$p", label, Icons.Outlined.Flag, tint = priorityColor(p)) },
                setOf("${task.optInt("priority")}"), { patch(JSONObject().put("priority", it.toInt())) },
            )
            Text("List", style = MaterialTheme.typography.titleSmall)
            Picker(
                "List", listOf(Pick("", "Inbox", Icons.Outlined.Inbox)) + lists.map { Pick(it, it, Icons.AutoMirrored.Outlined.ListAlt) },
                setOf(task.str("list")), { patch(JSONObject().put("list", it)) }, none = task.str("list"),
            )

            Text("Tags", style = MaterialTheme.typography.titleSmall)
            OutlinedTextField(
                tags ?: "", { tags = it }, Modifier.fillMaxWidth(), placeholder = { Text("#errands #truck") }, singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { saveTags() }),
            )

            Text("Notes", style = MaterialTheme.typography.titleSmall)
            OutlinedCard(onClick = { co.launch { Pim.saveDrafts(); opener.edit(id) } }, Modifier.fillMaxWidth()) {
                Text(
                    notes.ifEmpty { "Add notes…" }, Modifier.padding(16.dp),
                    color = if (notes.isEmpty()) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface,
                )
            }

            // Subtasks
            if (task.str("parent").isEmpty()) {
                Text("Subtasks", style = MaterialTheme.typography.titleSmall)
                val subs = task.optJSONArray("subtaskItems")?.toString()?.objects() ?: emptyList()
                for (s in subs) {
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(vertical = 4.dp)) {
                        TaskCheck(s.optBoolean("done"), s.optInt("priority")) { done ->
                            co.launch {
                                io { Pim.core.setTaskDone(s.str("id"), done) }
                                Pim.changed()
                            }
                        }
                        Spacer(Modifier.width(12.dp))
                        Column {
                            Text(s.str("title"))
                            s.str("noteLine").takeIf { it.isNotEmpty() }?.let {
                                Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        }
                    }
                }
                OutlinedTextField(
                    subtask, { subtask = it }, Modifier.fillMaxWidth(), placeholder = { Text("Add a subtask") }, singleLine = true,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = {
                        val text = subtask.trim()
                        if (text.isNotEmpty()) co.launch {
                            io { Pim.core.addSubtask(id, text) }
                            subtask = ""
                            Pim.changed()
                        }
                    }),
                )
            }

            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (task.str("status") == "wontdo") {
                    OutlinedButton(onClick = { patch(JSONObject().put("status", "open")) }) { Text("Reopen") }
                } else if (!task.optBoolean("done")) {
                    OutlinedButton(onClick = { patch(JSONObject().put("status", "wontdo")) }) { Text("Won't do") }
                }
                OutlinedButton(onClick = {
                    co.launch {
                        Pim.saveDrafts()
                        trash(task)
                        onDismiss()
                    }
                }) { Text("Delete", color = MaterialTheme.colorScheme.error) }
            }
        }
    }
}
