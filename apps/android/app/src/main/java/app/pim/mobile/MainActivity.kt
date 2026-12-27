package app.pim.mobile

import android.app.Activity
import android.app.ActivityOptions
import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.fragment.app.FragmentActivity
import app.pim.mobile.ui.MainScreen
import app.pim.mobile.ui.PimTheme
import app.pim.mobile.ui.UnlockScreen

/** A FragmentActivity because BiometricPrompt needs one. */
class MainActivity : FragmentActivity() {
    override fun attachBaseContext(base: Context) {
        super.attachBaseContext(base)
        applyOverrideConfiguration(Display.config(base))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Privacy.apply(this)
        enableEdgeToEdge()
        setContent {
            PimTheme {
                val unlocked by Pim.unlocked.collectAsState()
                if (unlocked) MainScreen(startInSettings = savedInstanceState == null && intent.getBooleanExtra(SETTINGS, false)) else UnlockScreen()
            }
        }
    }

    companion object {
        private const val SETTINGS = "settings"

        /** Settings again, in a new window: for the text size, which windows
         *  on top take from the activity. (recreate() keeps the old window,
         *  and then the bars at the top and bottom turn black.) */
        fun reopen(activity: Activity) {
            val again = Intent(activity, MainActivity::class.java).putExtra(SETTINGS, true)
            activity.finish()
            activity.startActivity(again, ActivityOptions.makeCustomAnimation(activity, 0, 0).toBundle())
        }
    }
}
