package app.pim.mobile

import android.content.Context
import android.os.SystemClock
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** Locks the vault some time after the app is left. Kept on this phone. */
object AutoLock {
    /** Minutes; [NEVER] leaves it open (until Android ends the app). */
    const val NEVER = -1
    const val DEFAULT = 5
    val choices = listOf(0, 1, 5, 15, 30, 60, NEVER)

    private var job: Job? = null
    private var leftAt = 0L

    /** Set before opening Android's file picker or an attached file: that
     *  leaves the app, and locking right away would lose the choice, or wipe
     *  the file before the other app has read it. */
    @Volatile var picking = false
    private const val PICKING_MINUTES = 2
    private fun limit(ctx: Context): Int =
        minutes(ctx).let { if (picking && it != NEVER) maxOf(it, PICKING_MINUTES) else it }

    fun minutes(ctx: Context): Int = prefs(ctx).getInt("minutes", DEFAULT)
    fun set(ctx: Context, minutes: Int) = prefs(ctx).edit().putInt("minutes", minutes).apply()
    private fun prefs(ctx: Context) = ctx.getSharedPreferences("autolock", Context.MODE_PRIVATE)

    fun label(minutes: Int) = when (minutes) {
        NEVER -> "Never"
        0 -> "Right away"
        1 -> "After 1 minute"
        60 -> "After 1 hour"
        else -> "After $minutes minutes"
    }

    /** The app went to the background. */
    fun left(ctx: Context) {
        if (!Pim.unlocked.value) return
        leftAt = SystemClock.elapsedRealtime()
        val limit = limit(ctx)
        job?.cancel()
        job = Pim.scope.launch {
            Pim.saveDrafts()
            // Send changes first, but don't stay open for a slow network.
            withTimeoutOrNull(if (limit == 0) 5_000 else 60_000) { Pim.syncNow() }
            if (limit == NEVER) return@launch
            delay(leftAt + limit * 60_000L - SystemClock.elapsedRealtime())
            Pim.lock()
        }
    }

    /** Back in front. Android may have paused the app, and the timer with
     *  it, so the time is checked here too. */
    fun back(ctx: Context) {
        job?.cancel()
        job = null
        val limit = limit(ctx)
        picking = false
        if (leftAt > 0 && limit != NEVER && Pim.unlocked.value && SystemClock.elapsedRealtime() - leftAt >= limit * 60_000L) Pim.lock()
        leftAt = 0
    }
}
