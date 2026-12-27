package app.pim.mobile.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow

/** What can be done with a list or folder that was pressed and held. */
@Composable
fun ActionsDialog(name: String, actions: List<Pick>, onPick: (String) -> Unit, onDismiss: () -> Unit) = AlertDialog(
    onDismissRequest = onDismiss,
    title = { Text(name, maxLines = 2, overflow = TextOverflow.Ellipsis) },
    text = { Column { for (a in actions) PickRow(a.label, false, { onPick(a.key) }, a.icon, a.tint) } },
    confirmButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
)

/** `problem`: why a name can't be used, or "". */
@Composable
fun RenameDialog(title: String, start: String, problem: (String) -> String, onSave: (String) -> Unit, onDismiss: () -> Unit) {
    var text by remember { mutableStateOf(TextFieldValue(start, TextRange(0, start.length))) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    val name = text.text.trim()
    val wrong = if (name == start) "" else problem(name)
    val ok = name.isNotEmpty() && wrong.isEmpty()
    fun save() { if (name == start) onDismiss() else if (ok) onSave(name) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = {
            OutlinedTextField(
                text, { text = it }, Modifier.focusRequester(focus), label = { Text("Name") }, singleLine = true, isError = wrong.isNotEmpty(),
                supportingText = if (wrong.isEmpty()) null else ({ Text(wrong) }),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { save() }),
            )
        },
        confirmButton = { TextButton(enabled = ok, onClick = { save() }) { Text("Rename") } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

@Composable
fun DeleteDialog(title: String, text: String, button: String, onDelete: () -> Unit, onDismiss: () -> Unit) = AlertDialog(
    onDismissRequest = onDismiss,
    title = { Text(title) },
    text = { Text(text) },
    confirmButton = { TextButton(onClick = onDelete) { Text(button, color = MaterialTheme.colorScheme.error) } },
    dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
)
