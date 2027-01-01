package app.pim.mobile.ui

import android.text.format.DateUtils
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.Switch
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
import androidx.compose.ui.platform.LocalContext
import androidx.fragment.app.FragmentActivity
import app.pim.mobile.AutoLock
import app.pim.mobile.Biometric
import app.pim.mobile.Privacy
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import app.pim.mobile.Display
import app.pim.mobile.Locked
import app.pim.mobile.MainActivity
import app.pim.mobile.Pim
import app.pim.mobile.io
import app.pim.mobile.obj
import app.pim.mobile.reason
import app.pim.mobile.str
import kotlinx.coroutines.launch
import org.json.JSONObject

internal val syncWays = listOf("Tenebrary server", "WebDAV storage")

@Composable
fun SettingsScreen(modifier: Modifier, onAbout: () -> Unit, onTrash: () -> Unit) {
    val rev by Pim.revision.collectAsState()
    val busy by Pim.syncBusy.collectAsState()
    val info by produceState(JSONObject(), rev, busy) { value = io { Pim.core.syncInfo() }.obj() }
    val ctx = LocalContext.current.applicationContext
    val co = rememberCoroutineScope()
    var server by remember { mutableStateOf("https://") }
    var account by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var invite by remember { mutableStateOf("") }
    var storage by remember { mutableStateOf(false) }
    var working by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf("") }

    fun run(block: () -> String) {
        if (working) return
        working = true
        message = ""
        co.launch {
            message = try { io(block) } catch (e: Exception) { e.reason() }
            password = ""
            working = false
            Pim.changed()
        }
    }

    Column(modifier.fillMaxSize().imePadding().verticalScroll(rememberScrollState()).padding(16.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Appearance", style = MaterialTheme.typography.titleMedium)
                val activity = LocalContext.current as FragmentActivity
                val scale = Display.textScale(ctx)
                Choice("Text size", Display.sizes.minBy { kotlin.math.abs(it.first - scale) }.second, Display.sizes.map { it.second }) { i ->
                    if (Display.sizes[i].first != scale) {
                        Display.setTextScale(ctx, Display.sizes[i].first)
                        MainActivity.reopen(activity)
                    }
                }
                Text("On top of the text size set in Android.", style = MaterialTheme.typography.bodySmall)
                val clocks = listOf("12-hour (5:00 PM)", "24-hour (17:00)")
                Choice("Times", clocks[if (Display.clock24) 1 else 0], clocks) { Display.setClock24(ctx, it == 1) }
            }
        }
        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("Sync", style = MaterialTheme.typography.titleMedium)
                if (info.optBoolean("configured")) {
                    val where = if (info.str("kind") != "folder") "${info.str("account")} on ${info.str("url")}" else info.str("url")
                    Text(where, style = MaterialTheme.typography.bodyMedium)
                    val last = info.optLong("lastOk", 0)
                    val status = when {
                        busy -> "Syncing…"
                        last > 0 -> "Last synced " + (if (System.currentTimeMillis() - last < 60_000) "just now" else DateUtils.getRelativeTimeSpanString(last, System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS)) +
                            (info.str("lastMessage").takeIf { it.isNotEmpty() }?.let { " · $it" } ?: "")
                        else -> "Not synced yet"
                    }
                    Text(status, style = MaterialTheme.typography.bodySmall)
                    val pending = info.optInt("pending")
                    if (pending > 0) Text("$pending change${if (pending == 1) "" else "s"} waiting to upload", style = MaterialTheme.typography.bodySmall)
                    if (info.str("lastError").isNotEmpty()) Text(info.str("lastError"), color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                    if (info.optBoolean("needsSignIn")) {
                        val theirs = info.str("signInWith") == "storage"
                        Text(if (theirs) "Enter the new password (or app password) of your storage." else "Sign in again with your vault password. If you changed it on another device, use the new one.")
                        OutlinedTextField(
                            password, { password = it }, Modifier.fillMaxWidth(), label = { Text(if (theirs) "Storage password" else "Vault password") }, singleLine = true,
                            visualTransformation = PasswordVisualTransformation(),
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                        )
                        Button(onClick = { val pw = password; run { Pim.core.syncSignIn(pw).message.also { Locked.renew(ctx) } } }, enabled = password.isNotEmpty() && !working) { Text("Sign in") }
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(onClick = { co.launch { Pim.syncNow() } }, enabled = !busy) { Text("Sync now") }
                        TextButton(onClick = { co.launch { io { Locked.disable(ctx); Pim.core.syncDisable() }; Pim.changed() } }) { Text("Stop syncing") }
                    }
                    Text(
                        (if (info.optString("kind") == "webdav") "You can also sync through a Tenebrary server." else "You can also sync through WebDAV storage (Nextcloud, a NAS…).") +
                            " A vault syncs through one place at a time: to change it, stop syncing on each device, then set up the new place on each.",
                        style = MaterialTheme.typography.bodySmall,
                    )
                } else {
                    Text(
                        if (storage) "Keep this phone and your other devices in step through storage you already have, if it offers WebDAV: Nextcloud, ownCloud, a NAS and many online services. Everything is encrypted before it leaves the phone."
                        else "Keep this phone and your other devices in step through your own server. Everything is encrypted before it leaves the phone.",
                        style = MaterialTheme.typography.bodySmall,
                    )
                    Choice("Sync through", syncWays[if (storage) 1 else 0], syncWays) { storage = it == 1; password = "" }
                    OutlinedTextField(server, { server = it }, Modifier.fillMaxWidth(), label = { Text(if (storage) "Address" else "Server") }, singleLine = true, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri))
                    OutlinedTextField(account, { account = it }, Modifier.fillMaxWidth(), label = { Text(if (storage) "User name" else "Account") }, singleLine = true)
                    OutlinedTextField(
                        password, { password = it }, Modifier.fillMaxWidth(), label = { Text(if (storage) "Storage password (or app password)" else "Vault password") }, singleLine = true,
                        visualTransformation = PasswordVisualTransformation(),
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                    )
                    if (!storage) OutlinedTextField(invite, { invite = it }, Modifier.fillMaxWidth(), label = { Text("Invite code (new account only)") }, singleLine = true)
                    Button(
                        onClick = {
                            val (s, a, p, i) = listOf(server.trim(), account.trim(), password, invite.trim())
                            val through = storage
                            run { (if (through) Pim.core.syncSetupStorage(s, a, p) else Pim.core.syncSetup(s, a, p, i)).message }
                        },
                        enabled = password.isNotEmpty() && account.isNotBlank() && !working,
                    ) { Text("Start syncing") }
                }
                if (message.isNotEmpty()) Text(message, style = MaterialTheme.typography.bodySmall)
            }
        }
        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Security", style = MaterialTheme.typography.titleMedium)
                AutoLockSetting()
                Text("Reminders for the next two weeks still arrive while it's locked.", style = MaterialTheme.typography.bodySmall)
                FingerprintSetting()
                ScreenshotSetting()
                if (info.str("kind") == "server") LockedRemindersSetting()
                OutlinedButton(onClick = { co.launch { Pim.saveDrafts(); Pim.lock() } }) { Text("Lock now") }
            }
        }
        RecoveryCard()
        BackupCard()
        Card(onClick = onTrash, Modifier.fillMaxWidth()) {
            Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("Trash", Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
                Text("Restore deleted items", color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        Card(onClick = onAbout, Modifier.fillMaxWidth()) {
            Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("About Tenebrary", Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
                Text(remember { ctx.packageManager.getPackageInfo(ctx.packageName, 0).versionName.orEmpty() }, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        Text("Rich formatting, tables and pictures are edited on the desktop.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** A setting with a few choices. */
@Composable
internal fun Choice(label: String, now: String, choices: List<String>, onPick: (Int) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text(label, Modifier.weight(1f))
        Box {
            TextButton(onClick = { open = true }) { Text(now) }
            DropdownMenu(open, { open = false }) {
                choices.forEachIndexed { i, c -> DropdownMenuItem(text = { Text(c) }, onClick = { open = false; onPick(i) }) }
            }
        }
    }
}

/** How long after leaving the app the vault locks. */
@Composable
private fun AutoLockSetting() {
    val ctx = LocalContext.current.applicationContext
    var minutes by remember { mutableStateOf(AutoLock.minutes(ctx)) }
    var open by remember { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text("Lock after I leave the app", Modifier.weight(1f))
        Box {
            TextButton(onClick = { open = true }) { Text(AutoLock.label(minutes)) }
            DropdownMenu(open, { open = false }) {
                for (m in AutoLock.choices) DropdownMenuItem(text = { Text(AutoLock.label(m)) }, onClick = {
                    AutoLock.set(ctx, m)
                    minutes = m
                    open = false
                })
            }
        }
    }
    if (minutes == AutoLock.NEVER) {
        Text("Anyone holding your unlocked phone can open Tenebrary. It still locks when Android closes the app or the phone restarts.", style = MaterialTheme.typography.bodySmall)
    }
}

/** Screenshots and the recent-apps view are blocked unless this is on. */
@Composable
private fun ScreenshotSetting() {
    val activity = LocalContext.current as FragmentActivity
    var on by remember { mutableStateOf(Privacy.screenshots(activity)) }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text("Allow screenshots")
            Text("Off: Tenebrary is also hidden in the recent apps view.", style = MaterialTheme.typography.bodySmall)
        }
        Switch(checked = on, onCheckedChange = { Privacy.allowScreenshots(activity, it); on = it })
    }
}

/** The "Unlock with fingerprint" switch: turning it on asks for the password once. */
@Composable
private fun FingerprintSetting() {
    val activity = LocalContext.current as FragmentActivity
    val state = remember { Biometric.state(activity) }
    var on by remember { mutableStateOf(Biometric.enabled(activity)) }
    var asking by remember { mutableStateOf(false) }
    var password by remember { mutableStateOf("") }
    var working by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf("") }
    val co = rememberCoroutineScope()

    if (state == Biometric.State.Unavailable && !on) return
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text("Unlock with fingerprint", Modifier.weight(1f))
        Switch(
            checked = on || asking,
            enabled = state == Biometric.State.Ready || on,
            onCheckedChange = { want ->
                message = ""
                if (want) asking = true
                else {
                    asking = false
                    password = ""
                    Biometric.disable(activity)
                    on = false
                }
            },
        )
    }
    if (state == Biometric.State.NoneEnrolled && !on) {
        Text("Add a fingerprint in Android settings first.", style = MaterialTheme.typography.bodySmall)
    }
    if (asking) {
        Text("Enter your vault password once. It's kept on this phone, locked by your fingerprint.", style = MaterialTheme.typography.bodySmall)
        OutlinedTextField(
            password, { password = it }, Modifier.fillMaxWidth(), label = { Text("Vault password") }, singleLine = true,
            visualTransformation = PasswordVisualTransformation(),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
        )
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(
                enabled = password.isNotEmpty() && !working,
                onClick = {
                    val pw = password
                    working = true
                    message = ""
                    co.launch {
                        if (!io { Pim.core.checkPassword(pw) }) {
                            message = "Wrong password."
                            working = false
                            return@launch
                        }
                        Biometric.enable(activity, pw) { err ->
                            working = false
                            if (err == null) {
                                on = true
                                asking = false
                                password = ""
                                message = "Fingerprint unlock is on."
                            } else {
                                message = err
                            }
                        }
                    }
                },
            ) { Text("Turn on") }
            TextButton(onClick = { asking = false; password = ""; message = "" }) { Text("Cancel") }
        }
    }
    if (message.isNotEmpty()) Text(message, style = MaterialTheme.typography.bodySmall)
}

/** The "Reminders while locked" switch and, once on, "Hide titles". */
@Composable
private fun LockedRemindersSetting() {
    val ctx = LocalContext.current.applicationContext
    var on by remember { mutableStateOf(Locked.enabled(ctx)) }
    var hide by remember { mutableStateOf(Locked.hidesTitles(ctx)) }
    var working by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf("") }
    val co = rememberCoroutineScope()

    fun set(wantOn: Boolean, wantHide: Boolean) {
        working = true
        message = ""
        co.launch {
            try {
                io { if (wantOn) Locked.enable(ctx, wantHide) else Locked.disable(ctx) }
            } catch (e: Exception) {
                message = e.reason()
            }
            on = Locked.enabled(ctx)
            hide = Locked.hidesTitles(ctx)
            working = false
        }
    }

    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text("Update reminders while locked", Modifier.weight(1f))
        Switch(checked = on, enabled = !working, onCheckedChange = { set(it, false) })
    }
    Text(
        if (on) "Changes from your other devices reach this phone's reminders, usually within half an hour, and they survive a restart. The phone keeps a key that opens upcoming reminders only, not your vault."
        else "Off: reminders you change on another device, or after this phone restarts, wait until you unlock Tenebrary.",
        style = MaterialTheme.typography.bodySmall,
    )
    if (on) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text("Hide titles in reminders", Modifier.weight(1f))
            Switch(checked = hide, enabled = !working, onCheckedChange = { set(true, it) })
        }
    }
    if (message.isNotEmpty()) Text(message, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error)
}
