package app.pim.mobile

import android.Manifest
import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat

/**
 * Reminders are planned while the vault is open: the next ones (up to
 * [MAX] within two days) become alarms carrying their own text, so they
 * still go off after the vault locks. Nothing is written to disk; alarms
 * are lost on reboot until pim is opened again.
 */
object Reminders {
    private const val CHANNEL = "reminders"
    private const val MAX = 20

    fun createChannel(ctx: Context) {
        val ch = NotificationChannel(CHANNEL, "Reminders", NotificationManager.IMPORTANCE_HIGH)
        ch.description = "To-do and habit reminders"
        ctx.getSystemService(NotificationManager::class.java).createNotificationChannel(ch)
    }

    fun schedule(ctx: Context) {
        if (!Pim.unlocked.value) return
        val am = ctx.getSystemService(AlarmManager::class.java)
        for (i in 0 until MAX) am.cancel(pending(ctx, i, null))
        val now = System.currentTimeMillis()
        val until = now + 48 * 3600_000L
        var after = now
        var n = 0
        while (n < MAX) {
            val at = runCatching { Pim.core.nextReminderMs(after) }.getOrDefault(0L)
            if (at <= 0L || at > until) break
            for (r in Pim.core.dueReminders(at - 1, at).objects()) {
                if (n >= MAX) break
                val intent = Intent(ctx, ReminderReceiver::class.java)
                    .putExtra("title", r.str("title"))
                    .putExtra("body", r.str("body"))
                    .putExtra("n", n)
                val pi = pending(ctx, n, intent)
                if (Build.VERSION.SDK_INT < 31 || am.canScheduleExactAlarms()) {
                    am.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi)
                } else {
                    am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi) // may come a few minutes late
                }
                n++
            }
            after = at
        }
    }

    private fun pending(ctx: Context, n: Int, intent: Intent?): PendingIntent =
        PendingIntent.getBroadcast(
            ctx, n, intent ?: Intent(ctx, ReminderReceiver::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

    fun show(ctx: Context, n: Int, title: String, body: String) {
        if (ContextCompat.checkSelfPermission(ctx, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
        val open = PendingIntent.getActivity(
            ctx, 0, Intent(ctx, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val note = NotificationCompat.Builder(ctx, CHANNEL)
            .setSmallIcon(R.drawable.ic_launcher)
            .setContentTitle(title.ifBlank { "Reminder" })
            .setContentText(body)
            .setContentIntent(open)
            .setAutoCancel(true)
            .setCategory(NotificationCompat.CATEGORY_REMINDER)
            .build()
        NotificationManagerCompat.from(ctx).notify(1000 + n, note)
    }
}

class ReminderReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        Reminders.show(ctx, intent.getIntExtra("n", 0), intent.getStringExtra("title") ?: "", intent.getStringExtra("body") ?: "")
    }
}
