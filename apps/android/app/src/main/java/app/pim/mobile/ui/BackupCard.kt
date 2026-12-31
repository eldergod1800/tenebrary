package app.pim.mobile.ui

import android.text.format.DateUtils
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import app.pim.mobile.AutoLock
import app.pim.mobile.Backup
import app.pim.mobile.Pim
import app.pim.mobile.io
import app.pim.mobile.reason
import kotlinx.coroutines.launch
import java.io.File

/** Settings → Backup: save everything to one encrypted file, or bring one back. */
@Composable
internal fun BackupCard() {
    val ctx = LocalContext.current.applicationContext
    val co = rememberCoroutineScope()
    var last by remember { mutableStateOf(Backup.last(ctx)) }
    var asking by remember { mutableStateOf(false) }
    // Only in memory: gone if Android ends the app while the file picker is open.
    var password by remember { mutableStateOf("") }
    var again by remember { mutableStateOf("") }
    var picked by remember { mutableStateOf<File?>(null) }
    var wrong by remember { mutableStateOf("") }
    var working by remember { mutableStateOf("") }
    var message by remember { mutableStateOf("") }
    var failed by remember { mutableStateOf(false) }

    fun say(text: String, error: Boolean = false) { message = text; failed = error }
    fun forget() { password = ""; again = ""; wrong = "" }

    val saver = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { to ->
        val pw = password
        forget()
        if (to == null) return@rememberLauncherForActivityResult
        co.launch {
            working = "Backing up…"
            try {
                Pim.saveDrafts()
                val what = io { Backup.save(ctx, to, pw) }
                last = Backup.last(ctx)
                say("Backup saved and checked: $what")
            } catch (e: Exception) {
                say(e.reason(), error = true)
            }
            working = ""
        }
    }

    fun restore(file: File, pw: String) {
        co.launch {
            working = "Restoring…"
            try {
                val done = io { Pim.core.restoreBackup(file.path, pw) }
                picked = null
                forget()
                file.delete()
                say(done)
                Pim.changed()
            } catch (e: Exception) {
                when (val r = e.reason()) {
                    "needs-password" -> picked = file
                    "Wrong password for this file." -> { picked = file; password = ""; wrong = r }
                    else -> { picked = null; forget(); file.delete(); say(r, error = true) }
                }
            }
            working = ""
        }
    }

    val opener = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { from ->
        if (from != null) co.launch {
            working = "Reading the file…"
            try {
                restore(io { Backup.fetch(ctx, from) }, "")
            } catch (e: Exception) {
                working = ""
                say(e.reason(), error = true)
            }
        }
    }
    DisposableEffect(Unit) { onDispose { picked?.delete() } }

    Card(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Backup", style = MaterialTheme.typography.titleMedium)
            Text(
                "Save everything to one encrypted file and keep it somewhere other than this phone. The desktop app opens it too.",
                style = MaterialTheme.typography.bodySmall,
            )
            Text(
                if (last > 0) "Last backup from this phone: " + DateUtils.formatDateTime(ctx, last, DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_SHOW_YEAR) else "No backup from this phone yet.",
                style = MaterialTheme.typography.bodySmall,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = { say(""); forget(); asking = true }, enabled = working.isEmpty()) { Text("Back up") }
                OutlinedButton(onClick = {
                    say("")
                    forget()
                    AutoLock.picking = true
                    // Any type: file managers don't know .age
                    runCatching { opener.launch(arrayOf("*/*")) }.onFailure { AutoLock.picking = false; say("This phone has no app to choose files with.", error = true) }
                }, enabled = working.isEmpty()) { Text("Restore") }
            }
            if (working.isNotEmpty() || message.isNotEmpty()) Text(
                working.ifEmpty { message }, style = MaterialTheme.typography.bodySmall,
                color = if (failed && working.isEmpty()) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurface,
            )
        }
    }

    if (asking) AlertDialog(
        onDismissRequest = { asking = false; forget() },
        title = { Text("Password for this backup") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("At least ${Backup.MIN_PASSWORD} characters. It can be your vault password. Nobody can open the backup without it, so keep it somewhere safe.")
                Password("Backup password", password) { password = it }
                Password("Password again", again) { again = it }
                if (again.isNotEmpty() && again != password) Text("The passwords don't match.", color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
            }
        },
        confirmButton = {
            TextButton(enabled = password.codePointCount(0, password.length) >= Backup.MIN_PASSWORD && password == again, onClick = {
                asking = false
                AutoLock.picking = true
                runCatching { saver.launch(Pim.core.backupName()) }.onFailure { AutoLock.picking = false; forget(); say("This phone has no app to choose a place with.", error = true) }
            }) { Text("Choose where to save") }
        },
        dismissButton = { TextButton(onClick = { asking = false; forget() }) { Text("Cancel") } },
    )

    picked?.let { file ->
        val cancel = { file.delete(); picked = null; forget() }
        AlertDialog(
            onDismissRequest = { if (working.isEmpty()) cancel() },
            title = { Text("Restore backup") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("Enter the password the backup was made with. Items that are already here stay as they are.")
                    Password("Backup password", password) { password = it; wrong = "" }
                    if (wrong.isNotEmpty()) Text(wrong, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                }
            },
            confirmButton = { TextButton(enabled = password.isNotEmpty() && working.isEmpty(), onClick = { restore(file, password) }) { Text(working.ifEmpty { "Restore" }) } },
            dismissButton = { TextButton(enabled = working.isEmpty(), onClick = { cancel() }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun Password(label: String, value: String, onChange: (String) -> Unit) = OutlinedTextField(
    value, onChange, Modifier.fillMaxWidth(), label = { Text(label) }, singleLine = true,
    visualTransformation = PasswordVisualTransformation(),
    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
)
