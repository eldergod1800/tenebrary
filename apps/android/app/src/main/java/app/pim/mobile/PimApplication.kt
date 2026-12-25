package app.pim.mobile

import android.app.Application
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner

/** Opens the core; syncs when the app goes to the background and locks
 *  the vault after a while there ([AutoLock]). */
class PimApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        Pim.init(this)
        Reminders.createChannel(this)
        ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onStart(owner: LifecycleOwner) {
                AutoLock.back(this@PimApplication)
                if (Pim.unlocked.value) Pim.syncSoon(500)
            }

            override fun onStop(owner: LifecycleOwner) = AutoLock.left(this@PimApplication)
        })
    }
}
