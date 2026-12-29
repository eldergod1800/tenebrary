package app.pim.mobile

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import org.json.JSONObject
import java.io.File
import java.util.UUID

/** Files attached to notes: in from other apps, and out to them. */
object Attachments {
    /** Reads no more than this; the core refuses anything over its limit. */
    private const val READ_LIMIT = 51L * 1024 * 1024

    fun mime(name: String): String =
        MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase()) ?: "application/octet-stream"

    /** Stores what the user picked, encrypted: {blob, name, size}. Blocks. */
    fun add(ctx: Context, uri: Uri): JSONObject {
        val name = ctx.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { if (it.moveToFirst()) it.getString(0) else null } ?: "File"
        val copy = File(File(ctx.cacheDir, "pim/in").apply { mkdirs() }, UUID.randomUUID().toString())
        try {
            val from = ctx.contentResolver.openInputStream(uri) ?: error("Couldn't read that file.")
            from.use { i ->
                copy.outputStream().use { o ->
                    val buf = ByteArray(1 shl 16)
                    var total = 0L
                    while (total < READ_LIMIT) {
                        val n = i.read(buf)
                        if (n < 0) break
                        o.write(buf, 0, n)
                        total += n
                    }
                }
            }
            return JSONObject(Pim.core.addFile(copy.path, name))
        } finally {
            copy.delete()
        }
    }

    /** Shows it in another app. */
    suspend fun open(ctx: Context, blob: String, name: String) {
        try {
            val path = io { Pim.core.openFile(blob, name) }
            val uri = FileProvider.getUriForFile(ctx, "${ctx.packageName}.files", File(path))
            AutoLock.picking = true
            ctx.startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(uri, mime(File(path).name)).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
        } catch (_: ActivityNotFoundException) {
            AutoLock.picking = false
            Pim.notices.value = "No app on this phone opens this kind of file. You can save a copy instead."
        } catch (e: Exception) {
            Pim.notices.value = e.reason()
        }
    }

    /** Writes a readable copy to the place the user chose. */
    suspend fun save(ctx: Context, blob: String, name: String, to: Uri) {
        try {
            io {
                val copy = File(Pim.core.fileCopy(blob, name))
                try {
                    val out = ctx.contentResolver.openOutputStream(to, "wt") ?: error("Couldn't write there.")
                    out.use { o -> copy.inputStream().use { it.copyTo(o) } }
                } finally {
                    copy.delete()
                }
            }
            Pim.notices.value = "Saved a copy of $name."
        } catch (e: Exception) {
            Pim.notices.value = e.reason()
        }
    }
}
