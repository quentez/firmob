// A pretend engine and updater, for tests and for FIRMOB_PRETEND=1: nothing reaches a real device.
import Foundation

/// Three devices: "good" updates, "bad" fails and has an older custom version, "away" is not connected.
@MainActor
public final class PretendEngine: Engine {
    public private(set) var state = EngineState()
    public var changed: () -> Void = {}
    private var custom = false
    /// Runs `step` after `ms` milliseconds; tests replace it to move time themselves.
    public var after: (Int, @escaping @MainActor () -> Void) -> Void = { ms, step in
        DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(ms)) { MainActor.assumeIsolated(step) }
    }

    public init() {
        state.ready = true
        state.devices = devices
    }

    private var devices: [Device] {
        [device("good", "Good Speaker", connected: true, custom: custom),
         device("bad", "Bad Speaker", connected: true, version: "1.0", custom: true),
         device("away", "Away Speaker", connected: false)]
    }

    private func device(_ id: String, _ name: String, connected: Bool, version: String = "2.0", custom: Bool = false) -> Device {
        Device(id: id, plugin: "creative-xf1", name: name, vendor: "Example", model: "T-100", customName: "Better volume",
               offered: "2.0", improvements: ["Volume keys work over USB", "The knob and your Mac stay in sync"], caution: "",
               hint: "Connect it to power and to this Mac with a USB data cable.", connected: connected,
               serial: connected ? "SN-\(id)" : "", version: connected ? version : "", custom: custom, error: "")
    }

    private func set(_ edit: (inout Job) -> Void) {
        edit(&state.job)
        state.devices = devices
        changed()
    }

    public func start(deviceId: String, plugin: String, action: String, serial: String) -> Bool {
        guard !state.job.phase.running else { return false }
        set { job in
            job = Job()
            (job.deviceId, job.action, job.phase, job.status) = (deviceId, action, .preparing, "Downloading firmware…")
        }
        after(1000) { self.set { $0.phase = .authorizing; $0.status = "" } }
        // "bad": a flash fails midway, a restore is declined at the password prompt.
        if deviceId == "bad", action == "restore" {
            after(2000) { self.set { $0.phase = .cancelled } }
            return true
        }
        after(2000) { self.set { ($0.phase, $0.progress, $0.touched, $0.log) = (.writing, 0.42, true, "/tmp/test.log") } }
        after(3000) {
            if deviceId == "bad" { return self.set { $0.phase = .failed; $0.message = "Transfer stopped at 0x400." } }
            self.set { $0.phase = .restarting; $0.progress = 1 }
        }
        if deviceId == "good" {
            after(4000) {
                self.custom = action == "flash"
                self.set { $0.phase = .done }
            }
        }
        return true
    }

    public func dismiss() {
        guard !state.job.phase.running else { return }
        set { $0 = Job() }
    }
}

/// An update of the app, offered from the start: installing it fails once, then works.
@MainActor
public final class PretendUpdates: Updater {
    public private(set) var update = AppUpdate(phase: .available, version: "9.9")
    public var changed: () -> Void = {}
    public var busy: () -> Bool = { false }
    public var after: (Int, @escaping @MainActor () -> Void) -> Void = { ms, step in
        DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(ms)) { MainActor.assumeIsolated(step) }
    }
    private var failed = false

    public init() {}

    private func set(_ edit: (inout AppUpdate) -> Void) {
        edit(&update)
        changed()
    }

    public func install() {
        guard update.phase == .available || update.phase == .failed else { return }
        set { $0.phase = .downloading; $0.progress = 0 }
        after(1000) { self.set { $0.progress = 0.5 } }
        after(2000) {
            self.set { $0 = self.failed ? AppUpdate(phase: .installing, version: "9.9")
                : AppUpdate(phase: .failed, version: "9.9", message: "The network connection was lost.") }
            self.failed = true
        }
    }

    public func restartIfReady() {}
}
