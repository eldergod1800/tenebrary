package app.pim.mobile

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import app.pim.mobile.ui.MainScreen
import app.pim.mobile.ui.PimTheme
import app.pim.mobile.ui.UnlockScreen

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            PimTheme {
                val unlocked by Pim.unlocked.collectAsState()
                if (unlocked) MainScreen() else UnlockScreen()
            }
        }
    }
}
