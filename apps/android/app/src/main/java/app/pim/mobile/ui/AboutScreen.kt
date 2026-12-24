package app.pim.mobile.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.pim.mobile.Pim
import app.pim.mobile.R
import app.pim.mobile.obj
import app.pim.mobile.str

/** Which version this is, what the app is, and how to donate. */
@Composable
fun AboutScreen(modifier: Modifier) {
    val ctx = LocalContext.current
    val about = remember { Pim.core.about().obj() }
    // What is really installed, straight from Android.
    val version = remember { ctx.packageManager.getPackageInfo(ctx.packageName, 0).let { "${it.versionName} (build ${it.longVersionCode})" } }
    val links = LocalUriHandler.current
    val faint = MaterialTheme.colorScheme.onSurfaceVariant

    Column(
        modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Image(painterResource(R.drawable.ic_launcher), contentDescription = null, Modifier.size(96.dp))
        Text("Tenebrary", style = MaterialTheme.typography.headlineMedium)
        SelectionContainer { Text("Version $version", color = faint) }
        Text(about.str("summary"), textAlign = TextAlign.Center)

        val donate = about.str("donate")
        if (donate.isNotEmpty()) {
            Text("If Tenebrary is useful to you, you can help keep it going.", textAlign = TextAlign.Center)
            Button(onClick = { runCatching { links.openUri(donate) }.onFailure { Pim.notices.value = "No app here can open $donate" } }) { Text("Donate") }
            val rows = remember { about.optJSONArray("qr").let { a -> List(a?.length() ?: 0) { a!!.getString(it) } } }
            QrCode(rows)
            SelectionContainer { Text(donate, style = MaterialTheme.typography.bodySmall, color = faint, textAlign = TextAlign.Center) }
        }

        HorizontalDivider()
        Text(about.str("audit"), style = MaterialTheme.typography.bodyMedium, color = faint, textAlign = TextAlign.Center)
        Text(about.str("license"), style = MaterialTheme.typography.bodySmall, color = faint, textAlign = TextAlign.Center)
    }
}

/** Always dark on white with a quiet edge, whatever the theme: scanners need both. */
@Composable
private fun QrCode(rows: List<String>) {
    if (rows.isEmpty()) return
    Canvas(
        Modifier.size(200.dp).background(Color.White, RoundedCornerShape(8.dp))
            .semantics { contentDescription = "QR code of the donation link" },
    ) {
        val cell = kotlin.math.floor(size.width / (rows.size + 8))
        val edge = (size.width - cell * rows.size) / 2
        rows.forEachIndexed { y, row ->
            row.forEachIndexed { x, c ->
                if (c == '1') drawRect(Color.Black, Offset(edge + x * cell, edge + y * cell), Size(cell, cell))
            }
        }
    }
}
