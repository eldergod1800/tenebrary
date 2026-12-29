package app.pim.mobile

import android.Manifest
import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import org.json.JSONObject
import java.security.MessageDigest

/**
 * Reminders are planned while the vault is open: the next ones (up to [MAX]
 * within [DAYS] days) become alarms carrying their own text, so they still
 * go off after the vault locks. No reminder text is written to disk.
 *
 * With "Reminders while locked" on ([Locked]) the plan is kept on the phone,
 * sealed, and alarms are planned from it while locked, too. Without it,
 * alarms don't survive a restart and can't be planned while locked, so:
 * after a restart a notice asks to unlock, a day before the first reminder
 * that isn't planned yet another one does, and what was missed is shown
 * after the next unlock. For that the app's private preferences keep when
 * alarms went off, with a hash of which one, and whether any are planned.
 */
object Reminders {
    private const val CHANNEL = "reminders"
    private const val MAX = 100
    private const val DAYS = 14L
    private const val MINUTE = 60_000L
    private const val HOUR = 60 * MINUTE
    /** An alarm may be this late before it counts as missed. */
    private const val GRACE = 2 * MINUTE
    /** Alarm slot of the "open me" warning (reminders use 0 until MAX). */
    private const val REFRESH_SLOT = MAX

    const val ID_LOCKED = 1
    private const val ID_REFRESH = 2
    private const val ID_MISSED = 3

    private fun prefs(ctx: Context): SharedPreferences = ctx.getSharedPreferences("reminders", Context.MODE_PRIVATE)

    fun createChannel(ctx: Context) {
        val ch = NotificationChannel(CHANNEL, "Reminders", NotificationManager.IMPORTANCE_HIGH)
        ch.description = "To-do, habit and date reminders"
        ctx.getSystemService(NotificationManager::class.java).createNotificationChannel(ch)
    }

    /** Which reminder at which time, without saying either's text. By the
     *  local time, so it's the same one after changing time zones. */
    private fun mark(r: JSONObject): String {
        val h = MessageDigest.getInstance("SHA-256").digest("${r.str("id")}@${r.str("wall")}".toByteArray())
        return "${r.optLong("at")}:" + h.take(8).joinToString("") { "%02x".format(it) }
    }

    @Synchronized
    private fun shown(ctx: Context): Set<String> = prefs(ctx).getStringSet("shown", emptySet())!!.toSet()

    private fun Set<String>.has(mark: String) = mark.substringAfter(':').let { m -> any { it.substringAfter(':') == m } }

    /** Records that a reminder was shown; false if it already was. */
    @Synchronized
    fun markShown(ctx: Context, mark: String): Boolean {
        val old = shown(ctx)
        if (old.has(mark)) return false
        prefs(ctx).edit().putStringSet("shown", old + mark).commit()
        return true
    }

    /** Plans the alarms from the open vault. */
    @Synchronized
    fun schedule(ctx: Context) {
        val now = System.currentTimeMillis()
        // Read everything first: if the vault locks meanwhile, the alarms
        // already set must stay.
        val own = if (Locked.enabled(ctx)) runCatching { Locked.own(ctx, Pim.core.plan()) }.getOrDefault("") else ""
        val plan = own.ifEmpty { runCatching { Pim.core.upcomingReminders(now - GRACE, DAYS, MAX.toUInt()) }.getOrDefault("") }
        if (plan.isEmpty()) return
        val o = plan.obj()
        // The kept plan couldn't be read: hidden titles stay hidden.
        if (own.isEmpty() && Locked.hidesTitles(ctx)) o.optJSONArray("items")?.let { a ->
            for (i in 0 until a.length()) a.getJSONObject(i).put("title", "Reminder").put("body", "Open Tenebrary to see it.")
        }
        setAlarms(ctx, o, now)
    }

    /** Plans the alarms from the kept plan, vault locked, and shows what
     *  fell due since the last look (it may have arrived late). */
    @Synchronized
    fun scheduleLocked(ctx: Context) {
        if (Pim.unlocked.value) return
        val plan = Locked.kept(ctx)
        if (plan.isEmpty()) return
        val now = System.currentTimeMillis()
        val o = plan.obj()
        val since = prefs(ctx).getLong("checked", now)
        for (r in o.optJSONArray("items")?.toString().orEmpty().objects()) {
            if (r.optLong("at") in (since + 1)..(now - GRACE) && markShown(ctx, mark(r)))
                show(ctx, idFor(r.str("id")), r.str("title"), "Missed reminder · ${r.str("body")}")
        }
        setAlarms(ctx, o, now)
    }

    private fun setAlarms(ctx: Context, o: JSONObject, now: Long) {
        val done = shown(ctx)
        // From a little back, so one that is due right now isn't lost
        // between the old plan and the new.
        val items = o.optJSONArray("items")?.toString().orEmpty().objects()
            .filter { it.optLong("at") > now - GRACE && !done.has(mark(it)) }.take(MAX)
        val next = o.optLong("next", 0)

        val am = ctx.getSystemService(AlarmManager::class.java)
        for (i in 0..REFRESH_SLOT) existing(ctx, i)?.let { am.cancel(it) }
        items.forEachIndexed { n, r ->
            val intent = Intent(ctx, ReminderReceiver::class.java)
                .putExtra("title", r.str("title"))
                .putExtra("body", r.str("body"))
                .putExtra("mark", mark(r))
                .putExtra("notification", idFor(r.str("id")))
            set(ctx, am, r.optLong("at"), n, intent)
        }
        if (next > now) {
            // A day before the first one left out, or halfway if that's sooner.
            val at = maxOf(next - 24 * HOUR, now + (next - now) / 2)
            set(ctx, am, at, REFRESH_SLOT, Intent(ctx, ReminderReceiver::class.java).putExtra("refresh", true))
        }
        prefs(ctx).edit().putBoolean("planned", items.isNotEmpty() || next > 0).putLong("checked", now - GRACE).apply()
    }

