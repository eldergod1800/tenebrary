package app.pim.mobile.ui

import android.text.format.DateUtils
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import app.pim.mobile.Biometric
import app.pim.mobile.Locked
import app.pim.mobile.Pim
import app.pim.mobile.io
import app.pim.mobile.obj
import app.pim.mobile.reason
import kotlinx.coroutines.launch
import org.json.JSONObject
import uniffi.pim_ffi.newRecoveryWords

/** Nothing typed here is suggested, corrected or learned by the keyboard. */
private val wordKeys = KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false, keyboardType = KeyboardType.Password)

/** Settings: make, replace or remove the vault's recovery key. */
@Composable
internal fun RecoveryCard() {
    val rev by Pim.revision.collectAsState()
    val info by produceState(JSONObject(), rev) { value = io { Pim.core.recoveryInfo() }.obj() }
    val ctx = LocalContext.current
    val on = info.optBoolean("on")
    var making by remember { mutableStateOf(false) }
    var removing by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf("") }
    val co = rememberCoroutineScope()

    Card(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Recovery key", style = MaterialTheme.typography.titleMedium)
            Text(
                "24 words on paper that open your vault if you forget your password. Without them, a forgotten password means everything is lost. They work on a phone or computer that already has your vault.",
                style = MaterialTheme.typography.bodySmall,
            )
            if (on) Text("Made on " + DateUtils.formatDateTime(ctx, info.optLong("created"), DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_SHOW_YEAR), style = MaterialTheme.typography.bodySmall)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = { message = ""; making = true }) { Text(if (on) "Make a new one" else "Make a recovery key") }
                if (on) OutlinedButton(onClick = { message = ""; removing = true }) { Text("Remove") }
            }
            if (message.isNotEmpty()) Text(message, style = MaterialTheme.typography.bodySmall)
        }
    }
    if (making) MakeDialog(on) { done ->
        making = false
        if (done) message = "Your recovery key works now. Keep the paper somewhere safe."
    }
    if (removing) AlertDialog(
        onDismissRequest = { removing = false },
        title = { Text("Remove the recovery key?") },
        text = { Text("The words you wrote down will no longer open this vault. If someone else may have them, also change your password in the desktop app, so they can't open a copy of the vault either.") },
        confirmButton = {
            TextButton(onClick = {
                removing = false
                co.launch {
                    message = try { io { Pim.core.removeRecoveryKey() }; Pim.changed(); "Recovery key removed." } catch (e: Exception) { e.reason() }
                }
            }) { Text("Remove") }
        },
        dismissButton = { TextButton(onClick = { removing = false }) { Text("Cancel") } },
    )
}

