package md.cortex.app

import android.content.Intent
import io.flutter.embedding.android.FlutterFragmentActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

// A fragment activity, as local_auth's biometric prompt needs one (the Admin tier's unlock).
// `cortexmd://join` links reach Dart on "cortexmd/links" (lib/src/core/os_links.dart).
class MainActivity : FlutterFragmentActivity() {
    private var links: MethodChannel? = null

    // The link the app was opened with, until Dart asks for it once.
    private var launchLink: String? = null

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        launchLink = linkIn(intent)
        // Before the plugins register: the share plugin reads the intent then.
        intent = ShareIntents(applicationContext).safe(intent)
        super.configureFlutterEngine(flutterEngine)
        links = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "cortexmd/links").apply {
            setMethodCallHandler { call, result ->
                if (call.method == "launchLink") {
                    result.success(launchLink)
                    launchLink = null
                } else {
                    result.notImplemented()
                }
            }
        }
    }

    // One window (singleTask): a link opened while it runs comes here.
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(ShareIntents(applicationContext).safe(intent))
        linkIn(intent)?.let { links?.invokeMethod("open", it) }
    }

    private fun linkIn(intent: Intent?): String? {
        val data = intent?.data ?: return null
        if (intent.action != Intent.ACTION_VIEW || data.scheme != "cortexmd") return null
        return data.toString()
    }
}
