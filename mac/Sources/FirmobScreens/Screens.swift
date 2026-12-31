// Exercise the real window, including the toolbar and native confirmation sheets.
import FirmobKit
import ScreenCaptureKit
import SwiftUI

@MainActor
final class Devices: Engine {
    var state = EngineState() { didSet { changed() } }
    var changed: () -> Void = {}
    func start(deviceId: String, plugin: String, action: String, serial: String) -> Bool { false }
    func dismiss() { state.job = Job() }
}

@MainActor
final class Updates: Updater {
    var update = AppUpdate() { didSet { changed() } }
    var changed: () -> Void = {}
    var busy: () -> Bool = { false }
    func install() {}
    func restartIfReady() {}
}

@main
struct Screens: App {
    enum CaptureError: Error {
        case missingMainWindow, missingCaptureWindow, missingConfirmationSheet, missingAction
    }

    let devices = Devices()
    let updates = Updates()
    let model: AppModel

    init() { model = AppModel(engine: devices, updater: updates) }

    var body: some Scene {
        Window("Firmob", id: "main") {
            RootView(model: model)
                .environment(\.appearsActive, true)
                .task {
                    do {
                        try await Task.sleep(for: .milliseconds(500))
                        for (mode, appearance) in [("light", NSAppearance.Name.aqua), ("dark", .darkAqua)] {
                            NSApp.appearance = NSAppearance(named: appearance)
                            try await render(mode)
                        }
                        exit(0)
                    } catch {
                        print("Screenshot failed: \(error)")
                        exit(1)
                    }
                }
        }
        .windowResizability(.contentSize)
    }

    func render(_ mode: String) async throws {
        let path = ProcessInfo.processInfo.environment["FIRMOB_SCREENSHOTS"] ?? "screens"
        let folder = URL(fileURLWithPath: path).appendingPathComponent(mode)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        guard let window = NSApp.windows.first(where: { $0.isVisible && $0.canBecomeMain }) else {
            throw CaptureError.missingMainWindow
        }
        func snap(_ name: String, _ delay: Int = 300) async throws {
            try await Task.sleep(for: .milliseconds(delay))
            guard #available(macOS 14.4, *) else { throw CocoaError(.featureUnsupported) }
            let content = try await SCShareableContent.currentProcess
            guard let target = content.windows.first(where: { $0.windowID == window.windowNumber }) else {
                throw CaptureError.missingCaptureWindow
            }
            let config = SCStreamConfiguration()
            config.width = Int(target.frame.width * 2)
            config.height = Int(target.frame.height * 2)
            config.ignoreShadowsSingleWindow = true
            config.includeChildWindows = true
            config.showsCursor = false
            let image = try await SCScreenshotManager.captureImage(contentFilter: SCContentFilter(desktopIndependentWindow: target), configuration: config)
            guard let png = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:]) else {
                throw CocoaError(.fileWriteUnknown)
            }
            try png.write(to: folder.appendingPathComponent("\(name).png"))
            print(mode, name)
        }

        var speaker = PretendEngine().state.devices[0]
        speaker.name = "Creative XF1"
        speaker.vendor = "Creative"
        speaker.model = "MF1730"
        speaker.serial = "XF1000123456"
        speaker.customName = "USB volume"
        speaker.version = "1.1.260703.1630"
        speaker.offered = "1.2.261125.1730"
        speaker.hint = "Connect the speakers to power and to this Mac with a USB data cable, then turn them on."
        speaker.improvements = ["Mac volume keys and slider control the speakers over USB",
                                "Turning the speaker’s knob updates the volume on your Mac",
                                "Volume changes without interrupting playback"]
        var away = speaker
        away.serial = ""
        away.connected = false
        away.version = ""
        var custom = speaker
        custom.custom = true
        custom.version = speaker.offered
        var blocked = speaker
        blocked.version = ""
        blocked.error = "Firmob couldn’t read the speaker’s firmware version. Reconnect it using a USB data cable and try again."
        var older = speaker
        older.custom = true

        devices.state = EngineState()
        try await snap("01-looking")
        devices.state.ready = true
        devices.state.devices = [away]
        try await snap("02-disconnected")
        model.connectedOnly = true
        try await snap("03-empty")
        model.connectedOnly = false
        devices.state.devices = [speaker]
        try await snap("04-connected")
        devices.state.devices = [custom]
        try await snap("05-custom")
        devices.state.devices = PretendEngine().state.devices
        try await snap("06-multiple")
        model.connectedOnly = true
        try await snap("06b-filtered")
        model.connectedOnly = false
        devices.state.devices = [blocked]
        try await snap("07-error")
        devices.state.devices = [speaker]
        let appPhases: [(AppUpdate.Phase, String)] = [
            (.available, "08-available"), (.downloading, "09-downloading"),
            (.installing, "10-installing"), (.failed, "11-failed"),
        ]
        for (phase, label) in appPhases {
            updates.update = AppUpdate(phase: phase, version: "0.1.1", progress: 0.52,
                                       message: "The network connection was lost. Please try again.")
            try await snap(label)
        }
        updates.update = AppUpdate()
        model.lift(speaker.id)
        try await Task.sleep(for: .milliseconds(60))
        model.open(speaker)
        try await snap("12-factory", 650)
        var noSerial = speaker
        noSerial.serial = ""
        var caution = speaker
        caution.caution = "This firmware changes the speaker’s USB volume controls."
        let details = [(away, "13-connect"), (blocked, "14-blocked"), (noSerial, "14b-serial"),
                       (caution, "14c-caution"), (older, "15-older"), (custom, "16-installed")]
        for (d, label) in details {
            devices.state.devices = [d]
            try await snap(label)
        }
        for (action, label) in [(Aim.Action.restore, "17-confirm-restore"), (.flash, "18-confirm-flash")] {
            model.ask(action, custom)
            try await snap(label, 700)
            guard window.attachedSheet != nil else { throw CaptureError.missingConfirmationSheet }
            model.aim = nil
            try await Task.sleep(for: .milliseconds(450))
        }
        model.ask(.flash, custom)
        guard let aim = model.aim else { throw CaptureError.missingAction }
        model.begin(aim)
        var job = Job()
        job.action = "flash"
        job.deviceId = custom.id
        job.status = "Downloading official firmware…"
        job.progress = 0.42
        let phases: [(Phase, String)] = [
            (.preparing, "19-prepare"), (.authorizing, "20-authorize"), (.writing, "21-write"),
            (.restarting, "22-restart"), (.done, "23-success"), (.cancelled, "24-cancelled"),
            (.failed, "25-not-started"),
        ]
        for (phase, label) in phases {
            job.phase = phase
            job.message = "Couldn’t download the official firmware. Check your internet connection."
            devices.state.job = job
            try await snap(label)
        }
        job.touched = true
        job.message = "The speaker stopped responding during the transfer."
        job.log = "/Users/example/Library/Application Support/Firmob/logs/creative-xf1-flash-2026-12-31T14-23-06.log"
        devices.state.job = job
        try await snap("26-interrupted")
        job.action = "restore"
        job.status = "Checking for the latest official firmware…"
        for (phase, label) in [(Phase.preparing, "27-restore-prepare"), (.writing, "27b-restore"),
                               (.done, "28-restored"), (.idle, "29-idle")] {
            job.phase = phase
            devices.state.job = job
            try await snap(label)
        }
        model.finish()
        model.back()
    }
}
