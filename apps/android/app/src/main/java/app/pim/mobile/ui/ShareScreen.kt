package app.pim.mobile.ui

import android.content.Context
import android.widget.Toast
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import app.pim.mobile.Attachments
import app.pim.mobile.Pim
import app.pim.mobile.Shared
import app.pim.mobile.io
import app.pim.mobile.reason
import kotlinx.coroutines.launch
import org.json.JSONArray

private val places = listOf("memo" to "Memo", "note" to "Note")

/** What was shared, to look at and change before it is saved. */
@Composable
fun ShareScreen(shared: Shared, close: () -> Unit) {
    val ctx = LocalContext.current.applicationContext
    val prefs = remember { ctx.getSharedPreferences("share", Context.MODE_PRIVATE) }
    var place by remember { mutableStateOf(prefs.getString("place", "memo") ?: "memo") }
    var title by remember { mutableStateOf(shared.title) }
    var text by remember { mutableStateOf(shared.text) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    val co = rememberCoroutineScope()

    fun save() {
        if (busy) return
        busy = true
        error = ""
        co.launch {
            try {
                io {
                    val files = JSONArray()
                    for (f in shared.files) files.put(Attachments.add(ctx, f))
                    Pim.core.saveShared(place, title, text, files.toString())
                }
                prefs.edit().putString("place", place).apply()
                Pim.changed()
                Toast.makeText(ctx, if (place == "memo") "Saved to Memos" else "Saved to Notes", Toast.LENGTH_SHORT).show()
                close()
            } catch (e: Exception) {
                // e.g. the other app took its file back while this was locked
                error = if (e is SecurityException || e is java.io.IOException) "Couldn't read the shared file. Share it again." else e.reason()
                busy = false
            }
        }
    }

    Scaffold(topBar = { BandBar("Save to Tenebrary", onBack = close) }) { pad ->
        Column(
            Modifier.padding(pad).fillMaxSize().imePadding().verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                places.forEachIndexed { i, (key, label) ->
                    SegmentedButton(place == key, { place = key }, SegmentedButtonDefaults.itemShape(i, places.size)) { Text(label) }
                }
            }
            OutlinedTextField(title, { title = it }, Modifier.fillMaxWidth(), label = { Text("Title") }, singleLine = true)
            OutlinedTextField(text, { text = it }, Modifier.fillMaxWidth(), label = { Text("Text") }, minLines = 4, maxLines = 14)
            if (shared.files.isNotEmpty()) Text(if (shared.files.size == 1) "With 1 file" else "With ${shared.files.size} files")
            if (error.isNotEmpty()) Text(error, color = MaterialTheme.colorScheme.error)
            Button(onClick = { save() }, enabled = !busy && (title.isNotBlank() || text.isNotBlank() || shared.files.isNotEmpty()), modifier = Modifier.fillMaxWidth()) {
                Text(if (busy) "Saving…" else "Save")
            }
        }
    }
}
