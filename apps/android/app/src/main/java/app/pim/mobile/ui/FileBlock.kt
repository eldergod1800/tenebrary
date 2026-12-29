package app.pim.mobile.ui

import android.text.format.Formatter
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.AttachFile
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.pim.mobile.Attachments
import app.pim.mobile.AutoLock
import app.pim.mobile.Pim
import app.pim.mobile.io
import app.pim.mobile.obj
import kotlinx.coroutines.launch
import org.json.JSONObject

/** A file attached to a note: tap to open it, or save or remove it. */
@Composable
fun FileBlock(blob: String, name: String, onRemove: () -> Unit) {
    val ctx = LocalContext.current
    val co = rememberCoroutineScope()
    // looked up again after a sync: it may have arrived
    val rev by Pim.revision.collectAsState()
    val info by produceState<JSONObject?>(null, blob, rev) { value = io { Pim.core.fileInfo(blob, name) }.obj() }
    val here = info?.optBoolean("here") == true
    val program = info?.optBoolean("program") == true
    var menu by remember { mutableStateOf(false) }
    val saver = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument(Attachments.mime(name))) { to ->
        // not this screen's scope: it finishes even if the note is closed
        if (to != null) Pim.scope.launch { Attachments.save(ctx.applicationContext, blob, name, to) }
    }
    Surface(
        color = MaterialTheme.colorScheme.surfaceVariant,
        shape = MaterialTheme.shapes.small,
        modifier = Modifier.fillMaxWidth().padding(vertical = 6.dp),
    ) {
        Row(
            Modifier.clickable(enabled = info != null) { if (here && !program) co.launch { Attachments.open(ctx, blob, name) } else menu = true }.padding(start = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.Filled.AttachFile, null, tint = MaterialTheme.colorScheme.primary)
            Column(Modifier.weight(1f).padding(horizontal = 10.dp, vertical = 10.dp)) {
                Text(name, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurface, maxLines = 2, overflow = TextOverflow.Ellipsis)
                val size = Formatter.formatShortFileSize(ctx, info?.optLong("size") ?: 0)
                val line = when {
                    info == null -> ""
                    !here -> "Not on this phone yet: it comes with the next sync"
                    program -> "$size · a program, script or web page, can only be saved"
                    else -> "$size · tap to open"
                }
                Text(line, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Box {
                IconButton(onClick = { menu = true }) { Icon(Icons.Filled.MoreVert, "File options") }
                DropdownMenu(menu, { menu = false }) {
                    if (here && !program) DropdownMenuItem({ Text("Open") }, { menu = false; co.launch { Attachments.open(ctx, blob, name) } })
                    if (here) DropdownMenuItem({ Text("Save a copy…") }, {
                        menu = false
                        AutoLock.picking = true
                        saver.launch(name)
                    })
                    DropdownMenuItem({ Text("Remove from note") }, { menu = false; onRemove() })
                }
            }
        }
    }
}
