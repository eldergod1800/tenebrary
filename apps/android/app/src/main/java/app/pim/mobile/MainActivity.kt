package app.pim.mobile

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
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Privacy.apply(this)
        enableEdgeToEdge()
        setContent {
            PimTheme {
                val unlocked by Pim.unlocked.collectAsState()
                if (unlocked) MainScreen() else UnlockScreen()
            }
        }
    }
}
