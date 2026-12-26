package app.pim.mobile.ui

import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.material.icons.outlined.Notifications
import androidx.compose.material.icons.outlined.Upcoming
import androidx.compose.material.icons.outlined.Event
import androidx.compose.material.icons.outlined.NightsStay
import androidx.compose.material.icons.outlined.FavoriteBorder
import androidx.compose.material.icons.outlined.Cake
import android.text.format.DateFormat
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.outlined.CalendarMonth
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimePicker
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.draw.clip
import app.pim.mobile.Pim
import app.pim.mobile.io
import app.pim.mobile.obj
import app.pim.mobile.objects
import app.pim.mobile.reason
import app.pim.mobile.str
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject
import java.time.LocalDate
import java.time.LocalTime
import java.time.format.DateTimeFormatter

private class DateKind(val key: String, val many: String, val one: String, val icon: ImageVector, val dark: Color, val light: Color)

private val kinds = listOf(
    DateKind("birthday", "Birthdays", "Birthday", Icons.Outlined.Cake, Color(0xFFE8A25A), Color(0xFFA05C0C)),
    DateKind("anniversary", "Anniversaries", "Anniversary", Icons.Outlined.FavoriteBorder, Color(0xFFD07FD6), Color(0xFF9A3FA2)),
    DateKind("death", "In memory", "In memory", Icons.Outlined.NightsStay, Color(0xFF6EA8FE), Color(0xFF2A68C8)),
    DateKind("event", "Other", "Other", Icons.Outlined.Event, Color(0xFF5FB3A1), Color(0xFF23766A)),
)

@Composable
private fun tintOf(kind: String): Color = (kinds.find { it.key == kind } ?: kinds.last()).let { if (LocalInk.current.dark) it.dark else it.light }

private fun grouped(n: Long) = "%,d".format(n)

