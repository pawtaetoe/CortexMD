// Save to CortexMD from the share sheet (docs/03 §5): the plugin's controller copies what was
// shared into the App Group and opens the app, which shows its own Save to CortexMD sheet, as
// on Android. No compose card here, so there's one place to choose the page.
import receive_sharing_intent

class ShareViewController: RSIShareViewController {}
