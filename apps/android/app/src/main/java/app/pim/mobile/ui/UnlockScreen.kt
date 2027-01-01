package app.pim.mobile.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Fingerprint
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.withResumed
import app.pim.mobile.Biometric
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import app.pim.mobile.Pim
import app.pim.mobile.io
import app.pim.mobile.obj
import app.pim.mobile.reason
import kotlinx.coroutines.launch

private enum class Mode { Unlock, Join, Create, Recover }

@Composable
fun UnlockScreen() {
    val exists = remember { Pim.core.vaultExists() }
    var mode by remember { mutableStateOf(if (exists) Mode.Unlock else Mode.Join) }
    val hasRecovery = remember { exists && Pim.core.recoveryInfo().obj().optBoolean("on") }
    var server by remember { mutableStateOf("https://") }
    var account by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var storage by remember { mutableStateOf(false) }
    var storagePassword by remember { mutableStateOf("") }
    var confirm by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    val scope = rememberCoroutineScope()
    val activity = LocalContext.current as FragmentActivity
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var fingerprint by remember { mutableStateOf(exists && Biometric.enabled(activity)) }

    fun run(block: () -> Unit) {
        if (busy) return
        busy = true
        error = ""
        scope.launch {
            try {
                io(block)
                Pim.opened()
            } catch (e: Exception) {
                error = e.reason()
            } finally {
                busy = false
                password = ""
                confirm = ""
            }
        }
    }

    fun withFingerprint() {
        if (busy) return
        error = ""
        Biometric.unlock(activity, got = { pw ->
            busy = true
            scope.launch {
                try {
                    io { Pim.core.unlock(pw) }
                    Pim.opened()
                } catch (e: Exception) {
                    // Most likely the password was changed on another device.
                    Biometric.disable(activity)
                    fingerprint = false
                    error = e.reason() + " Enter your password, then turn fingerprint unlock on again in Settings."
                } finally {
                    busy = false
                }
            }
        }, failed = { e ->
            if (e != null) error = e
            if (!Biometric.enabled(activity)) fingerprint = false
        })
    }

    // Ask for the fingerprint straight away once the screen is in front.
    LaunchedEffect(Unit) {
        if (fingerprint) lifecycle.withResumed { withFingerprint() }
    }

    val submit: () -> Unit = {
        when (mode) {
            Mode.Unlock -> run { Pim.core.unlock(password) }
            Mode.Join -> run {
                Pim.notices.value = if (storage) Pim.core.joinFromStorage(server.trim(), account.trim(), storagePassword, password)
                else Pim.core.joinFromServer(server.trim(), account.trim(), password)
            }
            Mode.Recover -> {}
            Mode.Create -> if (password != confirm) error = "The passwords don't match." else run { Pim.core.createVault(password) }
        }
    }

    Surface(Modifier.fillMaxSize()) {
        Column(
            Modifier.safeDrawingPadding().imePadding().verticalScroll(rememberScrollState()).padding(28.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Spacer(Modifier.height(40.dp))
            Text("Tenebrary", style = MaterialTheme.typography.displayMedium, color = MaterialTheme.colorScheme.primary)
            Text(
                when (mode) {
                    Mode.Unlock -> "Enter your vault password."
                    Mode.Join -> "Sign in to sync: your vault downloads to this phone, encrypted."
                    Mode.Create -> "A new, empty vault on this phone. Nothing leaves the phone unless you set up sync. Nobody can reset the password for you: once you're in, make a recovery key in Settings in case you forget it. Have a backup? Create the vault first, then restore it in Settings."
                    Mode.Recover -> "Enter the 24 words of your recovery key, in order, and choose a new password."
                },
                style = MaterialTheme.typography.bodyMedium,
            )
            if (mode == Mode.Recover) {
                RecoverForm(activity) { mode = Mode.Unlock }
                return@Column
            }
            if (mode == Mode.Join) {
                Choice("Sync through", syncWays[if (storage) 1 else 0], syncWays) { storage = it == 1 }
                OutlinedTextField(
                    server, { server = it }, Modifier.fillMaxWidth(), label = { Text(if (storage) "Address" else "Server") }, singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Next),
                )
                OutlinedTextField(account, { account = it }, Modifier.fillMaxWidth(), label = { Text(if (storage) "User name" else "Account") }, singleLine = true)
                if (storage) OutlinedTextField(
                    storagePassword, { storagePassword = it }, Modifier.fillMaxWidth(), label = { Text("Storage password (or app password)") }, singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = ImeAction.Next),
                )
            }
            OutlinedTextField(
                password, { password = it }, Modifier.fillMaxWidth(),
                label = { Text("Vault password") }, singleLine = true,
                visualTransformation = PasswordVisualTransformation(),
                keyboardOptions = KeyboardOptions(
                    keyboardType = KeyboardType.Password,
                    imeAction = if (mode == Mode.Create) ImeAction.Next else ImeAction.Go,
                ),
                keyboardActions = KeyboardActions(onGo = { submit() }),
            )
            if (mode == Mode.Create) {
                OutlinedTextField(
                    confirm, { confirm = it }, Modifier.fillMaxWidth(), label = { Text("Password again") }, singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = ImeAction.Go),
                    keyboardActions = KeyboardActions(onGo = { submit() }),
                )
            }
            if (error.isNotEmpty()) Text(error, color = MaterialTheme.colorScheme.error)
            Button(onClick = submit, enabled = !busy && password.isNotEmpty(), modifier = Modifier.fillMaxWidth()) {
                if (busy) CircularProgressIndicator(Modifier.height(20.dp), strokeWidth = 2.dp)
                else Text(when (mode) { Mode.Unlock -> "Unlock"; Mode.Join -> "Sign in"; Mode.Create -> "Create vault"; Mode.Recover -> "" })
            }
            if (mode == Mode.Unlock && fingerprint) {
                OutlinedButton(onClick = { withFingerprint() }, enabled = !busy, modifier = Modifier.fillMaxWidth()) {
                    Icon(Icons.Filled.Fingerprint, contentDescription = null, Modifier.size(20.dp))
                    Spacer(Modifier.width(8.dp))
                    Text("Unlock with fingerprint")
                }
            }
            if (mode == Mode.Unlock && hasRecovery) {
                TextButton(onClick = { error = ""; password = ""; mode = Mode.Recover }, enabled = !busy) { Text("Forgot your password?") }
            }
            if (!exists) {
                TextButton(onClick = { error = ""; mode = if (mode == Mode.Join) Mode.Create else Mode.Join }) {
                    Text(if (mode == Mode.Join) "Start a new vault instead" else "Sign in to sync instead")
                }
            }
        }
    }
}
