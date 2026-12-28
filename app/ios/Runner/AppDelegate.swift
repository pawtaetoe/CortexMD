import Flutter
import UIKit

@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    keepReviewNotesOutOfBackup()
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  // Unsent review comments stay on this device: `review-notes` in the app's data folder.
  private func keepReviewNotesOutOfBackup() {
    do {
      let data = try FileManager.default.url(
        for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
      var notes = data.appendingPathComponent("review-notes", isDirectory: true)
      try FileManager.default.createDirectory(at: notes, withIntermediateDirectories: true)
      var values = URLResourceValues()
      values.isExcludedFromBackup = true
      try notes.setResourceValues(values)
    } catch {
      NSLog("Couldn't leave the unsent review comments out of backups: \(error)")
    }
  }

  func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
  }
}
