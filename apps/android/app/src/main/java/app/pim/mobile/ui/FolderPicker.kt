package app.pim.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Folder
import androidx.compose.material.icons.outlined.FolderOff
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.pim.mobile.Pim
import app.pim.mobile.io
import app.pim.mobile.objects
import app.pim.mobile.str
import kotlinx.coroutines.launch
import org.json.JSONObject

/** Which folder is shown; tap to choose another. "*" = all, "" = in no folder. */
@Composable
fun FolderButton(folder: String, count: Int, onClick: () -> Unit, onClear: () -> Unit, modifier: Modifier = Modifier) = PickButton(
    when (folder) { "*" -> "All notes"; "" -> "Not in a folder"; else -> folder.substringAfterLast('/') }, onClick, modifier,
    icon = iconOf(folder), tint = folderColor(folder), count = count, above = folder.substringBeforeLast('/', "").split("/").joinToString(" › "),
    onClear = if (folder == "*") null else onClear, hint = "Choose a folder",
)

private fun iconOf(folder: String): ImageVector = when (folder) {
    "*" -> Icons.Outlined.Description
    "" -> Icons.Outlined.FolderOff
    else -> Icons.Outlined.Folder
}

/** Every folder in a list, with subfolders under theirs. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FolderSheet(folders: List<JSONObject>, current: String, onPick: (String) -> Unit, onDismiss: () -> Unit) {
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val co = rememberCoroutineScope()
    var find by remember { mutableStateOf("") }
    // folded folders, by path; subfolders of a folded one are hidden
    var folded by remember { mutableStateOf(emptySet<String>()) }
    val totals by produceState<Pair<Int, Int>?>(null, folders) {
        value = io { Pim.core.listNotes("*", "").objects().size to Pim.core.listNotes("", "").objects().size }
    }
    val keyboard = LocalSoftwareKeyboardController.current
    val focus = LocalFocusManager.current
    fun pick(path: String) {
        // or the keyboard stays up and covers the notes
        keyboard?.hide()
        focus.clearFocus()
        co.launch { sheet.hide(); onPick(path) }
    }

    val q = find.trim()
    val shown = if (q.isNotEmpty()) folders.filter { it.str("path").contains(q, ignoreCase = true) }
    else folders.filter { f -> folded.none { f.str("path").startsWith("$it/") } }

    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheet) {
        BackHandler(enabled = find.isNotEmpty()) { find = "" }
        Text("Folders", Modifier.padding(horizontal = 20.dp), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
        if (folders.size > 8) OutlinedTextField(
            find, { find = it }, Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 10.dp),
            placeholder = { Text("Find a folder") }, leadingIcon = { Icon(Icons.Filled.Search, null) }, singleLine = true, shape = RoundedCornerShape(16.dp),
        )
        LazyColumn(Modifier.fillMaxWidth(), contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 10.dp, bottom = 28.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            if (q.isEmpty()) {
                item("*") { PickRow("All notes", current == "*", { pick("*") }, iconOf("*"), count = totals?.first ?: 0) }
                if (folders.isNotEmpty() && (totals?.second ?: 0) > 0) item("none") { PickRow("Not in a folder", current == "", { pick("") }, iconOf(""), count = totals?.second ?: 0) }
            }
            items(shown, key = { "f:" + it.str("path") }) { f ->
                val path = f.str("path")
                val isFolded = path in folded
                PickRow(
                    if (q.isEmpty()) f.str("name") else path.split("/").joinToString(" › "), current == path, { pick(path) }, iconOf(path), folderColor(path),
                    count = f.optInt("count"), depth = if (q.isEmpty()) f.optInt("depth") else 0,
                    fold = if (q.isEmpty() && f.optBoolean("hasChildren")) isFolded else null,
                    onFold = { folded = if (isFolded) folded - path else folded + path },
                )
            }
            if (q.isNotEmpty() && shown.isEmpty()) item("nothing") { Text("No folder matches.", Modifier.padding(16.dp), color = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
    }
}
