package app.pim.mobile

import android.app.AlarmManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.SystemClock
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import uniffi.pim_ffi.PlanFetch
import uniffi.pim_ffi.planFetch
import uniffi.pim_ffi.planRead
import uniffi.pim_ffi.planRelease
import java.io.File
import java.security.KeyStore
import java.util.TimeZone
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * "Reminders while locked" (off unless switched on). Other devices leave a
 * sealed plan of the next reminders on the sync server. This phone keeps an
 * access for it: keys that open that plan and nothing else (without the key
 * to the titles if they're hidden) and a server token that fetches it and
 * nothing else. The access is encrypted with a key in the Android Keystore;
 * the vault itself stays locked.
 */
object Locked {
    private const val KEY = "pim-locked-reminders"
    private const val IV = "iv"
    private const val CT = "ct"
    private const val HIDE = "hide"
    private const val ENDED = "ended"
    /** Every so often; Android may stretch it while the phone lies still. */
    private const val EVERY = 15 * 60_000L
    const val SOON = 60_000L
    private const val TRANSFORM = "AES/GCM/NoPadding"

    private fun prefs(ctx: Context) = ctx.getSharedPreferences("locked-reminders", Context.MODE_PRIVATE)
    private fun file(ctx: Context) = File(ctx.filesDir, "reminders.plan")
    private fun keyStore() = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

    fun enabled(ctx: Context): Boolean = prefs(ctx).contains(CT)
    fun hidesTitles(ctx: Context): Boolean = enabled(ctx) && prefs(ctx).getBoolean(HIDE, false)

    private fun access(ctx: Context): String? = runCatching {
        val p = prefs(ctx)
        val key = keyStore().getKey(KEY, null) as SecretKey
        val c = Cipher.getInstance(TRANSFORM)
        c.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, Base64.decode(p.getString(IV, null), Base64.NO_WRAP)))
        String(c.doFinal(Base64.decode(p.getString(CT, null), Base64.NO_WRAP)), Charsets.UTF_8)
    }.getOrNull()

    /** Turns it on, or changes [hide]. Needs the vault open and the server
     *  reachable; throws with a message for the user. Blocking. */
    fun enable(ctx: Context, hide: Boolean) {
        val new = Pim.core.planAccess(!hide)
        val old = access(ctx)
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        gen.init(
            KeyGenParameterSpec.Builder(KEY, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        val c = Cipher.getInstance(TRANSFORM).apply { init(Cipher.ENCRYPT_MODE, gen.generateKey()) }
        val ct = c.doFinal(new.toByteArray(Charsets.UTF_8))
        prefs(ctx).edit()
            .putString(IV, Base64.encodeToString(c.iv, Base64.NO_WRAP))
            .putString(CT, Base64.encodeToString(ct, Base64.NO_WRAP))
            .putBoolean(HIDE, hide)
            .remove(ENDED)
            .commit()
        old?.let { planRelease(it) }
        checkIn(ctx, EVERY)
        Reminders.schedule(ctx)
    }

    /** Turns it off: the keys and the plan leave this phone. Blocking. */
    fun disable(ctx: Context) {
        val old = access(ctx)
        prefs(ctx).edit().clear().commit()
        runCatching { keyStore().deleteEntry(KEY) }
        ctx.getSystemService(AlarmManager::class.java).cancel(alarm(ctx))
        file(ctx).delete()
        Reminders.schedule(ctx)
        // Best effort, and nobody should wait for it: unused, it runs out.
        old?.let { Pim.scope.launch { planRelease(it) } }
    }

    /** The server ended the access (signed out there): get a new one now
     *  that the vault is open. */
    fun renewIfEnded(ctx: Context) {
        if (enabled(ctx) && (prefs(ctx).getBoolean(ENDED, false) || access(ctx) == null)) runCatching { enable(ctx, hidesTitles(ctx)) }
    }

    /** After signing in again: a new password ended the old access as well.
     *  If this fails, the next unlock tries again. Blocking. */
    fun renew(ctx: Context) {
        if (!enabled(ctx)) return
        prefs(ctx).edit().putBoolean(ENDED, true).commit()
        renewIfEnded(ctx)
    }

    /** What the plan says for the time zone the phone is in now, or "". */
    private fun read(ctx: Context, plan: ByteArray): String =
        access(ctx)?.let { planRead(it, plan, TimeZone.getDefault().id) } ?: ""

    /** Keeps this phone's own plan (vault open) and reads it back, so what
     *  is hidden while locked is hidden in alarms set now, too. */
    @Synchronized
    fun own(ctx: Context, plan: ByteArray): String {
        if (plan.isEmpty()) return ""
        file(ctx).writeBytes(plan)
        checkIn(ctx) // also starts it again after a force stop
        return read(ctx, plan)
    }

    /** The plan kept on this phone, or "". */
    @Synchronized
    fun kept(ctx: Context): String = file(ctx).takeIf { it.exists() }?.let { read(ctx, it.readBytes()) } ?: ""

    @Synchronized
    private fun swap(ctx: Context, old: ByteArray, new: ByteArray) {
        // The vault may have been open meanwhile and left a newer one.
        val now = file(ctx).takeIf { it.exists() }?.readBytes() ?: ByteArray(0)
        if (enabled(ctx) && now.contentEquals(old)) file(ctx).writeBytes(new)
    }

    private fun alarm(ctx: Context) =
        PendingIntent.getBroadcast(ctx, 0, Intent(ctx, PlanReceiver::class.java), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)

    /** The next look at the server. An alarm, not a periodic job: Android
     *  holds those back to run many at once, half an hour or more. */
    fun checkIn(ctx: Context, ms: Long = EVERY) {
        if (!enabled(ctx)) return
        ctx.getSystemService(AlarmManager::class.java)
            .setAndAllowWhileIdle(AlarmManager.ELAPSED_REALTIME_WAKEUP, SystemClock.elapsedRealtime() + ms, alarm(ctx))
    }

    /** One look at the server while locked. Blocking. */
    fun check(ctx: Context) {
        if (Pim.unlocked.value) return // open: normal sync does it
        val access = access(ctx) ?: return
        val current = file(ctx).takeIf { it.exists() }?.readBytes() ?: ByteArray(0)
        when (val r = planFetch(access, current)) {
            is PlanFetch.New -> swap(ctx, current, r.plan)
            is PlanFetch.Ended -> prefs(ctx).edit().putBoolean(ENDED, true).apply()
            else -> {}
        }
        Reminders.scheduleLocked(ctx)
    }
}

/** The alarm. It only starts the job: fetching right here failed in deep
 *  sleep (Android 15; a loopback server hides that, so test without one). */
class PlanReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        Locked.checkIn(ctx) // first, so a failure can't end the chain
        PlanJob.start(ctx)
    }
}

/** One look at the server, with network. Expedited: not held back. */
class PlanJob : JobService() {
    private var look: Job? = null

    override fun onStartJob(params: JobParameters): Boolean {
        look = Pim.scope.launch {
            runCatching { Locked.check(applicationContext) }
            jobFinished(params, false)
        }
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean {
        look?.cancel()
        return false // the next alarm tries again
    }

    companion object {
        private const val ID = 1

        fun start(ctx: Context) {
            if (Pim.unlocked.value || !Locked.enabled(ctx)) return
            val js = ctx.getSystemService(JobScheduler::class.java)
            fun job(now: Boolean) = JobInfo.Builder(ID, ComponentName(ctx, PlanJob::class.java))
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                .apply { if (now && Build.VERSION.SDK_INT >= 31) setExpedited(true) }
                .build()
            // Android limits expedited time per day; an ordinary job then.
            if (js.schedule(job(true)) != JobScheduler.RESULT_SUCCESS) js.schedule(job(false))
        }
    }
}
