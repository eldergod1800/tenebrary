package app.pim.mobile.ui

import android.Manifest
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.StickyNote2
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import app.pim.mobile.Pim

enum class Tab(val label: String) { Todos("To-dos"), Notes("Notes"), Memos("Memos"), Settings("Settings") }

@Composable
fun MainScreen() {
    var tab by rememberSaveable { mutableStateOf(Tab.Todos) }
    var editing by rememberSaveable { mutableStateOf<String?>(null) }
    val snackbar = remember { SnackbarHostState() }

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
        EditorScreen(id, onClose = { editing = null })
        return
    }

    Scaffold(
        snackbarHost = { SnackbarHost(snackbar) },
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
                                    Tab.Settings -> Icons.Outlined.Settings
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
            Tab.Settings -> SettingsScreen(m)
        }
    }
}
