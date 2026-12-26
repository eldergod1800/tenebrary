package app.pim.mobile.ui

import android.content.Context
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.staggeredgrid.LazyVerticalStaggeredGrid
import androidx.compose.foundation.lazy.staggeredgrid.StaggeredGridCells
import androidx.compose.foundation.lazy.staggeredgrid.StaggeredGridItemSpan
import androidx.compose.foundation.lazy.staggeredgrid.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.PushPin
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.pim.mobile.Pim
import app.pim.mobile.io
import app.pim.mobile.reason
import app.pim.mobile.str
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

/** How the memo board looks. Kept on this phone. */
object MemoLook {
    private fun prefs(ctx: Context) = ctx.getSharedPreferences("look", Context.MODE_PRIVATE)
    fun sameSize(ctx: Context): Boolean = prefs(ctx).getBoolean("sameSizeMemos", true)
    fun setSameSize(ctx: Context, on: Boolean) = prefs(ctx).edit().putBoolean("sameSizeMemos", on).apply()
}

/** The same colours as on the desktop: light theme, dark theme. */
private val memoPalette = mapOf(
    "red" to (0xFFF8D7D3 to 0xFF5C2B29), "orange" to (0xFFFBE3C4 to 0xFF614A19), "yellow" to (0xFFFFF6C2 to 0xFF635D19),
    "green" to (0xFFDCF3D4 to 0xFF345920), "teal" to (0xFFD4F1EC to 0xFF16504B), "blue" to (0xFFD6EBF7 to 0xFF2D555E),
    "darkblue" to (0xFFD4DDF6 to 0xFF1E3A5F), "purple" to (0xFFE8DCF5 to 0xFF42275E), "pink" to (0xFFF8DCEB to 0xFF5B2245),
    "brown" to (0xFFEBDFD4 to 0xFF442F19), "gray" to (0xFFE8EAED to 0xFF3C3F43),
)

private fun memoColor(name: String, dark: Boolean): Color? = memoPalette[name]?.let { Color(if (dark) it.second else it.first) }

/** Type a thought, press send: saved as a memo without opening it. */
@Composable
fun CaptureBar(modifier: Modifier = Modifier) {
    var text by rememberSaveable { mutableStateOf("") }
    var saving by remember { mutableStateOf(false) }
    val co = rememberCoroutineScope()
    fun save() {
        val typed = text.trim()
        if (typed.isEmpty() || saving) return
        saving = true
        co.launch {
            try {
                io {
                    val id = Pim.core.createItem("memo", "")
                    val blocks = JSONArray()
                    for (line in typed.lines()) blocks.put(JSONObject().put("i", -1).put("kind", "paragraph").put("text", line))
                    try {
                        Pim.core.saveNoteBlocks(id, "", blocks.toString())
                    } catch (e: Exception) {
                        runCatching { Pim.core.deleteItem(id) } // no empty memo left behind
                        throw e
                    }
                }
                text = ""
                Pim.changed()
            } catch (e: Exception) {
                Pim.notices.value = e.reason()
            } finally {
                saving = false
            }
        }
    }
    OutlinedTextField(
        text, { text = it }, modifier.fillMaxWidth(),
        placeholder = { Text("Capture a thought…") },
        shape = RoundedCornerShape(16.dp),
        maxLines = 4,
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Send),
        keyboardActions = KeyboardActions(onSend = { save() }),
        trailingIcon = {
            if (text.isNotBlank()) {
                IconButton(onClick = { save() }, enabled = !saving) {
                    Icon(Icons.AutoMirrored.Filled.Send, "Save memo", tint = MaterialTheme.colorScheme.primary)
                }
            }
        },
    )
}

/** Memo cards in columns, pinned ones first. */
@Composable
fun MemoBoard(items: List<JSONObject>, sameSize: Boolean, open: (String) -> Unit) {
    val (pinned, others) = items.partition { it.optBoolean("pinned") }
    LazyVerticalStaggeredGrid(
        StaggeredGridCells.Adaptive(160.dp), Modifier.fillMaxSize(),
        contentPadding = PaddingValues(12.dp, 4.dp, 12.dp, 88.dp),
        verticalItemSpacing = 10.dp, horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        if (pinned.isNotEmpty()) {
            item(key = "pinned", span = StaggeredGridItemSpan.FullLine) { BoardLabel("Pinned", pinned.size) }
            items(pinned, key = { it.str("id") }) { m -> HoldMenu(m, "memo", { open(m.str("id")) }) { hold -> MemoCard(m, sameSize, hold) { open(m.str("id")) } } }
            if (others.isNotEmpty()) item(key = "others", span = StaggeredGridItemSpan.FullLine) { BoardLabel("Others", others.size) }
        }
        items(others, key = { it.str("id") }) { m -> HoldMenu(m, "memo", { open(m.str("id")) }) { hold -> MemoCard(m, sameSize, hold) { open(m.str("id")) } } }
    }
}

