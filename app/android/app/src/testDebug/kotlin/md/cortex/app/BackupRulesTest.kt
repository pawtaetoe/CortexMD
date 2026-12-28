package md.cortex.app

import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.assertEquals
import org.junit.Test
import org.w3c.dom.Element

// Relative to the module folder, where Gradle runs unit tests.
private val MAIN = File("src/main")

// Relative to the app's private root; the names come from `secret_store.rs`, `app.rs` and
// `review_notes.rs`.
private val DEVICE_ONLY = setOf(
    "github-work-token",
    "github-work-token.tmp",
    "github-admin-token",
    "github-admin-token.tmp",
    "server-device-token",
    "server-device-token.tmp",
    "public-links",
    "device-id",
    "review-notes",
)

class BackupRulesTest {
    // Android 12 and later.
    @Test
    fun cloudBackupLeavesOutWhatStaysOnThisDevice() {
        assertRules(section("android:dataExtractionRules", "cloud-backup"))
    }

    @Test
    fun deviceTransferLeavesOutWhatStaysOnThisDevice() {
        assertRules(section("android:dataExtractionRules", "device-transfer"))
    }

    // Android 11 and older.
    @Test
    fun olderBackupLeavesOutWhatStaysOnThisDevice() {
        assertRules(rules("android:fullBackupContent"))
    }

    // Any include would drop everything not named, notes and settings too.
    private fun assertRules(section: Element) {
        assertEquals(0, section.getElementsByTagName("include").length)
        val excluded = section.elements("exclude")
            .map { it.getAttribute("domain") to it.getAttribute("path") }
            .toSet()
        assertEquals(DEVICE_ONLY.map { "root" to it }.toSet(), excluded)
    }

    private fun section(attribute: String, name: String): Element =
        rules(attribute).elements(name).single()

    private fun rules(attribute: String): Element {
        val application = parse("AndroidManifest.xml").elements("application").single()
        val resource = application.getAttribute(attribute).removePrefix("@")
        return parse("res/$resource.xml")
    }

    private fun parse(path: String): Element =
        DocumentBuilderFactory.newInstance()
            .newDocumentBuilder()
            .parse(File(MAIN, path))
            .documentElement

    private fun Element.elements(name: String): List<Element> {
        val found = getElementsByTagName(name)
        return (0 until found.length).map { found.item(it) as Element }
    }
}
