// Connects the screens to the Rust engine (native/core). Under the test driver, TestEngine
// answers instead, so no test ever touches a real device.
import AppKit

@_silgen_name("firmob_open") private func firmob_open(_ changed: @convention(c) () -> Void)
@_silgen_name("firmob_state") private func firmob_state() -> UnsafeMutablePointer<CChar>
@_silgen_name("firmob_free") private func firmob_free(_ text: UnsafeMutablePointer<CChar>)
@_silgen_name("firmob_start") private func firmob_start(_ device: UnsafePointer<CChar>, _ plugin: UnsafePointer<CChar>, _ action: UnsafePointer<CChar>, _ serial: UnsafePointer<CChar>) -> Bool
@_silgen_name("firmob_dismiss") private func firmob_dismiss()

final class Firmob: ExactModule {
    private nonisolated(unsafe) static weak var current: Firmob?
    private var test: TestEngine?
    private var updates: Updates?

    required init(context: ExactModuleContext) {
        super.init(context: context)
        if context.agent {
            test = TestEngine(context)
        } else {
            Self.current = self
            firmob_open {
                DispatchQueue.main.async {
                    Firmob.current?.context.changed("state")
                    MainActor.assumeIsolated { Firmob.current?.updates?.restartIfReady() }
                }
            }
            MainActor.assumeIsolated {
                let updates = Updates(changed: { Firmob.current?.context.changed("state") }, busy: { Firmob.busy })
                self.updates = updates
                DispatchQueue.main.async { updates.start() }
            }
        }
    }

    /// One size, whatever size an earlier version saved. app.json has the same size, so it opens that way.
    private static let size = NSSize(width: 560, height: 520)

    override func window(_ handle: ExactWindow) {
        guard let window = handle.window else { return }
        window.styleMask.remove(.resizable)
        window.collectionBehavior.insert(.fullScreenNone)
        guard test == nil else { return } // The test driver sizes its own window.
        DispatchQueue.main.async { // Not while Exact is laying it out.
            let content = window.contentLayoutRect.size
            guard content != Self.size else { return }
            var frame = window.frame
            frame.origin.y -= Self.size.height - content.height // Its top stays put.
            frame.size.width += Self.size.width - content.width
            frame.size.height += Self.size.height - content.height
            window.setFrame(frame, display: true)
        }
    }

    private static var engineState: [String: Any] {
        let raw = firmob_state()
        defer { firmob_free(raw) }
        let json = try? JSONSerialization.jsonObject(with: Data(bytes: raw, count: strlen(raw)))
        return json as? [String: Any] ?? [:]
    }
    private static var busy: Bool {
        let phase = (engineState["job"] as? [String: Any])?["phase"] as? String ?? ""
        return ["preparing", "authorizing", "writing", "restarting"].contains(phase)
    }

    override func call(_ request: [String: Any]) throws -> [String: Any] {
        let text = { (key: String) in request[key] as? String ?? "" }
        switch text("cmd") {
        case "state":
            if let test { return test.state }
            var state = Self.engineState
            state["update"] = MainActor.assumeIsolated { updates?.state }
            return state
        case "start":
            // Firmob is about to restart into its own update.
            if MainActor.assumeIsolated({ updates?.phase == "installing" }) { return ["ok": false] }
            let ok = test?.start(text("deviceId"), text("action"))
                ?? firmob_start(text("deviceId"), text("plugin"), text("action"), text("serial"))
            return ["ok": ok]
        case "install":
            if let test { test.install() } else { MainActor.assumeIsolated { updates?.install() } }
            return ["ok": true]
        case "dismiss":
            if let test { test.dismiss() } else { firmob_dismiss() }
            return ["ok": true]
        default:
            throw ExactNativeRefusal("unknown request")
        }
    }
}

let exactModule: ExactModule.Type = Firmob.self

/// Three pretend devices: "good" updates, "bad" fails and has an older custom version, "away" is not connected.
private final class TestEngine {
    private let context: ExactModuleContext
    private var job: [String: Any] = TestEngine.idle
    private var custom = false
    private static let idle: [String: Any] = ["deviceId": "", "action": "", "phase": "idle", "progress": 0.0, "status": "",
                                              "message": "", "touched": false, "log": ""]
    init(_ context: ExactModuleContext) { self.context = context }

    private func device(_ id: String, _ name: String, connected: Bool, version: String = "2.0", custom: Bool = false) -> [String: Any] {
        ["id": id, "plugin": id, "name": name, "vendor": "Example", "model": "T-100", "image": "assets/devices/creative-xf1.png",
         "customName": "Better volume", "offered": "2.0", "improvements": ["Volume keys work over USB", "The knob and your Mac stay in sync"],
         "caution": "", "hint": "Connect it to power and to this Mac with a USB data cable.", "connected": connected,
         "serial": connected ? "SN-\(id)" : "", "version": connected ? version : "", "custom": custom, "error": ""]
    }
    var state: [String: Any] {
        ["ready": true, "job": job, "update": update, "devices": [device("good", "Good Speaker", connected: true, custom: custom),
                                                 device("bad", "Bad Speaker", connected: true, version: "1.0", custom: true), device("away", "Away Speaker", connected: false)]]
    }
    private func set(_ changes: [String: Any]) {
        job.merge(changes) { $1 }
        context.changed("state")
    }
    func start(_ device: String, _ action: String) -> Bool {
        set(Self.idle)
        set(["deviceId": device, "action": action, "phase": "preparing", "status": "Downloading firmware…"])
        context.after(1000) { self.set(["phase": "authorizing", "status": ""]) }
        // "bad": a flash fails midway, a restore is declined at the password prompt.
        if device == "bad", action == "restore" {
            context.after(2000) { self.set(["phase": "cancelled"]) }
            return true
        }
        context.after(2000) { self.set(["phase": "writing", "progress": 0.42, "touched": true, "log": "/tmp/test.log"]) }
        context.after(3000) { [self] in
            if device == "bad" { return set(["phase": "failed", "message": "Transfer stopped at 0x400."]) }
            set(["phase": "restarting", "progress": 1.0])
        }
        if device == "good" {
            context.after(4000) { self.custom = action == "flash"; self.set(["phase": "done"]) }
        }
        return true
    }
    func dismiss() { set(Self.idle) }

    /// An update of the app, offered from the start: installing it fails once, then works.
    private var update: [String: Any] = ["phase": "available", "version": "9.9", "progress": 0.0, "message": ""]
    private var failed = false
    private func set(update changes: [String: Any]) {
        update.merge(changes) { $1 }
        context.changed("state")
    }
    func install() {
        set(update: ["phase": "downloading", "progress": 0.0])
        context.after(1000) { self.set(update: ["progress": 0.5]) }
        context.after(2000) { [self] in
            set(update: failed ? ["phase": "installing"] : ["phase": "failed", "message": "The network connection was lost."])
            failed = true
        }
    }
}
