package app.pim.mobile.ui

import android.text.Html
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.automirrored.outlined.OpenInNew
import androidx.compose.material3.TextButton
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.FormatIndentDecrease
import androidx.compose.material.icons.automirrored.filled.FormatIndentIncrease
import androidx.compose.material.icons.automirrored.filled.FormatListBulleted
import androidx.compose.material.icons.filled.Archive
import androidx.compose.material.icons.filled.AttachFile
import androidx.compose.material.icons.filled.CheckBox
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.FormatListNumbered
import androidx.compose.material.icons.filled.PushPin
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.filled.Title
import androidx.compose.material.icons.filled.Unarchive
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material.icons.outlined.StarOutline
import androidx.compose.material.icons.automirrored.outlined.Subject
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.pim.mobile.Attachments
import app.pim.mobile.AutoLock
import app.pim.mobile.Pim
import app.pim.mobile.io
import app.pim.mobile.obj
import app.pim.mobile.reason
import app.pim.mobile.str
import coil.compose.AsyncImage
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONArray
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.produceState
import org.json.JSONObject

/** One block on screen. `i`: its index in the saved body (-1 = new). */
private class B(
    var i: Int,
    kind: String,
    text: String,
    checked: Boolean,
    level: Int,
    indent: Int,
    val editable: Boolean,
    val html: String,
    val image: String,
    val blob: String = "",
    looks: List<Look> = emptyList(),
    /** Split off this one with Enter: the core takes its formatting along. */
    val from: B? = null,
) {
    val key = nextKey++
    var kind by mutableStateOf(kind)
    var value by mutableStateOf(TextFieldValue(text))
    var checked by mutableStateOf(checked)
    var level by mutableIntStateOf(level)
    var indent by mutableIntStateOf(indent)
    var looks by mutableStateOf(looks)
    val focus = FocusRequester()

    private fun saved(): Int = if (i >= 0) i else from?.saved() ?: -1

    fun toJson(): JSONObject = JSONObject().put("i", i).put("kind", kind).put("text", value.text)
        .put("checked", checked).put("level", level).put("indent", indent).put("blob", blob)
        .apply { if (i < 0 && saved() >= 0) put("from", saved()) }

    companion object {
        var nextKey = 0L
        fun from(j: JSONObject) = B(
            j.optInt("i", -1), j.str("kind"), j.str("text"), j.optBoolean("checked"),
            j.optInt("level", 2), j.optInt("indent", 0), j.optBoolean("editable"), j.str("html"), j.str("image"), j.str("blob"), looks(j.optJSONArray("spans")),
        )
        fun file(j: JSONObject) = B(-1, "file", j.str("name"), false, 2, 0, false, "", "", j.str("blob"))
        fun blank(kind: String = "paragraph", indent: Int = 0) = B(-1, kind, "", false, 2, indent, true, "", "")
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EditorScreen(id: String, onClose: () -> Unit, onSignIn: () -> Unit, messages: @Composable () -> Unit) {
    val blocks = remember(id) { mutableStateListOf<B>() }
    var title by remember(id) { mutableStateOf("") }
    var meta by remember(id) { mutableStateOf(JSONObject()) }
    var loaded by remember(id) { mutableStateOf(false) }
    var edits by remember { mutableIntStateOf(0) }
    var focused by remember { mutableStateOf<B?>(null) }
    var focusNext by remember { mutableStateOf<B?>(null) }
    val co = rememberCoroutineScope()
    val memo = meta.str("section") == "memo"
    val journal = meta.str("section") == "journal"
    val task = meta.str("section") == "task" // its notes
    val opener = LocalOpener.current

    LaunchedEffect(id) {
        val j = io { Pim.core.noteBlocks(id) }.obj()
        meta = j
        title = j.str("title")
        blocks.clear()
        j.optJSONArray("blocks")?.let { a -> for (k in 0 until a.length()) blocks.add(B.from(a.getJSONObject(k))) }
        // a line to write on, also below a file or a picture
        if (blocks.isEmpty() || !blocks.last().editable) blocks.add(B.blank())
        loaded = true
        if (blocks.size == 1 && blocks[0].value.text.isEmpty()) focusNext = blocks[0]
    }

    // Without the empty line offered below a file or a picture, until
    // something is written on it: just looking at a note doesn't change it.
    fun written(): List<B> {
        val spare = blocks.size > 1 && !blocks[blocks.size - 2].editable && blocks.last().let { it.i < 0 && it.kind == "paragraph" && it.value.text.isEmpty() }
        return if (spare) blocks.dropLast(1) else blocks.toList()
    }
    fun payload() = JSONArray().apply { written().forEach { put(it.toJson()) } }.toString()

    // Saves; afterwards every block is at its own position in the body.
    suspend fun save() {
        if (!loaded) return
        val t = title
        val p = payload()
        val sent = written()
        try {
            val changed = io { Pim.core.saveNoteBlocks(id, t, p) }
            sent.forEachIndexed { k, b -> b.i = k }
            if (changed) Pim.changed()
        } catch (e: Exception) {
            Pim.notices.value = e.reason()
        }
    }

    fun edited() { edits++ }
    LaunchedEffect(edits) {
        if (edits == 0) return@LaunchedEffect
        delay(800)
        save()
    }
    val draft: suspend () -> Unit = remember(id) { { save() } }
    DisposableEffect(id) {
        Pim.drafts.add(draft)
        onDispose {
            Pim.drafts.remove(draft)
            // Last save outlives the screen.
            val t = title
            val p = payload()
            // Nothing written (no title, no text, no picture or table): drop it
            // rather than leave a blank item behind, e.g. "Write today" then Back.
            val blank = !task && t.isBlank() && blocks.all { it.editable && it.value.text.isBlank() }
            if (loaded) Pim.scope.launch {
                val empty = blank && (!journal || runCatching {
                    val e = JSONObject(Pim.core.journalEntry(id))
                    e.optInt("mood") == 0 && e.str("location").isEmpty() && e.str("weather").isEmpty() && !e.optBoolean("starred")
                }.getOrDefault(false))
                if (empty) runCatching { Pim.core.deleteItem(id) }.onSuccess { Pim.changed() }
                else runCatching { Pim.core.saveNoteBlocks(id, t, p) }.onSuccess { if (it) Pim.changed() }
            }
        }
    }
    val ctx = LocalContext.current
    val attach = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) co.launch {
            try {
                val b = B.file(io { Attachments.add(ctx, uri) })
                // where the cursor is; an empty line there stays below the file
                val at = blocks.indexOf(focused).let { if (it < 0) blocks.lastIndex else it }
                val line = blocks.getOrNull(at)
                val empty = line != null && line.editable && line.value.text.isEmpty()
                blocks.add(if (empty) at else at + 1, b)
                if (!blocks.last().editable) blocks.add(B.blank())
                edited()
            } catch (e: Exception) {
                Pim.notices.value = e.reason()
            }
        }
    }
    val listState = rememberLazyListState()
    // Opening an entry focuses its text; keep the title and header in view.
    LaunchedEffect(loaded) { if (loaded) { withFrameNanos { }; listState.scrollToItem(0) } }
    LaunchedEffect(focusNext) {
        focusNext?.let {
            // Next frame: the new block's field exists by then.
            withFrameNanos { }
            // Below the keyboard it doesn't exist yet and can't take the cursor: scroll there first.
            val at = blocks.indexOf(it) + (if (journal) 2 else 1) // after the title and the journal header
            val view = listState.layoutInfo
            if (it in blocks && view.visibleItemsInfo.none { v -> v.index == at }) {
                listState.scrollToItem(at, -view.viewportSize.height / 2)
                withFrameNanos { }
            }
            runCatching { it.focus.requestFocus() }
            focusNext = null
        }
    }

    fun setFlag(key: String, value: Boolean) = co.launch {
        try {
            io { Pim.core.setFlag(id, key, value.toString()) }
            meta = JSONObject(meta.toString()).put(key, value)
            Pim.changed()
        } catch (e: Exception) {
            Pim.notices.value = e.reason()
        }
    }

    Scaffold(
        snackbarHost = messages,
        topBar = {
            Column {
                TopAppBar(
                    title = {},
                    navigationIcon = { IconButton(onClick = onClose) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") } },
                    actions = {
                        IconButton(onClick = {
                            AutoLock.picking = true
                            attach.launch(arrayOf("*/*"))
                        }) { Icon(Icons.Filled.AttachFile, "Attach a file") }
                        if (journal) {
                            val rev by Pim.revision.collectAsState()
                            val starred by produceState(false, rev, id) { value = io { JSONObject(Pim.core.journalEntry(id)).optBoolean("starred") } }
                            IconButton(onClick = {
                                co.launch {
                                    try {
                                        io { Pim.core.updateJournal(id, JSONObject().put("starred", !starred).toString()) }
                                        Pim.changed()
                                    } catch (e: Exception) {
                                        Pim.notices.value = e.reason()
                                    }
                                }
                            }) {
                                Icon(if (starred) Icons.Filled.Star else Icons.Outlined.StarOutline, if (starred) "Unstar" else "Star")
                            }
                        }
                        if (!journal && !task) {
                        val pinned = meta.optBoolean("pinned")
                        IconButton(onClick = { setFlag("pinned", !pinned) }) {
                            Icon(if (pinned) Icons.Filled.PushPin else Icons.Outlined.PushPin, if (pinned) "Unpin" else "Pin")
                        }
                        if (memo) {
                            val arch = meta.optBoolean("archived")
                            IconButton(onClick = { setFlag("archived", !arch) }) {
                                Icon(if (arch) Icons.Filled.Unarchive else Icons.Filled.Archive, if (arch) "Unarchive" else "Archive")
                            }
                        } else {
                            val fav = meta.optBoolean("favorite")
                            IconButton(onClick = { setFlag("favorite", !fav) }) {
                                Icon(if (fav) Icons.Filled.Star else Icons.Outlined.StarOutline, if (fav) "Unfavorite" else "Favorite")
                            }
                        }
                        }
                        if (!task) IconButton(onClick = {
                            co.launch {
                                save()
                                trash(io { Pim.core.noteBlocks(id) }.obj())
                                onClose()
                            }
                        }) { Icon(Icons.Outlined.DeleteOutline, "Delete") }
                    },
                )
                SyncBanner(onSignIn = onSignIn)
            }
        },
        bottomBar = {
            focused?.takeIf { it.editable }?.let { b ->
                Surface(tonalElevation = 3.dp, modifier = Modifier.windowInsetsPadding(WindowInsets.ime.union(WindowInsets.navigationBars))) {
                    Column {
                    val sel = b.value.selection
                    if (sel.collapsed && b.kind != "code") linkAt(b.value.text, b.looks, sel.start)?.let { (link, text) ->
                        TextButton(onClick = { co.launch { save(); openLink(ctx, opener, link, text) } }, Modifier.padding(horizontal = 8.dp)) {
                            Icon(Icons.AutoMirrored.Outlined.OpenInNew, null)
                            Text("Open ${linkLabel(link, text)}", Modifier.padding(start = 8.dp), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                    Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp), horizontalArrangement = Arrangement.SpaceEvenly) {
                        fun kind(k: String) { b.kind = if (b.kind == k) "paragraph" else k; edited() }
                        IconButton(onClick = { kind("heading") }) { Icon(Icons.Filled.Title, "Heading") }
                        IconButton(onClick = { kind("bullet") }) { Icon(Icons.AutoMirrored.Filled.FormatListBulleted, "Bullet list") }
                        IconButton(onClick = { kind("numbered") }) { Icon(Icons.Filled.FormatListNumbered, "Numbered list") }
                        IconButton(onClick = { kind("check") }) { Icon(Icons.Filled.CheckBox, "Checklist") }
                        IconButton(onClick = { kind("paragraph") }) { Icon(Icons.AutoMirrored.Outlined.Subject, "Plain text") }
                        IconButton(onClick = { if (b.indent > 0) { b.indent--; edited() } }) { Icon(Icons.AutoMirrored.Filled.FormatIndentDecrease, "Outdent") }
                        IconButton(onClick = { if (b.indent < 8) { b.indent++; edited() } }) { Icon(Icons.AutoMirrored.Filled.FormatIndentIncrease, "Indent") }
                        IconButton(onClick = {
                            val k = blocks.indexOf(b)
                            if (k >= 0) {
                                blocks.removeAt(k)
                                if (blocks.isEmpty()) blocks.add(B.blank())
                                focusNext = blocks[(k - 1).coerceAtLeast(0)]
                                edited()
                            }
                        }) { Icon(Icons.Filled.Delete, "Delete block") }
                    }
                    }
                }
            }
        },
    ) { pad ->
        // the toolbar's padding already includes the keyboard: don't leave room for it twice
        LazyColumn(Modifier.fillMaxSize().padding(pad).consumeWindowInsets(pad).imePadding().padding(horizontal = 20.dp), state = listState) {
            item(key = "title") {
                // The title is one line: Enter goes on to the text.
                fun toText() { focusNext = blocks.firstOrNull { it.editable } }
                if (task) Text(title, Modifier.padding(vertical = 8.dp), style = MaterialTheme.typography.headlineSmall)
                else BasicTextField(
                    title, { v ->
                        val typed = v.length == title.length + 1 && v.count { it == '\n' } > title.count { it == '\n' }
                        if (typed) toText() else { title = v.replace('\n', ' '); edited() }
                    },
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Next),
                    keyboardActions = KeyboardActions(onNext = { toText() }),
                    textStyle = MaterialTheme.typography.headlineSmall.copy(color = MaterialTheme.colorScheme.onSurface),
                    cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
                    modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp),
                    decorationBox = { inner ->
                        if (title.isEmpty()) Text(if (journal || memo) "Title (optional)" else "Title", style = MaterialTheme.typography.headlineSmall, color = MaterialTheme.colorScheme.outline)
                        inner()
                    },
                )
            }
            if (journal) item(key = "meta") { JournalMeta(id) }
            itemsIndexed(blocks, key = { _, b -> b.key }) { k, b ->
                if (b.editable) {
                    val number = if (b.kind == "numbered") {
                        var n = 1
                        var j = k - 1
                        while (j >= 0 && blocks[j].kind == "numbered" && blocks[j].indent >= b.indent) {
                            if (blocks[j].indent == b.indent) n++
                            j--
                        }
                        n
                    } else 0
                    TextBlock(
                        b, number,
                        onChange = { v ->
                            b.looks = b.looks.moved(b.value.text, v.text)
                            val nl = v.text.indexOf('\n')
                            if (nl >= 0 && b.kind != "code") {
                                // Enter: split into a new block of the same kind.
                                b.value = TextFieldValue(v.text.substring(0, nl), TextRange(nl))
                                val nextKind = when (b.kind) { "heading", "quote", "callout" -> "paragraph"; else -> b.kind }
                                val nb = B(-1, nextKind, "", false, 2, b.indent, true, "", "", looks = b.looks.from(nl + 1), from = b)
                                b.looks = b.looks.filter { it.start < nl }.map { it.copy(end = it.end.coerceAtMost(nl)) }
                                nb.value = TextFieldValue(v.text.substring(nl + 1), TextRange(0))
                                blocks.add(k + 1, nb)
                                focusNext = nb
                            } else {
                                b.value = v
                            }
                            edited()
                        },
                        onBackspaceEmpty = {
                            if (b.kind != "paragraph" || b.indent > 0) {
                                b.kind = "paragraph"; b.indent = 0
                            } else if (blocks.size > 1) {
                                blocks.removeAt(k)
                                focusNext = blocks[(k - 1).coerceAtLeast(0)]
                            }
                            edited()
                        },
                        onFocus = { focused = b },
                        onCheck = { b.checked = it; edited() },
                    )
                } else {
                    if (b.kind == "file") FileBlock(b.blob, b.value.text) {
                        blocks.remove(b)
                        if (blocks.isEmpty()) blocks.add(B.blank())
                        edited()
                    } else FixedBlock(b)
                }
            }
            item {
                // Tap below the last block to keep writing.
                Spacer(Modifier.fillMaxWidth().heightIn(min = 160.dp))
            }
        }
    }
}

