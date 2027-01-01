package app.pim.mobile

import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.widget.Toast
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.core.content.IntentCompat
import androidx.fragment.app.FragmentActivity
import app.pim.mobile.ui.PimTheme
import app.pim.mobile.ui.ShareScreen
import app.pim.mobile.ui.UnlockScreen

/** What another app shared. It may be any app, so nothing here is trusted. */
class Shared(val title: String, val text: String, val files: List<Uri>) {
    val empty get() = title.isBlank() && text.isBlank() && files.isEmpty()

    companion object {
        const val MAX_FILES = 20

        fun from(ctx: Context, i: Intent): Shared {
            val text = i.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString().orEmpty().trim()
            val title = (i.getCharSequenceExtra(Intent.EXTRA_SUBJECT) ?: i.getCharSequenceExtra(Intent.EXTRA_TITLE))?.toString().orEmpty().trim()
            val files = when (i.action) {
                Intent.ACTION_SEND -> listOfNotNull(IntentCompat.getParcelableExtra(i, Intent.EXTRA_STREAM, Uri::class.java))
                Intent.ACTION_SEND_MULTIPLE -> IntentCompat.getParcelableArrayListExtra(i, Intent.EXTRA_STREAM, Uri::class.java).orEmpty()
                else -> emptyList()
            }
            // Only what the other app itself can hand out: a path, or an
            // address of this app's own files, would be read as this app.
            val theirs = files.filter { it.scheme == ContentResolver.SCHEME_CONTENT && it.authority?.substringAfterLast('@')?.startsWith(ctx.packageName) == false }
            return Shared(if (title == text) "" else title, text, theirs)
        }
    }
}

/** "Share" in another app: unlock if needed, look at it, save it. Until it
 *  is saved it is only in memory. */
class ShareActivity : FragmentActivity() {
    override fun attachBaseContext(base: Context) {
        super.attachBaseContext(base)
        applyOverrideConfiguration(Display.config(base))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val shared = runCatching { Shared.from(this, intent) }.getOrNull()
        if (shared == null || shared.empty) {
            Toast.makeText(this, "There was nothing in that to save.", Toast.LENGTH_LONG).show()
            return finish()
        }
        if (shared.files.size > Shared.MAX_FILES) {
            Toast.makeText(this, "Share at most ${Shared.MAX_FILES} files at a time.", Toast.LENGTH_LONG).show()
            return finish()
        }
        Privacy.apply(this)
        enableEdgeToEdge()
        setContent {
            PimTheme {
                val unlocked by Pim.unlocked.collectAsState()
                if (unlocked) ShareScreen(shared, ::finish) else UnlockScreen()
            }
        }
    }
}
