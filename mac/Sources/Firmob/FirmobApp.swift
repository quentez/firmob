// Firmob: one fixed-size window over the Rust engine. FIRMOB_PRETEND=1 shows pretend devices instead.
import AppKit
import FirmobKit
import SwiftUI

@main
struct FirmobApp: App {
    @NSApplicationDelegateAdaptor private var delegate: Delegate
    private let model: AppModel

    init() {
        if ProcessInfo.processInfo.environment["FIRMOB_PRETEND"] == "1" {
            model = AppModel(engine: PretendEngine(), updater: PretendUpdates())
        } else {
            let updates = SparkleUpdates()
            model = AppModel(engine: RustEngine(), updater: updates)
            DispatchQueue.main.async { updates.start() }
        }
    }

    var body: some Scene {
        Window("Firmob", id: "main") {
            RootView(model: model)
        }
        .windowResizability(.contentSize)
        .commands {
            CommandGroup(replacing: .newItem) {}
            CommandGroup(after: .appInfo) {
                if let folder = Bundle.main.url(forResource: "Licenses", withExtension: nil) {
                    Button("Show Licenses") { NSWorkspace.shared.open(folder) }
                }
            }
        }
    }
}

final class Delegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        for window in NSApp.windows {
            window.collectionBehavior.insert(.fullScreenNone)
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }
}
