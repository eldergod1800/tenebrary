package app.pim.mobile

import android.content.Context
import android.content.res.Configuration
import android.text.format.DateFormat
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.time.LocalTime
import java.time.format.DateTimeFormatter
import java.util.Locale

/** How big the text is and how times look. Kept on this phone. */
object Display {
    val sizes = listOf(0.9f to "Small", 1f to "Normal", 1.15f to "Large", 1.3f to "Larger", 1.5f to "Largest")

    /** 21:15 instead of 9:15 PM; what the phone uses until it's chosen here. */
    var clock24 by mutableStateOf(false)
        private set

    private fun prefs(ctx: Context) = ctx.getSharedPreferences("display", Context.MODE_PRIVATE)

    fun init(ctx: Context) {
        clock24 = prefs(ctx).getBoolean("clock24", DateFormat.is24HourFormat(ctx))
        Pim.core.setDisplay(clock24, 0u)
    }

    fun setClock24(ctx: Context, on: Boolean) {
        prefs(ctx).edit().putBoolean("clock24", on).apply()
        clock24 = on
        Pim.core.setDisplay(on, 0u)
        Pim.changed() // the texts with times in them, reminders too
    }

    fun textScale(ctx: Context): Float = prefs(ctx).getFloat("textScale", 1f).coerceIn(0.8f, 1.6f)
    fun setTextScale(ctx: Context, scale: Float) = prefs(ctx).edit().putFloat("textScale", scale).apply()

    /** On top of the phone's own text size. */
    fun config(base: Context) = Configuration().apply { fontScale = base.resources.configuration.fontScale * textScale(base) }

    /** "21:15" the way it's shown. Anything else stays as it is. */
    fun time(t: String): String = runCatching { time(LocalTime.parse(t)) }.getOrDefault(t)
    fun time(t: LocalTime): String = t.format(DateTimeFormatter.ofPattern(if (clock24) "HH:mm" else "h:mm a", Locale.US))
}
