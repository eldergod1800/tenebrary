package app.pim.mobile.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.RowScope
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight

// The desktop's colours (apps/desktop/qml/Ink.qml), so both look like one app.
private val Dark = darkColorScheme(
    primary = Color(0xFF9B8CFF), onPrimary = Color(0xFF121316),
    primaryContainer = Color(0xFF3D3966), onPrimaryContainer = Color(0xFFE8E5FF),
    secondary = Color(0xFFC9C3FF), onSecondary = Color(0xFF121316),
    secondaryContainer = Color(0xFF2F2C4A), onSecondaryContainer = Color(0xFFE8E5FF),
    tertiary = Color(0xFF6EA8FE), onTertiary = Color(0xFF121316),
    background = Color(0xFF191A1F), onBackground = Color(0xFFE8E8EC),
    surface = Color(0xFF191A1F), onSurface = Color(0xFFE8E8EC),
    surfaceVariant = Color(0xFF24262D), onSurfaceVariant = Color(0xFFA9ABB4),
    surfaceTint = Color(0xFF9B8CFF),
    surfaceDim = Color(0xFF121316), surfaceBright = Color(0xFF2C2E36),
    surfaceContainerLowest = Color(0xFF121316), surfaceContainerLow = Color(0xFF1D1F24), surfaceContainer = Color(0xFF17181C),
    surfaceContainerHigh = Color(0xFF24262D), surfaceContainerHighest = Color(0xFF24262D),
    outline = Color(0xFF8B8E99), outlineVariant = Color(0xFF33363E),
    error = Color(0xFFF2766B), onError = Color(0xFF121316),
    errorContainer = Color(0xFF4A2528), onErrorContainer = Color(0xFFFFD9D5),
)
private val Light = lightColorScheme(
    primary = Color(0xFF6A58E0), onPrimary = Color.White,
    primaryContainer = Color(0xFFDEDAFF), onPrimaryContainer = Color(0xFF35298F),
    secondary = Color(0xFF4B3CBC), onSecondary = Color.White,
    secondaryContainer = Color(0xFFDEDAFF), onSecondaryContainer = Color(0xFF35298F),
    tertiary = Color(0xFF2A68C8), onTertiary = Color.White,
    background = Color(0xFFF7F7FA), onBackground = Color(0xFF24262D),
    surface = Color(0xFFF7F7FA), onSurface = Color(0xFF24262D),
    surfaceVariant = Color(0xFFECECF2), onSurfaceVariant = Color(0xFF585B67),
    surfaceTint = Color(0xFF6A58E0),
    surfaceDim = Color(0xFFE6E6ED), surfaceBright = Color.White,
    surfaceContainerLowest = Color.White, surfaceContainerLow = Color.White, surfaceContainer = Color(0xFFF0F0F5),
    surfaceContainerHigh = Color(0xFFF3F3F7), surfaceContainerHighest = Color(0xFFECECF2),
    outline = Color(0xFF686B77), outlineVariant = Color(0xFFC9CAD6),
    error = Color(0xFFC5352A), onError = Color.White,
)

/** What Material's colour scheme has no place for. */
class Ink(val dark: Boolean) {
    /** Behind a page's title, left to right. */
    val band = Brush.horizontalGradient(
        if (dark) listOf(Color(0xFF4A3F8F), Color(0xFF3A3F7D), Color(0xFF27506F))
        else listOf(Color(0xFFCFC6FF), Color(0xFFD3D4FB), Color(0xFFC3E0F3)),
    )
    val bandText = if (dark) Color.White else Color(0xFF1B1838)
    /** Of main note folders, by number: same order and count as the desktop's. */
    val folders = if (dark) listOf(
        Color(0xFF6EA8FE), Color(0xFFE8A25A), Color(0xFF5FB38A), Color(0xFFD07FD6), Color(0xFFF2766B), Color(0xFF4FC1D0),
        Color(0xFFD9C04F), Color(0xFF9B8CFF), Color(0xFFF08BB0), Color(0xFF9AC45A), Color(0xFFC79A78), Color(0xFF8FA3BF),
    ) else listOf(
        Color(0xFF2A68C8), Color(0xFFB8650A), Color(0xFF23805A), Color(0xFF9A3FA2), Color(0xFFC5352A), Color(0xFF0F7F92),
        Color(0xFF8F7400), Color(0xFF6A58E0), Color(0xFFC03A72), Color(0xFF55801A), Color(0xFF8A5A36), Color(0xFF53687F),
    )
}
/** How many folder colours there are. */
const val FOLDER_COLORS = 12

/** Colour numbers of the main folders, synced with the desktop. */
val LocalFolderColors = compositionLocalOf<Map<String, Int>> { emptyMap() }

/** A folder's colour: its main folder's. null: none, or not a folder. */
@Composable
fun folderColor(path: String): Color? = LocalFolderColors.current[path.substringBefore('/')]?.let { LocalInk.current.folders[it % FOLDER_COLORS] }

val LocalInk = staticCompositionLocalOf { Ink(true) }

@Composable
fun PimTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    CompositionLocalProvider(LocalInk provides remember(dark) { Ink(dark) }) {
        MaterialTheme(colorScheme = if (dark) Dark else Light, content = content)
    }
}

/** A page's title on the coloured band, up behind the status bar. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BandBar(title: String, onBack: (() -> Unit)? = null, actions: @Composable RowScope.() -> Unit = {}) {
    val ink = LocalInk.current
    TopAppBar(
        title = { Text(title, fontWeight = FontWeight.Bold) },
        modifier = Modifier.background(ink.band),
        navigationIcon = { if (onBack != null) IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") } },
        actions = actions,
        colors = TopAppBarDefaults.topAppBarColors(
            containerColor = Color.Transparent, scrolledContainerColor = Color.Transparent,
            titleContentColor = ink.bandText, navigationIconContentColor = ink.bandText, actionIconContentColor = ink.bandText,
        ),
    )
}

/** Priority colours shared by the to-do screens (0 = none). */
fun priorityColor(p: Int): Color? = when (p) {
    3 -> Color(0xFFD9534F)
    2 -> Color(0xFFE8A33D)
    1 -> Color(0xFF4A90D9)
    else -> null
}
