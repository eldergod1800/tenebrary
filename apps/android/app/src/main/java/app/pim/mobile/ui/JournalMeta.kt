package app.pim.mobile.ui

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.AssistChip
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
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
import androidx.compose.ui.unit.dp
import app.pim.mobile.Pim
import app.pim.mobile.io
import app.pim.mobile.obj
import app.pim.mobile.reason
import app.pim.mobile.str
import kotlinx.coroutines.launch
import org.json.JSONObject

/** Day, time, mood, place, weather and star of a journal entry. */
@Composable
fun JournalMeta(id: String) {
    val rev by Pim.revision.collectAsState()
    val e by produceState(JSONObject(), rev, id) { value = io { Pim.core.journalEntry(id) }.obj() }
    val co = rememberCoroutineScope()
    var dialog by remember { mutableStateOf<String?>(null) } // "date", "time", "location", "weather"

    fun patch(p: JSONObject) = co.launch {
        try {
            io { Pim.core.updateJournal(id, p.toString()) }
            Pim.changed()
        } catch (ex: Exception) {
            Pim.notices.value = ex.reason()
        }
    }

    Column(Modifier.fillMaxWidth().padding(bottom = 8.dp)) {
        Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            AssistChip(onClick = { dialog = "date" }, label = { Text(dayText(e.str("date"))) })
            AssistChip(onClick = { dialog = "time" }, label = { Text(e.str("time").ifEmpty { "Add time" }) })
            AssistChip(onClick = { dialog = "location" }, label = { Text(e.str("location").ifEmpty { "Add place" }) })
            AssistChip(onClick = { dialog = "weather" }, label = { Text(e.str("weather").ifEmpty { "Add weather" }) })
        }
        Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            val mood = e.optInt("mood")
            moods.forEachIndexed { i, label ->
                val m = i + 1
                FilterChip(
                    mood == m, { patch(JSONObject().put("mood", if (mood == m) 0 else m)) }, { Text(label) },
                    colors = FilterChipDefaults.filterChipColors(selectedContainerColor = moodColor(m).copy(alpha = 0.35f)),
                )
            }
        }
    }

    dialog?.let { field ->
        var text by remember(field) { mutableStateOf(if (field == "date") "" else e.str(field)) }
        val parsed by produceState("", text, field) { value = if (field == "date" && text.isNotBlank()) io { Pim.core.parseJournalDate(text) } else "" }
        fun save() {
            when (field) {
                "date" -> if (parsed.isNotEmpty()) patch(JSONObject().put("date", parsed)) else { Pim.notices.value = "Try “yesterday”, “monday” or “dec 20”."; return }
                else -> patch(JSONObject().put(field, text.trim()))
            }
            dialog = null
        }
        AlertDialog(
            onDismissRequest = { dialog = null },
            title = { Text(when (field) { "date" -> "Which day?"; "time" -> "Time (24-hour)"; "location" -> "Place"; else -> "Weather" }) },
            text = {
                OutlinedTextField(
                    text, { text = it }, singleLine = true, modifier = Modifier.width(280.dp),
                    placeholder = { Text(when (field) { "date" -> "yesterday, monday, dec 20"; "time" -> "08:30"; "location" -> "Home"; else -> "Sunny, 40°F" }) },
                    supportingText = { if (field == "date" && parsed.isNotEmpty()) Text("→ ${dayText(parsed)}") },
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { save() }),
                )
            },
            confirmButton = { TextButton(onClick = { save() }) { Text("Save") } },
            dismissButton = {
                if (field != "date") TextButton(onClick = { patch(JSONObject().put(field, "")); dialog = null }) { Text("Clear") }
                else TextButton(onClick = { dialog = null }) { Text("Cancel") }
            },
        )
    }
}
