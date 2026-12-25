package app.pim.mobile.ui

import android.content.Context
import android.text.format.DateUtils
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.pim.mobile.Pim
import app.pim.mobile.io
import app.pim.mobile.obj
import app.pim.mobile.str
import org.json.JSONObject

/** Shown under the title bar while the last sync round failed, so an old
 *  list is never mistaken for a current one. Takes no space otherwise. */
@Composable
fun SyncBanner(onSignIn: () -> Unit) {
    val rev by Pim.revision.collectAsState()
    val busy by Pim.syncBusy.collectAsState()
    val info by produceState(JSONObject(), rev) { value = io { Pim.core.syncInfo() }.obj() }
    if (!info.optBoolean("configured") || info.str("lastError").isEmpty()) return

    val signIn = info.optBoolean("needsSignIn")
    val last = info.optLong("lastOk", 0)
    val since = if (last > 0) "Not synced since ${moment(LocalContext.current, last)}" else "Not synced yet"
    val why = when {
        signIn -> "Sign in again. If you changed your vault password, use the new one."
        info.optBoolean("unreachable") -> "Can't reach your server. Check your internet or VPN."
        else -> info.str("lastError")
    }
    Surface(color = MaterialTheme.colorScheme.errorContainer, contentColor = MaterialTheme.colorScheme.onErrorContainer) {
        Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp, top = 6.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite }) {
                Text(since, style = MaterialTheme.typography.titleSmall)
                Text(why, style = MaterialTheme.typography.bodySmall)
            }
            if (signIn) {
                TextButton(onClick = onSignIn) { Text("Sign in", color = MaterialTheme.colorScheme.onErrorContainer) }
            } else {
                TextButton(onClick = { Pim.syncSoon(0) }, enabled = !busy) {
                    Text(if (busy) "Trying…" else "Retry", color = MaterialTheme.colorScheme.onErrorContainer)
                }
            }
        }
    }
}

/** "2:00 PM" today, "Dec 23, 2:00 PM" on another day. */
private fun moment(ctx: Context, ms: Long): String {
    val day = if (DateUtils.isToday(ms)) 0 else DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_ABBREV_MONTH
    return DateUtils.formatDateTime(ctx, ms, DateUtils.FORMAT_SHOW_TIME or day)
}