    private fun set(ctx: Context, am: AlarmManager, at: Long, slot: Int, intent: Intent) {
        val pi = PendingIntent.getBroadcast(ctx, slot, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        if (Build.VERSION.SDK_INT < 31 || am.canScheduleExactAlarms()) {
            am.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi)
        } else {
            am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi) // may come a few minutes late
        }
    }

    private fun existing(ctx: Context, slot: Int): PendingIntent? =
        PendingIntent.getBroadcast(ctx, slot, Intent(ctx, ReminderReceiver::class.java), PendingIntent.FLAG_NO_CREATE or PendingIntent.FLAG_IMMUTABLE)

    /**
     * Shows reminders that fell due without their alarm (phone off or
     * restarted, or the to-do arrived by sync later). Needs the vault open.
     */
    @Synchronized
    fun catchUp(ctx: Context) {
        if (!Pim.unlocked.value) return
        val now = System.currentTimeMillis()
        val until = now - GRACE
        val seen = Pim.core.remindersSeen()
        if (seen in 1..until) {
            val done = shown(ctx)
            val hide = Locked.hidesTitles(ctx)
            // the latest one per to-do or habit
            val missed = LinkedHashMap<String, JSONObject>()
            for (r in Pim.core.dueReminders(seen, until).objects()) {
                if (done.has(mark(r))) continue
                missed.remove(r.str("id"))
                missed[r.str("id")] = r
            }
            if (missed.size > 3) {
                val names = if (hide) emptyList() else missed.values.map { it.str("title") }.reversed()
                val lines = names.take(5) + if (names.size > 5) listOf("and ${names.size - 5} more") else emptyList()
                show(ctx, ID_MISSED, "${missed.size} missed reminders", if (hide) "Open Tenebrary to see them." else lines.joinToString("\n"))
            } else {
                missed.values.forEach {
                    if (hide) show(ctx, idFor(it.str("id")), "Missed reminder", "Open Tenebrary to see it.")
                    else show(ctx, idFor(it.str("id")), it.str("title"), "Missed reminder · ${it.str("body")}")
                }
            }
        }
        // The vault may have locked meanwhile; then this is a no-op and the
        // next unlock looks at the same stretch again.
        if (seen != until) Pim.core.setRemindersSeen(until)
        val keep = shown(ctx).filter { (it.substringBefore(':').toLongOrNull() ?: 0) > until }.toSet()
        prefs(ctx).edit().putStringSet("shown", keep).apply()
    }

    /** The vault is open: take back the notices that asked for it. */
    fun unlocked(ctx: Context) {
        NotificationManagerCompat.from(ctx).run { cancel(ID_LOCKED); cancel(ID_REFRESH) }
    }

    /** After a restart the alarms are gone. Silent if there were none. */
    fun afterRestart(ctx: Context) {
        if (!Pim.unlocked.value && Locked.enabled(ctx) && Locked.kept(ctx).isNotEmpty()) {
            scheduleLocked(ctx)
            return Locked.checkIn(ctx, Locked.SOON)
        }
        if (Pim.unlocked.value || !prefs(ctx).getBoolean("planned", false)) return
        show(ctx, ID_LOCKED, "Tenebrary is locked", "Your phone restarted. Unlock Tenebrary to get your reminders.")
    }

    fun askToRefresh(ctx: Context) {
        if (Pim.unlocked.value) return // open right now: it plans again by itself
        show(ctx, ID_REFRESH, "Open Tenebrary to keep your reminders coming", "The ones planned on this phone are about to run out.")
    }

    /** One notification per to-do or habit (a newer reminder replaces the
     *  older one), clear of the fixed ids above. */
    private fun idFor(item: String): Int = item.hashCode() or 0x4000_0000

    fun show(ctx: Context, id: Int, title: String, body: String) {
        if (ContextCompat.checkSelfPermission(ctx, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
        val open = PendingIntent.getActivity(
            ctx, 0, Intent(ctx, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val note = NotificationCompat.Builder(ctx, CHANNEL)
            .setSmallIcon(R.drawable.ic_notify)
            .setContentTitle(title.ifBlank { "Reminder" })
            .setContentText(body.replace("\n", ", "))
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setContentIntent(open)
            .setAutoCancel(true)
            .setCategory(NotificationCompat.CATEGORY_REMINDER)
            // For phones set to hide sensitive content on the lock screen.
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setPublicVersion(
                NotificationCompat.Builder(ctx, CHANNEL)
                    .setSmallIcon(R.drawable.ic_notify)
                    .setContentTitle("Reminder")
                    .setCategory(NotificationCompat.CATEGORY_REMINDER)
                    .build(),
            )
            .build()
        NotificationManagerCompat.from(ctx).notify(id, note)
    }
}

class ReminderReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        if (intent.getBooleanExtra("refresh", false)) return Reminders.askToRefresh(ctx)
        val mark = intent.getStringExtra("mark") ?: return
        if (Reminders.markShown(ctx, mark))
            Reminders.show(ctx, intent.getIntExtra("notification", 0), intent.getStringExtra("title") ?: "", intent.getStringExtra("body") ?: "")
    }
}

class RestartReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        when (intent.action) {
            Intent.ACTION_BOOT_COMPLETED -> Reminders.afterRestart(ctx)
            // "9:00" is another moment now.
            Intent.ACTION_TIMEZONE_CHANGED -> {
                Reminders.scheduleLocked(ctx)
                Locked.checkIn(ctx, Locked.SOON)
            }
        }
    }
}
