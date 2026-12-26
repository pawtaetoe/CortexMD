package md.cortex.app

import java.io.ByteArrayInputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

private const val LIMIT = 8L

// Run: cd app/android && ./gradlew :app:testDebugUnitTest
class SharedFilesTest {
    @get:Rule
    val data = TemporaryFolder()

    private lateinit var root: File
    private lateinit var files: SharedFiles

    @Before
    fun setUp() {
        root = File(data.root, "cache/shares")
        files = SharedFiles(root, LIMIT)
    }

    private fun copies() = root.walk().filter(File::isFile).toList()

    @Test
    fun `a copy holds the same bytes, inside the folder for shares`() {
        val copy = files.copy(ByteArrayInputStream(byteArrayOf(1, 2, 3)))!!
        assertArrayEquals(byteArrayOf(1, 2, 3), copy.readBytes())
        assertTrue(copy.canonicalFile.startsWith(root.canonicalFile))
    }

    @Test
    fun `a name that leaves the folder is cut to its last part`() {
        val kept = data.newFile("server.json").apply { writeText("MINE") }
        val copy = files.copy(ByteArrayInputStream(byteArrayOf(1)), "../../../../server.json")!!
        assertEquals("server.json", copy.name)
        assertTrue(copy.canonicalFile.startsWith(root.canonicalFile))
        assertEquals("MINE", kept.readText())
    }

    @Test
    fun `each copy gets a file of its own`() {
        val first = files.copy(ByteArrayInputStream(byteArrayOf(1)))!!
        val second = files.copy(ByteArrayInputStream(byteArrayOf(2)))!!
        assertNotEquals(first, second)
        assertArrayEquals(byteArrayOf(1), first.readBytes())
    }

    @Test
    fun `a file at the limit is copied whole`() {
        assertEquals(LIMIT, files.copy(ByteArrayInputStream(ByteArray(LIMIT.toInt())))!!.length())
    }

    @Test
    fun `a file over the limit leaves nothing behind`() {
        assertNull(files.copy(ByteArrayInputStream(ByteArray(LIMIT.toInt() + 1))))
        assertEquals(emptyList<File>(), copies())
    }

    @Test
    fun `a file that stops partway leaves nothing behind`() {
        val broken = object : InputStream() {
            private var left = 3

            override fun read(): Int = if (left-- > 0) 1 else throw IOException("gone")

            override fun read(into: ByteArray, from: Int, count: Int): Int {
                into[from] = read().toByte()
                return 1
            }
        }
        assertThrows(IOException::class.java) { files.copy(broken) }
        assertEquals(emptyList<File>(), copies())
    }

    @Test
    fun `clearing removes earlier launches' copies and keeps this one's`() {
        val old = SharedFiles(root, LIMIT).copy(ByteArrayInputStream(byteArrayOf(1)))!!
        val current = files.copy(ByteArrayInputStream(byteArrayOf(2)))!!
        files.clearEarlier()
        assertFalse(old.exists())
        assertTrue(current.exists())
    }

    @Test
    fun `a picture is shown by its file name alone`() {
        assertEquals("My photo.jpg", shownName("My photo.jpg"))
        assertEquals("server.json", shownName("../server.json"))
        assertEquals("Diary.md", shownName("../CortexMD/Diary.md"))
        assertEquals("x".repeat(255), shownName("x".repeat(256)))
        // Two bytes each, so 127 fit in a file name's 255.
        assertEquals("é".repeat(127), shownName("é".repeat(200)))
        assertNull(shownName("pictures/"))
        assertNull(shownName("pictures/.."))
        assertNull(shownName("."))
        assertNull(shownName(" "))
        assertNull(shownName(null))
    }

    @Test
    fun `only another app's content is taken`() {
        val own = setOf("com.fluminaris.cortexmd.androidx-startup")
        assertTrue(isFromAnotherApp("content", "media", own))
        assertTrue(isFromAnotherApp("content", "10@media", own))

        assertFalse(isFromAnotherApp("content", "com.fluminaris.cortexmd.androidx-startup", own))
        assertFalse(isFromAnotherApp("content", "0@com.fluminaris.cortexmd.androidx-startup", own))
        assertFalse(isFromAnotherApp("file", "", own))
        assertFalse(isFromAnotherApp("file", null, own))
        assertFalse(isFromAnotherApp("android.resource", "com.example", own))
        assertFalse(isFromAnotherApp("content", null, own))
        assertFalse(isFromAnotherApp("content", "", own))
        assertFalse(isFromAnotherApp(null, null, own))
    }
}
