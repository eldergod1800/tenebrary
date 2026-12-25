package app.pim.mobile

import android.app.Activity
import android.content.Context
import android.view.WindowManager

/** Keeps the app's screen out of screenshots, screen recordings and the
 *  recent-apps view, unless allowed in Settings. Kept on this phone. */
object Privacy {
    private fun prefs(ctx: Context) = ctx.getSharedPreferences("privacy", Context.MODE_PRIVATE)

    fun screenshots(ctx: Context): Boolean = prefs(ctx).getBoolean("screenshots", false)

    fun allowScreenshots(activity: Activity, allow: Boolean) {
        prefs(activity).edit().putBoolean("screenshots", allow).apply()
        apply(activity)
    }

    fun apply(activity: Activity) {
        val flag = WindowManager.LayoutParams.FLAG_SECURE
        if (screenshots(activity)) activity.window.clearFlags(flag) else activity.window.addFlags(flag)
    }
}
