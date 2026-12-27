package app.pim.mobile.ui

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextDecoration
import app.pim.mobile.Attachments
import app.pim.mobile.Pim
import app.pim.mobile.str
import org.json.JSONArray
import org.json.JSONObject

/** Opens other items; the main screen has it. `edit`: in the editor, whatever it is. */
class Opener(val edit: (String) -> Unit, val item: (String) -> Unit)

val LocalOpener = compositionLocalOf { Opener({}, {}) }

/** A formatted stretch of a line, only for showing it: the core keeps the
 *  real formatting when the text is saved. */
data class Look(
    val start: Int, val end: Int, val link: String = "",
    val bold: Boolean = false, val italic: Boolean = false, val underline: Boolean = false, val strike: Boolean = false, val code: Boolean = false,
)

fun looks(a: JSONArray?): List<Look> = if (a == null) emptyList() else List(a.length()) {
    val j: JSONObject = a.getJSONObject(it)
    Look(j.optInt("start"), j.optInt("end"), j.str("link"), j.optBoolean("bold"), j.optBoolean("italic"), j.optBoolean("underline"), j.optBoolean("strike"), j.optBoolean("code"))
}

/** The same stretches after `old` was edited into `new`. */
fun List<Look>.moved(old: String, new: String): List<Look> {
    if (isEmpty() || old == new) return this
    val s = old.commonPrefixWith(new).length
    val tail = old.substring(s).commonSuffixWith(new.substring(s)).length
    val was = old.length - tail // old[s, was) became new[s, now)
    val now = new.length - tail
    return mapNotNull { l ->
        val start = when { l.start >= was && l.start >= s && !(l.start == s && was > s) -> l.start + now - was; l.start <= s -> l.start; else -> now }
        val end = when {
            l.end == s && was == s && l.link.isNotEmpty() -> l.end // typed right after a link: not part of it
            l.end >= was -> l.end + now - was
            l.end <= s -> l.end
            else -> now
        }
        if (start < end) l.copy(start = start, end = end) else null
    }
}

/** From `at` on, for the second half of a split line. */
fun List<Look>.from(at: Int): List<Look> = mapNotNull { if (it.end <= at) null else it.copy(start = (it.start - at).coerceAtLeast(0), end = it.end - at) }

private val address = Regex("""https?://[^\s<>"]+[^\s<>".,;:!?)\]']""")

/** The link the cursor is in: where it goes and its text. */
fun linkAt(text: String, looks: List<Look>, at: Int): Pair<String, String>? {
    looks.firstOrNull { it.link.isNotEmpty() && at in it.start..it.end && it.end <= text.length }?.let { return it.link to text.substring(it.start, it.end) }
    return address.findAll(text).firstOrNull { at in it.range.first..it.range.last + 1 }?.let { it.value to it.value }
}

/** Shows a line's formatting while it stays plain text to edit. */
class LineLook(private val looks: List<Look>, private val link: Color) : VisualTransformation {
    override fun filter(text: AnnotatedString): TransformedText {
        val n = text.length
        val shown = buildAnnotatedString {
            append(text.text)
            for (l in looks) {
                val lines = listOfNotNull(TextDecoration.Underline.takeIf { l.underline || l.link.isNotEmpty() }, TextDecoration.LineThrough.takeIf { l.strike })
                val style = SpanStyle(
                    color = if (l.link.isNotEmpty()) link else Color.Unspecified,
                    fontWeight = if (l.bold) FontWeight.Bold else null,
                    fontStyle = if (l.italic) FontStyle.Italic else null,
                    fontFamily = if (l.code) FontFamily.Monospace else null,
                    textDecoration = if (lines.isEmpty()) null else TextDecoration.combine(lines),
                )
                if (l.start < l.end.coerceAtMost(n)) addStyle(style, l.start, l.end.coerceAtMost(n))
            }
            for (m in address.findAll(text.text)) addStyle(SpanStyle(color = link, textDecoration = TextDecoration.Underline), m.range.first, m.range.last + 1)
        }
        return TransformedText(shown, OffsetMapping.Identity)
    }
    override fun equals(other: Any?) = other is LineLook && other.looks == looks && other.link == link
    override fun hashCode() = looks.hashCode()
}

private const val ITEM = "pim://"
private const val FILE = "pim-blob:"

/** What a link is called on the button that opens it. */
fun linkLabel(link: String, text: String): String = if (link.startsWith(ITEM) || link.startsWith(FILE)) text else link.removePrefix("https://").removePrefix("http://").removePrefix("mailto:").removePrefix("tel:")

/** Opens a link from a note: an item, an attached file, or a web, mail or
 *  phone address. Nothing else: a link could name any app on the phone. */
suspend fun openLink(ctx: Context, opener: Opener, link: String, text: String) {
    if (link.startsWith(ITEM)) return opener.item(link.substringAfterLast('/'))
    if (link.startsWith(FILE)) return Attachments.open(ctx, link.removePrefix(FILE), text)
    val uri = Uri.parse(link.trim())
    val action = when (uri.scheme?.lowercase()) {
        "http", "https" -> Intent.ACTION_VIEW
        "mailto" -> Intent.ACTION_SENDTO
        "tel" -> Intent.ACTION_DIAL
        else -> null
    }
    try {
        if (action == null) Pim.notices.value = "This kind of link can't be opened here." else ctx.startActivity(Intent(action, uri))
    } catch (e: ActivityNotFoundException) {
        Pim.notices.value = "No app on this phone opens that link."
    }
}
