package app.pim.mobile

import android.app.Application
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Opens the core; syncs when the app goes to the background and locks
 *  the vault after [LOCK_AFTER_MS] there. */
class PimApplication : Application() {
    private var lockJob: Job? = null

    override fun onCreate() {
        super.onCreate()
        Pim.init(this)
        Reminders.createChannel(this)
        ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onStart(owner: LifecycleOwner) {
                lockJob?.cancel()
                if (Pim.unlocked.value) Pim.syncSoon(500)
            }

            override fun onStop(owner: LifecycleOwner) {
                if (!Pim.unlocked.value) return
                lockJob = Pim.scope.launch {
                    Pim.syncNow()
                    delay(LOCK_AFTER_MS)
                    Pim.lock()
                }
            }
        })
    }

    companion object {
        const val LOCK_AFTER_MS = 5 * 60_000L
    }
}
