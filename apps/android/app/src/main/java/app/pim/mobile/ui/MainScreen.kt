package app.pim.mobile.ui

import android.Manifest
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.StickyNote2
import androidx.compose.material.icons.outlined.AutoStories
import androidx.compose.material.icons.outlined.Cake
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Loop
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarResult
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.focus.focusProperties
import app.pim.mobile.Pim
import app.pim.mobile.io
import app.pim.mobile.obj
import app.pim.mobile.reason
import app.pim.mobile.str
import androidx.compose.runtime.key
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.produceState
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch

enum class Tab(val label: String) { Todos("To-dos"), Notes("Notes"), Memos("Memos"), Habits("Habits"), Journal("Journal"), Dates("Dates") }

@Composable
fun MainScreen(startInSettings: Boolean = false) {
    var tab by rememberSaveable { mutableStateOf(Tab.Todos) }
    var editing by rememberSaveable { mutableStateOf<String?>(null) }
    var settings by rememberSaveable { mutableStateOf(startInSettings) }
    var about by rememberSaveable { mutableStateOf(false) }
    var trash by rememberSaveable { mutableStateOf(false) }
    // opened from a link: what was open before it, and a to-do, habit or date
    var before by rememberSaveable { mutableStateOf(listOf<String>()) }
    var peek by remember { mutableStateOf<Pair<String, String>?>(null) }
    val co = rememberCoroutineScope()
    val opener = remember {
        fun edit(id: String) {
            peek = null
            editing?.takeIf { it != id }?.let { before = before + it }
            editing = id
        }
        Opener(::edit) { id ->
            co.launch {
                val it = io { Pim.core.noteBlocks(id) }.obj()
                val section = it.str("section")
                when {
                    section.isEmpty() -> Pim.notices.value = "That item isn't here any more."
                    it.optBoolean("deleted") -> Pim.notices.value = "That item is in the trash."
                    section in setOf("note", "memo", "journal") -> edit(id)
                    else -> peek = section to id
                }
            }
        }
    }
    val snackbar = remember { SnackbarHostState() }
    val syncing by Pim.syncBusy.collectAsState()

    val askNotify = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    LaunchedEffect(Unit) {
        if (Build.VERSION.SDK_INT >= 33) askNotify.launch(Manifest.permission.POST_NOTIFICATIONS)
    }
    LaunchedEffect(Unit) {
        // Show each message; clear it only once shown (clearing first would
        // cancel the snackbar).
        Pim.notices.collect { msg ->
            if (msg != null) {
                snackbar.showSnackbar(msg)
                Pim.notices.compareAndSet(msg, null)
            }
        }
    }

    LaunchedEffect(Unit) {
        // A newer one replaces the message still showing.
        Pim.undo.collectLatest { u ->
            if (u != null) {
                val r = snackbar.showSnackbar(u.message, "Undo", duration = SnackbarDuration.Long)
                Pim.undo.compareAndSet(u, null)
                if (r == SnackbarResult.ActionPerformed) Pim.scope.launch {
                    try { u.back(); Pim.changed() } catch (e: Exception) { Pim.notices.value = e.reason() }
                }
            }
        }
    }
    val rev by Pim.revision.collectAsState()
    val folderColors by produceState(emptyMap<String, Int>(), rev) {
        value = io { Pim.core.folderColors(FOLDER_COLORS.toUInt()) }.obj().let { o -> o.keys().asSequence().associateWith { o.optInt(it) } }
    }
    var moving by remember { mutableStateOf<Moving?>(null) }
    // After typing in the sheet, Android gives focus to the first text field
    // of the screen when it closes, and the keyboard would come up again.
    var canFocus by remember { mutableStateOf(true) }
    LaunchedEffect(moving) {
        if (moving != null) canFocus = false
        else if (!canFocus) { delay(400); canFocus = true }
    }

    // Keeps each tab as it was (folder, search, place in the list) while a
    // note, Settings or another tab is open.
    val tabs = rememberSaveableStateHolder()

    editing?.let { id ->
        fun back() { editing = before.lastOrNull(); before = before.dropLast(1) }
        BackHandler { back() }
        CompositionLocalProvider(LocalOpener provides opener) {
            key(id) { EditorScreen(id, onClose = ::back, onSignIn = { editing = null; before = emptyList(); settings = true }, messages = { SnackbarHost(snackbar) }) }
            peek?.let { (section, at) ->
                when (section) {
                    "task" -> TaskSheet(at) { peek = null }
                    "habit" -> HabitSheet(at) { peek = null }
                    "date" -> DateSheet(at) { peek = null }
                }
            }
        }
        return
    }
    if (about) {
        BackHandler { about = false }
        Scaffold(snackbarHost = { SnackbarHost(snackbar) }, topBar = { BandBar("About", onBack = { about = false }) }) { pad -> AboutScreen(Modifier.padding(pad)) }
        return
    }
    if (trash) {
        BackHandler { trash = false }
        Scaffold(snackbarHost = { SnackbarHost(snackbar) }, topBar = { BandBar("Trash", onBack = { trash = false }) }) { pad -> TrashScreen(Modifier.padding(pad)) }
        return
    }
    if (settings) {
        BackHandler { settings = false }
        Scaffold(snackbarHost = { SnackbarHost(snackbar) }, topBar = { BandBar("Settings", onBack = { settings = false }) }) { pad -> SettingsScreen(Modifier.padding(pad), onAbout = { about = true }, onTrash = { trash = true }) }
        return
    }

    Scaffold(
        snackbarHost = { SnackbarHost(snackbar) },
        topBar = {
            Column {
                BandBar(tab.label) {
                    if (syncing) CircularProgressIndicator(Modifier.size(18.dp), color = LocalInk.current.bandText, strokeWidth = 2.dp)
                    IconButton(onClick = { settings = true }) { Icon(Icons.Outlined.Settings, "Settings") }
                }
                SyncBanner(onSignIn = { settings = true })
            }
        },
        bottomBar = {
            // six names side by side: past a point bigger text wouldn't fit
            val label = MaterialTheme.typography.labelMedium.let { it.copy(fontSize = it.fontSize * minOf(1f, 1.2f / LocalDensity.current.fontScale)) }
            NavigationBar {
                for (t in Tab.entries) {
                    NavigationBarItem(
                        selected = tab == t,
                        onClick = { tab = t },
                        label = { Text(t.label, style = label, maxLines = 1, softWrap = false) },
                        icon = {
                            Icon(
                                when (t) {
                                    Tab.Todos -> Icons.Outlined.CheckCircle
                                    Tab.Notes -> Icons.Outlined.Description
                                    Tab.Memos -> Icons.AutoMirrored.Outlined.StickyNote2
                                    Tab.Habits -> Icons.Outlined.Loop
                                    Tab.Journal -> Icons.Outlined.AutoStories
                                    Tab.Dates -> Icons.Outlined.Cake
                                },
                                contentDescription = null,
                            )
                        },
                    )
                }
            }
        },
    ) { pad ->
        val m = Modifier.focusProperties { if (!canFocus) this.canFocus = false }.padding(pad)
        CompositionLocalProvider(LocalMove provides { moving = it }, LocalFolderColors provides folderColors, LocalOpener provides opener) { tabs.SaveableStateProvider(tab.name) { when (tab) {
            Tab.Todos -> TodosScreen(m)
            Tab.Notes -> NotesScreen("note", m, open = { editing = it })
            Tab.Memos -> NotesScreen("memo", m, open = { editing = it })
            Tab.Habits -> HabitsScreen(m)
            Tab.Journal -> JournalScreen(m, open = { editing = it })
            Tab.Dates -> DatesScreen(m)
        } } }
    }
    moving?.let { CompositionLocalProvider(LocalFolderColors provides folderColors) { MoveFlow(it) { moving = null } } }
}
