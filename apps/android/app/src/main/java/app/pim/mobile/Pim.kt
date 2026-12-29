package app.pim.mobile

import android.content.Context
import coil.imageLoader
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONArray
import org.json.JSONObject
import uniffi.pim_ffi.PimApp
import uniffi.pim_ffi.PimException
import java.io.File

/** The open vault and app-wide state. All vault calls block: use [io]. */
object Pim {
    lateinit var core: PimApp
        private set
    private lateinit var ctx: Context

    /** Bumped after every change; screens reload when it moves. */
    val revision = MutableStateFlow(0)
    val unlocked = MutableStateFlow(false)
    val syncBusy = MutableStateFlow(false)
    /** One-off messages for a snackbar (sync conflicts, "Next: …"). */
    val notices = MutableStateFlow<String?>(null)

    /** The last thing that can be undone from its message. */
    class Undo(val message: String, val back: () -> Unit)
    val undo = MutableStateFlow<Undo?>(null)

    val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var syncJob: Job? = null
    private var loop: Job? = null

    fun init(c: Context) {
        if (::core.isInitialized) return
        ctx = c.applicationContext
        val dir = File(ctx.filesDir, "vault")
        val cache = File(ctx.cacheDir, "pim")
        // A file being added when the app was killed; see Attachments.add.
        File(cache, "in").deleteRecursively()
        core = PimApp(dir.path, cache.path)
        Display.init(ctx)
    }

    /** The vault was just opened (unlock, create or join). */
    fun opened() {
        unlocked.value = true
        revision.value++
        loop?.cancel()
        loop = scope.launch {
            // Sync first, so to-dos finished elsewhere don't come up as
            // missed. Offline or slow: go ahead after 15 s.
            val first = launch { syncNow() }
            withTimeoutOrNull(15_000) { first.join() }
            Reminders.catchUp(ctx)
            while (isActive) {
                delay(5 * 60_000L)
                syncNow()
                Reminders.catchUp(ctx)
            }
        }
        Reminders.unlocked(ctx)
        scope.launch { Reminders.schedule(ctx) }
    }

    /** What open screens still have to save, e.g. a title being typed. */
    val drafts = java.util.concurrent.CopyOnWriteArraySet<suspend () -> Unit>()

    suspend fun saveDrafts() = withContext(Dispatchers.Main) {
        for (save in drafts) runCatching { save() }
    }

    fun lock() {
        loop?.cancel()
        syncJob?.cancel()
        undo.value = null // names an item, and can't be undone any more
        core.lock()
        ctx.imageLoader.memoryCache?.clear() // decrypted pictures
        unlocked.value = false
    }

    /** Call after any change: refresh screens, sync soon, re-plan reminders. */
    fun changed() {
        revision.value++
        syncSoon(4_000)
        scope.launch { Reminders.schedule(ctx) }
    }

    /** Runs a change; `message` then shows with an Undo that runs `back`. */
    fun undoable(message: String, change: () -> Unit, back: () -> Unit) = scope.launch {
        try {
            change()
            changed()
            undo.value = Undo(message, back)
        } catch (e: Exception) {
            notices.value = e.reason()
        }
    }

    fun syncSoon(delayMs: Long) {
        syncJob?.cancel()
        syncJob = scope.launch {
            delay(delayMs)
            syncNow()
        }
    }

    /** One round now, if sync is set up. Errors are kept in sync_info. */
    suspend fun syncNow() {
        if (!unlocked.value || syncBusy.value) return
        val configured = runCatching { core.syncConfigured() }.getOrDefault(false)
        if (!configured) return
        syncBusy.value = true
        try {
            val r = core.syncNow()
            if (r.changed) revision.value++
            // Also without changes: the kept plan notes what was sent.
            Reminders.schedule(ctx)
            Locked.renewIfEnded(ctx)
            if (r.conflicts > 0u) {
                notices.value = if (r.conflicts == 1u) "1 item was changed on two devices: both versions are kept."
                else "${r.conflicts} items were changed on two devices: both versions are kept."
            }
        } catch (_: Exception) {
            // The reason is saved in sync_info and shown in Settings.
        } finally {
            syncBusy.value = false
            revision.value++
        }
    }
}

suspend fun <T> io(block: () -> T): T = withContext(Dispatchers.IO) { block() }

/** The message to show for a failed call. */
fun Throwable.reason(): String = (this as? PimException.Failed)?.reason ?: message ?: "Something went wrong."

fun String.obj(): JSONObject = runCatching { JSONObject(this) }.getOrDefault(JSONObject())
fun String.objects(): List<JSONObject> = runCatching {
    val a = JSONArray(this)
    List(a.length()) { a.getJSONObject(it) }
}.getOrDefault(emptyList())

fun JSONObject.str(key: String): String = if (isNull(key)) "" else optString(key, "")