@Composable
private fun TextBlock(
    b: B,
    number: Int,
    onChange: (TextFieldValue) -> Unit,
    onBackspaceEmpty: () -> Unit,
    onFocus: () -> Unit,
    onCheck: (Boolean) -> Unit,
) {
    val base = MaterialTheme.typography.bodyLarge.copy(color = MaterialTheme.colorScheme.onSurface)
    val style: TextStyle = when (b.kind) {
        "heading" -> when (b.level) {
            1 -> MaterialTheme.typography.headlineSmall
            2 -> MaterialTheme.typography.titleLarge
            else -> MaterialTheme.typography.titleMedium
        }.copy(color = MaterialTheme.colorScheme.onSurface, fontWeight = FontWeight.SemiBold)
        "code" -> base.copy(fontFamily = FontFamily.Monospace, fontSize = 14.sp)
        "quote" -> base.copy(color = MaterialTheme.colorScheme.onSurfaceVariant)
        "check" -> if (b.checked) base.copy(textDecoration = TextDecoration.LineThrough, color = MaterialTheme.colorScheme.onSurfaceVariant) else base
        else -> base
    }
    Row(Modifier.fillMaxWidth().padding(start = (b.indent * 20).dp, top = 2.dp, bottom = 2.dp), verticalAlignment = Alignment.Top) {
        when (b.kind) {
            "bullet" -> Text("•", style = base, modifier = Modifier.widthIn(min = 22.dp).padding(top = 1.dp))
            "numbered" -> Text("$number.", style = base, modifier = Modifier.widthIn(min = 26.dp).padding(top = 1.dp))
            "check" -> Checkbox(b.checked, onCheck, Modifier.padding(end = 4.dp).width(32.dp).heightIn(max = 28.dp))
            "quote", "callout" -> Surface(color = MaterialTheme.colorScheme.primary, modifier = Modifier.width(3.dp).heightIn(min = 24.dp)) {}
        }
        if (b.kind == "quote" || b.kind == "callout") Spacer(Modifier.width(10.dp))
        BasicTextField(
            b.value, onChange,
            textStyle = style,
            cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
            visualTransformation = if (b.kind == "code") VisualTransformation.None else LineLook(b.looks, MaterialTheme.colorScheme.primary),
            modifier = Modifier
                .weight(1f)
                .padding(vertical = 4.dp)
                .focusRequester(b.focus)
                .onFocusChanged { if (it.isFocused) onFocus() }
                .onPreviewKeyEvent { e ->
                    if (e.type == KeyEventType.KeyDown && e.key == Key.Backspace && b.value.text.isEmpty()) {
                        onBackspaceEmpty(); true
                    } else false
                },
        )
    }
}