/** Important dates: how long until they come and since they happened. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DatesScreen(modifier: Modifier) {
    val rev by Pim.revision.collectAsState()
    val syncing by Pim.syncBusy.collectAsState()
    var scope by rememberSaveable { mutableStateOf("all") }
    var open by rememberSaveable { mutableStateOf<String?>(null) }
    var adding by remember { mutableStateOf(false) }
    val overview by produceState(JSONObject(), rev) { value = io { Pim.core.dateOverview() }.obj() }
    val dates by produceState(emptyList<JSONObject>(), rev, scope) { value = io { Pim.core.listDates(scope, "") }.objects() }

    Box(modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
            Picker(
                "Dates",
                listOf(Pick("all", "All dates", Icons.Outlined.CalendarMonth, overview.optInt("all")), Pick("soon", "Next 30 days", Icons.Outlined.Upcoming, overview.optInt("soon"))) +
                    kinds.map { Pick(it.key, it.many, it.icon, overview.optInt(it.key), tintOf(it.key), "Kinds") },
                setOf(scope), { scope = it }, Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
            )
            PullToRefreshBox(isRefreshing = syncing, onRefresh = { Pim.syncSoon(0) }, modifier = Modifier.weight(1f)) {
                if (dates.isEmpty()) {
                    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        Text(if (scope == "soon") "Nothing in the next 30 days." else "No dates here yet. Tap + to add one.", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(12.dp, 4.dp, 12.dp, 88.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    items(dates, key = { it.str("id") }) { d -> HoldMenu(d, "date", { open = d.str("id") }) { hold -> DateRow(d, hold) { open = d.str("id") } } }
                }
            }
        }
        FloatingActionButton(onClick = { adding = true }, modifier = Modifier.align(Alignment.BottomEnd).padding(16.dp)) { Icon(Icons.Filled.Add, "New date") }
    }
    if (adding) AddDate(onDone = { id -> adding = false; if (id != null) open = id })
    open?.let { id -> DateSheet(id, onDismiss = { open = null }) }
}

@Composable
private fun DateRow(d: JSONObject, onHold: () -> Unit, onClick: () -> Unit) {
    val c = MaterialTheme.colorScheme
    val tint = tintOf(d.str("kind"))
    val next = d.optJSONObject("next")
    val since = d.optJSONObject("since")
    val days = (next ?: since)?.optLong("days") ?: 0
    Surface(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).tapOrHold(onClick, onHold), shape = RoundedCornerShape(14.dp), color = c.surfaceContainerLow, border = BorderStroke(1.dp, c.outlineVariant)) {
        Row(Modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(
                Modifier.width(76.dp).height(58.dp).background(tint.copy(alpha = 0.15f), RoundedCornerShape(10.dp)),
                horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
            ) {
                Text(if (days == 0L) "Today" else grouped(days), color = tint, fontWeight = FontWeight.Bold, style = if (days > 99_999) MaterialTheme.typography.titleSmall else MaterialTheme.typography.titleMedium, maxLines = 1)
                if (days > 0) Text((if (days == 1L) "day " else "days ") + if (next != null) "to go" else "ago", style = MaterialTheme.typography.labelSmall, color = c.onSurfaceVariant, maxLines = 1)
            }
            Spacer(Modifier.width(14.dp))
            Column(Modifier.weight(1f)) {
                Text(d.str("title"), fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(listOf(d.str("dateText"), next?.str("years").orEmpty()).filter { it.isNotEmpty() }.joinToString(" · "), style = MaterialTheme.typography.bodyMedium, color = c.onSurfaceVariant)
                if (since != null) Text("${since.str("calendar")} ago", style = MaterialTheme.typography.bodySmall, color = c.onSurfaceVariant)
            }
        }
    }
}

/** Type a day ("3/14/1958", "March 14") or pick it. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun DayField(text: String, onText: (String) -> Unit, start: LocalDate?, onDone: () -> Unit, onPick: (String) -> Unit) {
    var pick by remember { mutableStateOf(false) }
    OutlinedTextField(
        text, onText, Modifier.fillMaxWidth(), label = { Text("Date") }, singleLine = true,
        placeholder = { Text("3/14/1958 or March 14") },
        supportingText = { Text("Leave out the year if you don't know it.") },
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { onDone() }),
        trailingIcon = { IconButton(onClick = { pick = true }) { Icon(Icons.Outlined.CalendarMonth, "Pick a day") } },
    )
    if (pick) {
        // Material's picker works in UTC midnights
        val state = rememberDatePickerState(initialSelectedDateMillis = (start ?: LocalDate.now()).toEpochDay() * 86_400_000L)
        DatePickerDialog(
            onDismissRequest = { pick = false },
            confirmButton = {
                TextButton(enabled = state.selectedDateMillis != null, onClick = {
                    state.selectedDateMillis?.let { onPick(LocalDate.ofEpochDay(Math.floorDiv(it, 86_400_000L)).toString()) }
                    pick = false
                }) { Text("Set date") }
            },
            dismissButton = { TextButton(onClick = { pick = false }) { Text("Cancel") } },
        ) { DatePicker(state) }
    }
}

@Composable
private fun AddDate(onDone: (String?) -> Unit) {
    val co = rememberCoroutineScope()
    var name by rememberSaveable { mutableStateOf("") }
    var day by rememberSaveable { mutableStateOf("") }
    var saving by remember { mutableStateOf(false) }
    val means by produceState("", day) { value = if (day.isBlank()) "" else io { Pim.core.parseDate(day) } }
    fun save() {
        if (saving || name.isBlank() || means.isEmpty()) return
        saving = true
        co.launch {
            try {
                val id = io { Pim.core.createDate("${name.trim()} ${day.trim()}") }
                Pim.changed()
                onDone(id)
            } catch (e: Exception) {
                Pim.notices.value = e.reason()
                saving = false
            }
        }
    }
    AlertDialog(
        onDismissRequest = { onDone(null) },
        title = { Text("New date") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    name, { name = it }, Modifier.fillMaxWidth(), label = { Text("What it's for") }, singleLine = true, placeholder = { Text("Mom's birthday") },
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Next),
                )
                DayField(day, { day = it }, null, onDone = { save() }, onPick = { day = it })
                if (day.isNotBlank()) Text(means.ifEmpty { "Can't read that date yet." }, style = MaterialTheme.typography.bodyMedium, color = if (means.isEmpty()) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.primary)
            }
        },
        confirmButton = { TextButton(enabled = name.isNotBlank() && means.isNotEmpty() && !saving, onClick = { save() }) { Text("Add") } },
        dismissButton = { TextButton(onClick = { onDone(null) }) { Text("Cancel") } },
    )
}

private val ahead = listOf(0 to "On the day", 1 to "1 day before", 3 to "3 days", 7 to "1 week", 14 to "2 weeks", 30 to "30 days")

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun DateSheet(id: String, onDismiss: () -> Unit) {
    val rev by Pim.revision.collectAsState()
    val loaded by produceState<JSONObject?>(null, rev, id) { value = io { Pim.core.dateDetail(id) }.obj() }
    val co = rememberCoroutineScope()
    val clock24 = DateFormat.is24HourFormat(LocalContext.current)
    var title by remember(id) { mutableStateOf<String?>(null) }
    var day by remember(id) { mutableStateOf<String?>(null) }
    var about by remember(id) { mutableStateOf<String?>(null) }
    var pickTime by remember { mutableStateOf(false) }

    /** What was typed and isn't saved yet. */
    fun typed(): List<JSONObject> {
        val cur = loaded?.takeIf { it.has("id") } ?: return emptyList()
        val out = mutableListOf<JSONObject>()
        title?.trim()?.let { if (it.isNotEmpty() && it != cur.str("title")) out += JSONObject().put("title", it) }
        about?.trim()?.let { if (it != cur.str("description")) out += JSONObject().put("description", it) }
        // last: it may be refused
        day?.trim()?.let { if (it.isNotEmpty() && it != cur.str("dateText")) out += JSONObject().put("date", it) }
        return out
    }
    suspend fun save(patches: List<JSONObject>) {
        if (patches.isEmpty()) return
        try {
            io { for (p in patches) Pim.core.updateDate(id, p.toString()) }
        } catch (e: Exception) {
            Pim.notices.value = e.reason()
        }
        Pim.changed()
    }
    // survives the sheet closing
    fun saveTyped() { val p = typed(); Pim.scope.launch { save(p) } }
    fun patch(p: JSONObject) { co.launch { save(listOf(p)) } }

    val pending by rememberUpdatedState(::typed)
    DisposableEffect(id) {
        val draft: suspend () -> Unit = { save(pending()) }
        Pim.drafts.add(draft)
        onDispose { Pim.drafts.remove(draft) }
    }

    ModalBottomSheet(onDismissRequest = { saveTyped(); onDismiss() }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        val d = loaded
        if (d == null || !d.has("id")) {
            Text("Loading…", Modifier.padding(24.dp))
            return@ModalBottomSheet
        }
        LaunchedEffect(d.str("id")) {
            if (title == null) title = d.str("title")
            if (about == null) about = d.str("description")
        }
        LaunchedEffect(d.str("dateText")) { day = d.str("dateText") }
        val tint = tintOf(d.str("kind"))
        val next = d.optJSONObject("next")
        val since = d.optJSONObject("since")
        Column(
            Modifier.fillMaxWidth().imePadding().verticalScroll(rememberScrollState()).padding(horizontal = 20.dp).padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            OutlinedTextField(
                title ?: "", { title = it }, Modifier.fillMaxWidth(), label = { Text("What it's for") }, singleLine = true,
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { saveTyped() }),
            )
            if (next != null) {
                val n = next.optLong("days")
                Count(
                    "Until", if (n == 0L) "Today" else if (n == 1L) "1 day" else "${grouped(n)} days", tint,
                    listOfNotNull(
                        listOf(next.str("dateText"), next.str("years")).filter { it.isNotEmpty() }.joinToString(" · "),
                        next.str("weeks").takeIf { n >= 7 }, next.str("calendar").takeIf { n >= 31 },
                    ),
                )
            }
            if (since != null) {
                val n = since.optLong("days")
                Count("Since", since.str("calendar"), tint, listOfNotNull(since.str("daysText"), since.str("weeks").takeIf { n >= 7 }, since.str("months").takeIf { n >= 31 }))
            }
            DayField(
                day ?: "", { day = it }, runCatching { LocalDate.parse(d.str("date")) }.getOrNull(),
                onDone = { saveTyped() }, onPick = { patch(JSONObject().put("date", it)) },
            )
            Picker("Kind", kinds.map { Pick(it.key, it.one, it.icon, tint = tintOf(it.key)) }, setOf(d.str("kind")), { patch(JSONObject().put("kind", it)) })
            val yearly = d.optBoolean("yearly")
            val fixed = d.optBoolean("noYear")
            Row(Modifier.fillMaxWidth().clickable(enabled = !fixed) { patch(JSONObject().put("yearly", !yearly)) }, verticalAlignment = Alignment.CenterVertically) {
                Text("Comes every year", Modifier.weight(1f))
                Switch(yearly, { patch(JSONObject().put("yearly", it)) }, enabled = !fixed)
            }

            Text("Remind me", style = MaterialTheme.typography.titleSmall)
            val on = d.optJSONArray("reminders")?.let { a -> List(a.length()) { a.optInt(it) } } ?: emptyList()
            Picker(
                "Remind me", (ahead + on.filter { r -> ahead.none { it.first == r } }.map { it to "$it days" }).map { (n, label) -> Pick("$n", label, Icons.Outlined.Notifications) },
                on.map { "$it" }.toSet(), { k -> val n = k.toInt(); patch(JSONObject().put("reminders", JSONArray(if (n in on) on - n else on + n))) }, multi = true, none = "No reminder",
            )
            val time = runCatching { LocalTime.parse(d.str("time")) }.getOrDefault(LocalTime.of(9, 0))
            if (on.isNotEmpty()) OutlinedButton(onClick = { pickTime = true }) { Text("At ${time.format(DateTimeFormatter.ofPattern(if (clock24) "HH:mm" else "h:mm a"))}") }
            if (pickTime) {
                val state = rememberTimePickerState(time.hour, time.minute, clock24)
                AlertDialog(
                    onDismissRequest = { pickTime = false },
                    title = { Text("Remind me at") },
                    text = { TimePicker(state) },
                    confirmButton = { TextButton(onClick = { patch(JSONObject().put("time", "%02d:%02d".format(java.util.Locale.ROOT, state.hour, state.minute))); pickTime = false }) { Text("Set time") } },
                    dismissButton = { TextButton(onClick = { pickTime = false }) { Text("Cancel") } },
                )
            }

            OutlinedTextField(
                about ?: "", { about = it }, Modifier.fillMaxWidth(), label = { Text("Description") }, minLines = 3,
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = { saveTyped(); onDismiss() }) { Text("Done") }
                OutlinedButton(onClick = {
                    co.launch {
                        try {
                            io { Pim.core.deleteItem(id) }
                            Pim.changed()
                            Pim.notices.value = "Moved to the trash."
                            onDismiss()
                        } catch (e: Exception) {
                            Pim.notices.value = e.reason()
                        }
                    }
                }) { Text("Delete", color = MaterialTheme.colorScheme.error) }
            }
        }
    }
}

@Composable
private fun Count(label: String, big: String, tint: Color, lines: List<String>) {
    Surface(Modifier.fillMaxWidth(), shape = RoundedCornerShape(14.dp), color = tint.copy(alpha = 0.12f), border = BorderStroke(1.dp, tint.copy(alpha = 0.4f))) {
        Column(Modifier.padding(14.dp)) {
            Text(label.uppercase(), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(big, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
            for (l in lines) Text(l, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
