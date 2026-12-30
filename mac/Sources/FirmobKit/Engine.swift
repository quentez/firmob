// The Rust engine (native/core), or a pretend one for tests and previews.
import CFirmob
import Foundation

@MainActor
public protocol Engine: AnyObject {
    var state: EngineState { get }
    /// Called on the main thread whenever `state` may differ.
    var changed: () -> Void { get set }
    func start(deviceId: String, plugin: String, action: String, serial: String) -> Bool
    func dismiss()
}

/// The real one: looks for devices and installs firmware, through firmob-flash.
@MainActor
public final class RustEngine: Engine {
    public private(set) var state = EngineState()
    public var changed: () -> Void = {}
    fileprivate static weak var current: RustEngine?

    public init() {
        Self.current = self
        firmob_open(engineChanged)
        reload()
    }

    fileprivate func reload() {
        let raw = firmob_state()
        defer { firmob_free(raw) }
        guard let raw, let next = try? JSONDecoder().decode(EngineState.self, from: Data(bytes: raw, count: strlen(raw))) else { return }
        guard next != state else { return }
        state = next
        changed()
    }

    public func start(deviceId: String, plugin: String, action: String, serial: String) -> Bool {
        let ok = firmob_start(deviceId, plugin, action, serial)
        reload()
        return ok
    }

    public func dismiss() {
        firmob_dismiss()
        reload()
    }
}

/// The engine calls this from its own thread: not main-actor code, which Swift would stop.
private func engineChanged() {
    DispatchQueue.main.async { MainActor.assumeIsolated { RustEngine.current?.reload() } }
}