/** A block the phone shows but doesn't edit (tables, pictures, charts …). */
@Composable
private fun FixedBlock(b: B) {
    when (b.kind) {
        "image" -> AsyncImage(model = b.image, contentDescription = b.value.text, modifier = Modifier.fillMaxWidth().padding(vertical = 6.dp))
        "divider" -> Surface(color = MaterialTheme.colorScheme.outlineVariant, modifier = Modifier.fillMaxWidth().padding(vertical = 10.dp).heightIn(min = 1.dp, max = 1.dp)) {}
        else -> Surface(
            color = MaterialTheme.colorScheme.surfaceVariant,
            shape = MaterialTheme.shapes.small,
            modifier = Modifier.fillMaxWidth().padding(vertical = 6.dp),
        ) {
            Column(Modifier.padding(10.dp)) {
                val label = when (b.kind) {
                    "table" -> "Table"; "chart" -> "Chart"
                    "diagram" -> "Diagram"; "math" -> "Math"; "embed" -> "Linked item"; else -> b.kind
                }
                Text("$label · edit on the desktop", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.primary)
                val text = remember(b.html) { Html.fromHtml(b.html, Html.FROM_HTML_MODE_COMPACT).toString().trim() }
                if (text.isNotEmpty()) Text(text, style = MaterialTheme.typography.bodySmall, maxLines = 8)
            }
        }
    }
}
