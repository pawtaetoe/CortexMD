package md.cortex.app

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import android.util.Log
import android.webkit.MimeTypeMap
import android.widget.Toast
import java.io.File
import java.io.FileNotFoundException

// The vault's limit on one attachment (vault-core MAX_ATTACHMENT_BYTES).
private const val MAX_SHARED_BYTES = 100L * 1024 * 1024
private const val TAG = "ShareIntents"

// Rebuilds an incoming intent as what the share plugin may see: text and our own copies.
class ShareIntents(private val context: Context) {
    private val files = filesFor(context)

    fun safe(intent: Intent?): Intent {
        val nothing = Intent(Intent.ACTION_MAIN)
        if (intent?.action != Intent.ACTION_SEND) return nothing
        val type = intent.type ?: return nothing
        val isText = type.startsWith("text/")
        if (!isText && !type.startsWith("image/")) return nothing

        val text = if (isText) intent.getStringExtra(Intent.EXTRA_TEXT) else null
        // Any text still opens the share sheet, so the share as a whole didn't fail.
        val copy = streamOf(intent)?.let { uri ->
            copyOf(uri, type, onFailure = { if (text.isNullOrBlank()) say(it) })
        }
        if (text == null && copy == null) return nothing
        return Intent(Intent.ACTION_SEND).setType(type).apply {
            text?.let { putExtra(Intent.EXTRA_TEXT, it) }
            copy?.let { putExtra(Intent.EXTRA_STREAM, Uri.fromFile(it)) }
        }
    }

    private fun streamOf(intent: Intent): Uri? = if (Build.VERSION.SDK_INT >= 33) {
        intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
    } else {
        @Suppress("DEPRECATION")
        intent.getParcelableExtra(Intent.EXTRA_STREAM) as? Uri
    }

    private fun copyOf(uri: Uri, type: String, onFailure: (String) -> Unit): File? {
        if (!isFromAnotherApp(uri.scheme, uri.authority, ownAuthorities())) return null
        // Another app's provider can throw anything.
        return try {
            val name = shownName(displayName(uri)) ?: madeUpName(uri, type)
            val source = context.contentResolver.openInputStream(uri) ?: throw FileNotFoundException()
            val copy = source.use { files.copy(it, name) }
            if (copy == null) onFailure("The shared file is larger than 100 MB, the most a file can be.")
            copy
        } catch (error: Exception) {
            Log.w(TAG, "Couldn't copy what was shared: ${error.javaClass.simpleName}")
            onFailure("Couldn’t save what was shared. Try sharing it again.")
            null
        }
    }

    // Shown by Android, as this may run before Flutter draws anything.
    private fun say(message: String) = Toast.makeText(context, message, Toast.LENGTH_LONG).show()

    private fun displayName(uri: Uri): String? {
        val columns = arrayOf(OpenableColumns.DISPLAY_NAME)
        return context.contentResolver.query(uri, columns, null, null, null)?.use { row ->
            val column = row.getColumnIndex(OpenableColumns.DISPLAY_NAME)
            if (column >= 0 && row.moveToFirst()) row.getString(column) else null
        }
    }

    private fun madeUpName(uri: Uri, type: String): String {
        val prefix = if (type.startsWith("image/")) "IMG" else "FILE"
        val mime = context.contentResolver.getType(uri)
        val extension = MimeTypeMap.getSingleton().getExtensionFromMimeType(mime)
        val name = "${prefix}_${System.currentTimeMillis()}"
        return if (extension == null) name else "$name.$extension"
    }

    private fun ownAuthorities(): Set<String> {
        @Suppress("DEPRECATION")
        val own = context.packageManager.getPackageInfo(context.packageName, PackageManager.GET_PROVIDERS)
        return own.providers.orEmpty().flatMap { it.authority.split(';') }.toSet()
    }

    private companion object {
        private var shared: SharedFiles? = null

        // One per process, so only earlier launches' copies are cleared.
        fun filesFor(context: Context): SharedFiles = shared
            ?: SharedFiles(File(context.cacheDir, "shares"), MAX_SHARED_BYTES).also {
                it.clearEarlier()
                shared = it
            }
    }
}
