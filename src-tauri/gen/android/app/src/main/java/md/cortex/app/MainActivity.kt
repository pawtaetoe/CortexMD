package md.cortex.app

import android.content.Intent
import android.os.Bundle
import android.util.Log
import androidx.activity.enableEdgeToEdge
import java.io.File
import java.io.IOException
import java.util.UUID
import org.json.JSONObject

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    // Kept before the app starts, so the webview finds it when it first asks. A restored
    // activity was handed the same share before.
    if (savedInstanceState == null) keepShared(intent)
    super.onCreate(savedInstanceState)
  }

  // A share while the app is open (launchMode singleTask); the webview asks on resuming.
  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    keepShared(intent)
  }

  // Drops shared text as `<data dir>/shared-inbox/<time>-<id>.json` for the app to capture
  // into today's inbox page (src-tauri/src/share_inbox.rs, docs/03 §5).
  private fun keepShared(intent: Intent?) {
    if (intent?.action != Intent.ACTION_SEND || intent.type?.startsWith("text/") != true) return
    val text = intent.getStringExtra(Intent.EXTRA_TEXT).orEmpty()
    val subject = intent.getStringExtra(Intent.EXTRA_SUBJECT)
    if (text.isBlank() && subject.isNullOrBlank()) return
    val share = JSONObject().put("text", text).put("subject", subject ?: JSONObject.NULL)
    try {
      val folder = File(dataDir, "shared-inbox").apply { mkdirs() }
      val name = "${System.currentTimeMillis()}-${UUID.randomUUID()}"
      // Written whole before it is named .json, so the app never reads half of it.
      val partial = File(folder, "$name.json.tmp")
      partial.writeText(share.toString())
      if (!partial.renameTo(File(folder, "$name.json"))) throw IOException("rename failed")
    } catch (error: IOException) {
      Log.e("CortexMD", "Couldn't keep the shared text", error)
    }
  }
}
