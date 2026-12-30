// What the screens show and do: the engine's state, the update bar, and where the window is.
import Observation
import SwiftUI

public enum Route: Hashable, Sendable {
    case devices
    case device(String)
    /// The progress of an update of this device.
    case update(String)
}

@MainActor @Observable
public final class AppModel {
    public private(set) var state: EngineState
    public private(set) var update: AppUpdate
    public var connectedOnly = false
    /// The pages, the front one last.
    public private(set) var stack: [Route] = [.devices]
    /// The device whose photo flies above the pages, from its place on one page to its place on
    /// the other. Nil when no photo is in flight: each page then draws its own.
    public private(set) var featured: String?
    @ObservationIgnored private var flights = 0
    /// The confirmation open, if any.
    public var aim: Aim?

    @ObservationIgnored private let engine: any Engine
    @ObservationIgnored private let updater: any Updater

    public init(engine: any Engine, updater: any Updater) {
        self.engine = engine
        self.updater = updater
        state = engine.state
        update = updater.update
        engine.changed = { [weak self] in
            guard let self else { return }
            state = engine.state
            updater.restartIfReady()
        }
        updater.changed = { [weak self] in self?.update = updater.update }
        updater.busy = { [weak self] in self?.running ?? false }
    }

    public var top: Route { stack.last ?? .devices }
    public var job: Job { state.job }
    public var running: Bool { state.job.phase.running }
    /// Firmob is installing its own update, which restarts it: nothing may start then.
    public var restarting: Bool { update.phase == .installing }
    public var shown: [Device] { state.devices.filter { $0.connected || !connectedOnly } }
    /// The update page has no Back while an update runs.
    public var held: Bool { running && { if case .update = top { true } else { false } }() }

    public func device(_ id: String) -> Device? { state.devices.first { $0.id == id } }
    /// Why `device` can't be updated now, or "".
    public func reason(_ device: Device) -> String {
        running || restarting ? "An update is already running." : device.blocked
    }

    /// Before `open` or `back`, without animation: the photo leaves its page for the layer above,
    /// where it is, so that it can fly.
    public func lift(_ id: String) { featured = id }
    /// The photo on the page in front, if any.
    public var photo: String? {
        if case .device(let id) = top { id } else { nil }
    }
    public func open(_ device: Device) {
        stack.append(.device(device.id))
        land()
    }
    /// Once the flight ends, the page in front draws the photo again, at the same place.
    private func land() {
        guard featured != nil else { return }
        flights += 1
        let flight = flights
        Task { @MainActor [weak self] in
            try? await Task.sleep(for: .milliseconds(600))
            if self?.flights == flight { self?.featured = nil }
        }
    }
    public func back() {
        guard !held, stack.count > 1 else { return }
        leave()
    }
    private func leave() {
        stack.removeLast()
        land()
    }
    public func ask(_ action: Aim.Action, _ d: Device) {
        guard reason(d).isEmpty else { return }
        aim = Aim(action: action, deviceId: d.id, plugin: d.plugin, name: d.name, serial: d.serial, caution: d.caution)
    }
    /// The only place an update starts: the confirmation's button.
    public func begin(_ aim: Aim) {
        self.aim = nil
        guard !running, !restarting else { return }
        _ = engine.start(deviceId: aim.deviceId, plugin: aim.plugin, action: aim.action.rawValue, serial: aim.serial)
        stack.append(.update(aim.deviceId))
    }
    public func updateApp() { updater.install() }
    /// The outcome's button.
    public func finish() {
        engine.dismiss()
        if stack.count > 1 { leave() }
    }
}
