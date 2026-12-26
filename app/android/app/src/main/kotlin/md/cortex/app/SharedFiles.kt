package md.cortex.app

import java.io.File
import java.io.InputStream
import java.io.OutputStream
import java.util.UUID

private const val MAX_NAME_BYTES = 255

// Copies of shared files, in a folder under `root` for this launch.
class SharedFiles(private val root: File, private val limit: Long) {
    private val launch = File(root, UUID.randomUUID().toString())

    // Null when the source is over the limit.
    fun copy(source: InputStream, name: String? = null): File? {
        val folder = File(launch, UUID.randomUUID().toString()).apply { mkdirs() }
        val file = File(folder, shownName(name) ?: "shared")
        var whole = false
        try {
            whole = file.outputStream().use { copyWithin(source, it) }
        } finally {
            if (!whole) folder.deleteRecursively()
        }
        return file.takeIf { whole }
    }

    fun clearEarlier() {
        root.listFiles()?.filter { it != launch }?.forEach { it.deleteRecursively() }
    }

    private fun copyWithin(source: InputStream, target: OutputStream): Boolean {
        val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
        var copied = 0L
        while (true) {
            val count = source.read(buffer)
            if (count < 0) return true
            copied += count
            if (copied > limit) return false
            target.write(buffer, 0, count)
        }
    }
}

// The last part of the sender's name, short enough to be a file name; null when unusable.
fun shownName(given: String?): String? {
    var name = given?.substringAfterLast('/')?.replace("\u0000", "")?.take(MAX_NAME_BYTES)
        ?: return null
    while (name.toByteArray().size > MAX_NAME_BYTES || name.lastOrNull()?.isHighSurrogate() == true) {
        name = name.dropLast(1)
    }
    return name.takeUnless { it.isBlank() || it == "." || it == ".." }
}

// Content another app provides; the authority may start with a user id ("10@media").
fun isFromAnotherApp(scheme: String?, authority: String?, ownAuthorities: Set<String>): Boolean {
    val provider = authority?.substringAfterLast('@')
    return scheme == "content" && !provider.isNullOrEmpty() && provider !in ownAuthorities
}
