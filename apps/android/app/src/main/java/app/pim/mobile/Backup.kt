package app.pim.mobile

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import java.io.File
import java.io.InputStream
import java.security.MessageDigest
import java.util.UUID

/** Everything in one encrypted file, kept wherever the user wants. All calls block: use [io]. */
object Backup {
    /** As in the core (MIN_EXPORT_PASSWORD). */
    const val MIN_PASSWORD = 12

    private fun prefs(ctx: Context) = ctx.getSharedPreferences("backup", Context.MODE_PRIVATE)

    /** When this phone last saved one; 0: never. */
    fun last(ctx: Context): Long = prefs(ctx).getLong("last", 0)

    /** A private place for the file on its way; wiped on lock and at the next start. */
    private fun temp(ctx: Context) = File(File(ctx.cacheDir, "pim/in").apply { mkdirs() }, UUID.randomUUID().toString())

    /** Makes the backup and writes it to `to`, then reads it back: a backup
     *  that didn't arrive whole is worse than none. Returns what's in it. */
    fun save(ctx: Context, to: Uri, password: String): String {
        val file = temp(ctx)
        try {
            val what = Pim.core.backUp(file.path, password)
            val out = ctx.contentResolver.openOutputStream(to, "wt") ?: error("Couldn't write there.")
            out.use { o -> file.inputStream().use { it.copyTo(o) } }
            val back = ctx.contentResolver.openInputStream(to) ?: error("Couldn't read the backup back.")
            if (!hash(back).contentEquals(hash(file.inputStream()))) error("The file didn't arrive whole. Try again, or choose another place.")
            prefs(ctx).edit().putLong("last", System.currentTimeMillis()).apply()
            return what
        } catch (e: Exception) {
            // Don't leave half a backup that looks like a good one.
            runCatching { DocumentsContract.deleteDocument(ctx.contentResolver, to) }
            throw e
        } finally {
            file.delete()
        }
    }

    /** A copy of the chosen file, for [Pim.core]; delete it afterwards. */
    fun fetch(ctx: Context, from: Uri): File {
        val file = temp(ctx)
        try {
            val i = ctx.contentResolver.openInputStream(from) ?: error("Couldn't read that file.")
            i.use { file.outputStream().use { o -> it.copyTo(o) } }
            return file
        } catch (e: Exception) {
            file.delete()
            throw e
        }
    }

    private fun hash(s: InputStream): ByteArray = s.use {
        val d = MessageDigest.getInstance("SHA-256")
        val buf = ByteArray(1 shl 16)
        while (true) {
            val n = it.read(buf)
            if (n < 0) break
            d.update(buf, 0, n)
        }
        d.digest()
    }
}
