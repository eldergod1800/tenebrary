package app.pim.mobile.ui

import androidx.compose.material.icons.outlined.StarOutline
import androidx.compose.material.icons.outlined.History
import androidx.compose.material.icons.outlined.AutoStories
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Star
import androidx.compose.material3.Card
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.draw.clip
import androidx.compose.material3.CardDefaults
import app.pim.mobile.Display
import app.pim.mobile.Pim
import app.pim.mobile.io
import app.pim.mobile.obj
import app.pim.mobile.objects
import app.pim.mobile.reason
import app.pim.mobile.str
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.time.LocalDate
import java.time.format.DateTimeFormatter

val moods = listOf("Awful", "Bad", "Okay", "Good", "Great")
fun moodColor(m: Int): Color = when (m) {
    1 -> Color(0xFFD9534F); 2 -> Color(0xFFE8A33D); 3 -> Color(0xFF9E9E9E); 4 -> Color(0xFF66BB6A); 5 -> Color(0xFF26A69A)
    else -> Color.Transparent
}

fun dayText(date: String): String = runCatching {
    val d = LocalDate.parse(date)
    val today = LocalDate.now()
    when (d) {
        today -> "Today"
        today.minusDays(1) -> "Yesterday"
        else -> d.format(DateTimeFormatter.ofPattern(if (d.year == today.year) "EEE, MMM d" else "EEE, MMM d, yyyy"))
    }
}.getOrDefault(date)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun JournalScreen(modifier: Modifier, open: (String) -> Unit) {
    val rev by Pim.revision.collectAsState()
    val syncing by Pim.syncBusy.collectAsState()
    var scope by rememberSaveable { mutableStateOf("all") }
    var query by rememberSaveable { mutableStateOf("") }
    val co = rememberCoroutineScope()
    val ov by produceState(JSONObject(), rev) { value = io { Pim.core.journalOverview() }.obj() }
    val entries by produceState(emptyList<JSONObject>(), rev, scope, query) { value = io { Pim.core.listJournal(scope, query) }.objects() }

    Box(modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
            OutlinedTextField(
                query, { query = it }, Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp),
                placeholder = { Text("Search the journal") }, leadingIcon = { Icon(Icons.Filled.Search, null) }, singleLine = true, shape = RoundedCornerShape(16.dp),
            )
            Picker(
                "Journal",
                listOf(
                    Pick("all", "Timeline", Icons.Outlined.AutoStories), Pick("onthisday", "On this day", Icons.Outlined.History, ov.optInt("onThisDay")),
                    Pick("starred", "Starred", Icons.Outlined.StarOutline),
                ),
                setOf(scope), { scope = it }, Modifier.padding(horizontal = 12.dp),
            )
            val streak = ov.optInt("streak")
            Text(
                buildList {
                    if (streak > 0) add("$streak-day writing streak")
                    add("${ov.optInt("thisMonth")} this month")
                    if (ov.optInt("best") > streak) add("best ${ov.optInt("best")}")
                }.joinToString(" · "),
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 6.dp),
            )
            PullToRefreshBox(isRefreshing = syncing, onRefresh = { Pim.syncSoon(0) }, modifier = Modifier.weight(1f)) {
                if (entries.isEmpty()) {
                    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        Text(
                            when {
                                query.isNotBlank() -> "Nothing matches."
                                scope == "onthisday" -> "Nothing from this day in earlier years."
                                scope == "starred" -> "No starred entries."
                                else -> "No entries yet."
                            },
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(12.dp, 4.dp, 12.dp, 96.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    var lastMonth = ""
                    val rows = entries.map { e ->
                        val month = e.str("date").take(7)
                        val header = if (month != lastMonth && scope == "all") month else null
                        lastMonth = month
                        header to e
                    }
                    items(rows, key = { it.second.str("id") }) { (header, e) ->
                        Column {
                            if (header != null) {
                                val label = runCatching { LocalDate.parse("$header-01").format(DateTimeFormatter.ofPattern("MMMM yyyy")) }.getOrDefault(header)
                                Text(label, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(4.dp, 8.dp))
                            }
                            HoldMenu(e, "journal", { open(e.str("id")) }) { hold -> EntryCard(e, scope == "onthisday", hold) { open(e.str("id")) } }
                        }
                    }
                }
            }
        }
        ExtendedFloatingActionButton(
            onClick = {
                co.launch {
                    try {
                        val id = io { Pim.core.createJournalEntry("") }
                        Pim.changed()
                        open(id)
                    } catch (e: Exception) {
                        Pim.notices.value = e.reason()
                    }
                }
            },
            icon = { Icon(Icons.Filled.Edit, "Write today") },
            text = { Text("Write today") },
            modifier = Modifier.align(Alignment.BottomEnd).padding(16.dp),
        )
    }
}

@Composable
private fun EntryCard(e: JSONObject, yearsAgo: Boolean, onHold: () -> Unit, onClick: () -> Unit) {
    Card(Modifier.fillMaxWidth().clip(CardDefaults.shape).tapOrHold(onClick, onHold)) {
        Column(Modifier.padding(14.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                val mood = e.optInt("mood")
                if (mood > 0) {
                    Box(Modifier.size(10.dp).padding(0.dp)) { androidx.compose.foundation.Canvas(Modifier.fillMaxSize()) { drawCircle(moodColor(mood)) } }
                    Spacer(Modifier.width(8.dp))
                }
                val head = buildList {
                    add(dayText(e.str("date")))
                    if (e.str("time").isNotEmpty()) add(Display.time(e.str("time")))
                    if (yearsAgo && e.optInt("yearsAgo") > 0) add("${e.optInt("yearsAgo")} year${if (e.optInt("yearsAgo") == 1) "" else "s"} ago")
                    if (e.str("moodLabel").isNotEmpty()) add(e.str("moodLabel"))
                }.joinToString(" · ")
                Text(head, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
                if (e.optBoolean("starred")) Icon(Icons.Filled.Star, "Starred", Modifier.size(16.dp), tint = MaterialTheme.colorScheme.primary)
            }
            if (e.str("title").isNotBlank()) Text(e.str("title"), fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(top = 4.dp))
            val p = e.optJSONArray("preview")
            val text = if (p != null) List(p.length()) { p.optString(it) }.joinToString("\n") else ""
            if (text.isNotBlank()) Text(text, style = MaterialTheme.typography.bodyMedium, maxLines = 3, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 2.dp))
            val place = listOf(e.str("location"), e.str("weather")).filter { it.isNotEmpty() }.joinToString(" · ")
            if (place.isNotEmpty()) Text(place, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(top = 4.dp))
        }
    }
}