@Composable
private fun BoardLabel(text: String, count: Int) = Text(
    "${text.uppercase()}  $count", Modifier.padding(start = 4.dp, top = 4.dp),
    style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.SemiBold, color = MaterialTheme.colorScheme.onSurfaceVariant,
)

@Composable
private fun MemoCard(item: JSONObject, sameSize: Boolean, onHold: () -> Unit, onClick: () -> Unit) {
    val c = MaterialTheme.colorScheme
    val dark = LocalInk.current.dark
    val color = memoColor(item.str("color"), dark)
    val paper = color?.copy(alpha = if (dark) 0.3f else 0.45f)?.compositeOver(c.surfaceContainerLow) ?: c.surfaceContainerLow
    val strip = color?.copy(alpha = 0.9f)?.compositeOver(c.surfaceContainerLow) ?: c.surfaceContainerHigh
    // the memo's colour, readable on its own card
    val tone = color?.let { if (dark) lerp(it, Color.White, 0.45f) else lerp(it, Color.Black, 0.45f) } ?: c.primary

    val title = item.str("title")
    val pinned = item.optBoolean("pinned")
    val preview = item.optJSONArray("preview")
    val lines = (if (preview != null) List(preview.length()) { preview.optString(it) } else emptyList())
    val shown = lines.filter { !it.startsWith("☑") } // ticked ones are only counted
    val checks = item.optJSONArray("checks")
    val ticked = checks?.optInt(0) ?: 0
    val all = checks?.optInt(1) ?: 0

    Surface(
        modifier = Modifier.fillMaxWidth().then(if (sameSize) Modifier.height(178.dp) else Modifier).clip(RoundedCornerShape(14.dp)).tapOrHold(onClick, onHold),
        shape = RoundedCornerShape(14.dp), color = paper,
        border = BorderStroke(1.dp, color?.let { tone.copy(alpha = 0.45f) } ?: c.outlineVariant),
    ) {
        Column {
            if (title.isNotBlank()) {
                Row(Modifier.fillMaxWidth().background(strip).padding(start = 12.dp, end = 10.dp, top = 9.dp, bottom = 9.dp)) {
                    Text(title, Modifier.weight(1f), style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold, color = c.onSurface, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    if (pinned) Pin(Modifier.padding(start = 6.dp, top = 2.dp))
                }
                Box(Modifier.fillMaxWidth().height(1.dp).background(color?.let { tone.copy(alpha = 0.6f) } ?: c.outlineVariant))
            }
            Column(Modifier.padding(12.dp).then(if (sameSize) Modifier.weight(1f) else Modifier)) {
                Row(if (sameSize) Modifier.weight(1f) else Modifier) {
                    // never scrolls: it only tells whether the text is longer than the card
                    val room = rememberScrollState()
                    Box(Modifier.weight(1f).then(if (sameSize) Modifier.fillMaxHeight() else Modifier)) {
                        Column(if (sameSize) Modifier.verticalScroll(room, enabled = false) else Modifier, verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            if (lines.isEmpty() && title.isBlank()) Text("Empty memo", style = MaterialTheme.typography.bodyMedium, color = c.onSurfaceVariant)
                            for (line in shown) MemoLine(line, if (sameSize) 6 else 8)
                            if (item.optBoolean("more")) Text("…", color = c.onSurfaceVariant)
                        }
                        if (sameSize && room.maxValue in 1 until Int.MAX_VALUE) {
                            Box(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(28.dp).background(Brush.verticalGradient(listOf(paper.copy(alpha = 0f), paper))))
                        }
                    }
                    if (pinned && title.isBlank()) Pin(Modifier.padding(start = 6.dp))
                }
                if (ticked > 0) {
                    Text(
                        if (ticked == 1) "✓ 1 ticked item" else "✓ $ticked ticked items", Modifier.padding(top = 6.dp),
                        style = MaterialTheme.typography.labelMedium, color = c.onSurfaceVariant, maxLines = 1,
                    )
                }
                if (all > 0) {
                    Box(Modifier.padding(top = 6.dp).fillMaxWidth().height(4.dp).clip(RoundedCornerShape(2.dp)).background(c.onSurface.copy(alpha = 0.12f))) {
                        Box(Modifier.fillMaxWidth(ticked.toFloat() / all).height(4.dp).background(tone))
                    }
                }
            }
        }
    }
}

@Composable
private fun MemoLine(line: String, max: Int) = Row {
    val check = line.startsWith("☐")
    if (check) {
        Box(Modifier.padding(top = 3.dp, end = 7.dp).size(13.dp).border(1.5.dp, MaterialTheme.colorScheme.onSurfaceVariant, RoundedCornerShape(4.dp)))
    }
    Text(
        if (check) line.drop(1).trim() else line, style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.onSurface, maxLines = max, overflow = TextOverflow.Ellipsis,
    )
}

@Composable
private fun Pin(modifier: Modifier) = Icon(Icons.Filled.PushPin, "Pinned", modifier.size(15.dp), tint = MaterialTheme.colorScheme.primary)
