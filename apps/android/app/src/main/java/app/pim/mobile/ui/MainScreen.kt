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
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.StickyNote2
import androidx.compose.material.icons.outlined.AutoStories
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Loop
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import app.pim.mobile.Pim

enum class Tab(val label: String) { Todos("To-dos"), Notes("Notes"), Memos("Memos"), Habits("Habits"), Journal("Journal") }

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MainScreen() {
    var tab by rememberSaveable { mutableStateOf(Tab.Todos) }
    var editing by rememberSaveable { mutableStateOf<String?>(null) }
    var settings by rememberSaveable { mutableStateOf(false) }
    var about by rememberSaveable { mutableStateOf(false) }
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

    editing?.let { id ->
        BackHandler { editing = null }
        EditorScreen(id, onClose = { editing = null }, onSignIn = { editing = null; settings = true })
        return
    }
    if (about) {
        BackHandler { about = false }
        Scaffold(topBar = {
            TopAppBar(
                title = { Text("About") },
                navigationIcon = { IconButton(onClick = { about = false }) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") } },
            )
        }) { pad -> AboutScreen(Modifier.padding(pad)) }
        return
    }
    if (settings) {
        BackHandler { settings = false }
        Scaffold(topBar = {
            TopAppBar(
                title = { Text("Settings") },
                navigationIcon = { IconButton(onClick = { settings = false }) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") } },
            )
        }) { pad -> SettingsScreen(Modifier.padding(pad), onAbout = { about = true }) }
        return
    }

    Scaffold(
        snackbarHost = { SnackbarHost(snackbar) },
        topBar = {
            Column {
                TopAppBar(
                    title = { Text(tab.label) },
                    actions = {
                        if (syncing) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                        IconButton(onClick = { settings = true }) { Icon(Icons.Outlined.Settings, "Settings") }
                    },
                )
                SyncBanner(onSignIn = { settings = true })
            }
        },
        bottomBar = {
            NavigationBar {
                for (t in Tab.entries) {
                    NavigationBarItem(
                        selected = tab == t,
                        onClick = { tab = t },
                        label = { Text(t.label) },
                        icon = {
                            Icon(
                                when (t) {
                                    Tab.Todos -> Icons.Outlined.CheckCircle
                                    Tab.Notes -> Icons.Outlined.Description
                                    Tab.Memos -> Icons.AutoMirrored.Outlined.StickyNote2
                                    Tab.Habits -> Icons.Outlined.Loop
                                    Tab.Journal -> Icons.Outlined.AutoStories
                                },
                                contentDescription = null,
                            )
                        },
                    )
                }
            }
        },
    ) { pad ->
        val m = Modifier.padding(pad)
        when (tab) {
            Tab.Todos -> TodosScreen(m)
            Tab.Notes -> NotesScreen("note", m, open = { editing = it })
            Tab.Memos -> NotesScreen("memo", m, open = { editing = it })
            Tab.Habits -> HabitsScreen(m)
            Tab.Journal -> JournalScreen(m, open = { editing = it })
        }
    }
}
