package app.pim.mobile.ui

import android.os.Build
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext

private val Light = lightColorScheme(primary = Color(0xFF2E5E4E), secondary = Color(0xFF6B5B3E), tertiary = Color(0xFF3E5C76))
private val Dark = darkColorScheme(primary = Color(0xFF8FCFB6), secondary = Color(0xFFD8C39C), tertiary = Color(0xFFA8C8E8))

@Composable
fun PimTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    val ctx = LocalContext.current
    val scheme = when {
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.S -> if (dark) dynamicDarkColorScheme(ctx) else dynamicLightColorScheme(ctx)
        dark -> Dark
        else -> Light
    }
    MaterialTheme(colorScheme = scheme, content = content)
}

/** Priority colours shared by the to-do screens (0 = none). */
fun priorityColor(p: Int): Color? = when (p) {
    3 -> Color(0xFFD9534F)
    2 -> Color(0xFFE8A33D)
    1 -> Color(0xFF4A90D9)
    else -> null
}