/** Shows the words once, then asks for two of them and the password. */
@Composable
private fun MakeDialog(replacing: Boolean, close: (done: Boolean) -> Unit) {
    val words = remember { newRecoveryWords() }
    val list = remember { words.split(" ") }
    val ask = remember { listOf((0..11).random(), (12..23).random()) }
    var checking by remember { mutableStateOf(false) }
    var typed by remember { mutableStateOf(listOf("", "")) }
    var password by remember { mutableStateOf("") }
    var error by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    val co = rememberCoroutineScope()

    fun finish() {
        val wrong = ask.filterIndexed { i, n -> typed[i].trim().lowercase() != list[n] }
        if (wrong.isNotEmpty()) {
            error = if (wrong.size == 2) "Those words don't match. Compare what you wrote down with the words shown."
            else "Word ${wrong[0] + 1} doesn't match. Compare what you wrote down with the words shown."
            return
        }
        busy = true
        error = ""
        co.launch {
            try {
                io { Pim.core.setRecoveryKey(password, words) }
                Pim.changed()
                close(true)
            } catch (e: Exception) {
                error = e.reason()
                password = ""
                busy = false
            }
        }
    }

    AlertDialog(
        onDismissRequest = {}, // a tap beside it shouldn't lose the words
        title = { Text(if (replacing) "New recovery key" else "Recovery key") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (!checking) {
                    Text("Write these 24 words on paper, in this order. If you forget your password, they open your vault and let you set a new one. They are shown only now.")
                    for (r in 0..11) Row {
                        for (n in listOf(r, r + 12)) Row(Modifier.weight(1f)) {
                            Text("${n + 1}. ", color = MaterialTheme.colorScheme.onSurfaceVariant)
                            Text(list[n], fontWeight = FontWeight.Bold, color = MaterialTheme.colorScheme.onSurface)
                        }
                    }
                    Text(
                        (if (replacing) "The words you had before stop working once you finish. " else "") +
                            "Anyone who has these words and a copy of your vault can read all of it. Keep the paper somewhere safe, and don't store the words in a photo or a file.",
                        style = MaterialTheme.typography.bodySmall,
                    )
                } else {
                    Text("Enter two of the words from your paper, and your vault password.")
                    for (i in 0..1) OutlinedTextField(
                        typed[i], { v -> typed = typed.toMutableList().also { it[i] = v } }, Modifier.fillMaxWidth(),
                        label = { Text("Word ${ask[i] + 1}") }, singleLine = true, keyboardOptions = wordKeys,
                    )
                    OutlinedTextField(
                        password, { password = it }, Modifier.fillMaxWidth(), label = { Text("Vault password") }, singleLine = true,
                        visualTransformation = PasswordVisualTransformation(), keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                    )
                    if (error.isNotEmpty()) Text(error, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                    TextButton(onClick = { checking = false; error = "" }, enabled = !busy) { Text("Show the words again") }
                }
            }
        },
        confirmButton = {
            if (!checking) TextButton(onClick = { checking = true }) { Text("I wrote them down") }
            else TextButton(onClick = { finish() }, enabled = !busy && typed.all { it.isNotBlank() } && password.isNotEmpty()) { Text(if (busy) "Turning on…" else "Turn on") }
        },
        dismissButton = { TextButton(onClick = { close(false) }, enabled = !busy) { Text("Cancel") } },
    )
}

/** Unlock screen: the words and a new password. */
@Composable
internal fun RecoverForm(activity: FragmentActivity, cancel: () -> Unit) {
    var words by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var again by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    var refused by remember { mutableStateOf(false) }

    fun go(stopSync: Boolean) {
        if (password != again) { error = "The passwords don't match."; return }
        busy = true
        error = ""
        refused = false
        // Not tied to this screen: once the server has switched, this phone
        // has to follow.
        Pim.scope.launch {
            try {
                val why = Pim.core.recover(words, password, stopSync)
                if (why.isNotEmpty()) {
                    error = why
                    refused = true
                } else {
                    Biometric.disable(activity.applicationContext) // it keeps the old password
                    Pim.notices.value = "Your new password is set. The recovery key you used no longer works: make a new one in Settings."
                    Pim.opened()
                    if (stopSync) Locked.disable(activity.applicationContext) else Locked.renew(activity.applicationContext)
                }
            } catch (e: Exception) {
                error = e.reason()
            } finally {
                busy = false
            }
        }
    }

    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        OutlinedTextField(words, { words = it }, Modifier.fillMaxWidth(), label = { Text("Recovery key, 24 words") }, minLines = 4, maxLines = 8, enabled = !busy, keyboardOptions = wordKeys)
        for ((label, value, set) in listOf(Triple("New password", password) { v: String -> password = v }, Triple("New password again", again) { v: String -> again = v })) OutlinedTextField(
            value, set, Modifier.fillMaxWidth(), label = { Text(label) }, singleLine = true, enabled = !busy,
            visualTransformation = PasswordVisualTransformation(), keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
        )
        if (error.isNotEmpty()) Text(error, color = MaterialTheme.colorScheme.error)
        if (refused) {
            Text("Nothing has changed. You can try again later, or set the password on this phone only. Then it stops syncing, and you set sync up again with a new account.", style = MaterialTheme.typography.bodySmall)
            OutlinedButton(onClick = { go(true) }, enabled = !busy, modifier = Modifier.fillMaxWidth()) { Text("Stop syncing and set it here") }
        }
        Button(onClick = { go(false) }, enabled = !busy && words.isNotBlank() && password.isNotEmpty() && again.isNotEmpty(), modifier = Modifier.fillMaxWidth()) {
            Text(if (busy) "Setting it…" else "Set password and unlock")
        }
        TextButton(onClick = cancel, enabled = !busy, modifier = Modifier.fillMaxWidth()) { Text("Use password instead") }
    }
}
