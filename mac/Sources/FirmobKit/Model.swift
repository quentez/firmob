// What the Rust engine reports (native/core/src/engine.rs), and what the screens say about it.
import Foundation

public struct Device: Decodable, Identifiable, Equatable, Sendable {
    public var id: String
    public var plugin: String
    public var name: String
    public var vendor: String
    public var model: String
    public var customName: String
    public var offered: String
    public var improvements: [String]
    public var caution: String
    public var hint: String
    public var connected: Bool
    public var serial: String
    public var version: String
    public var custom: Bool
    public var error: String

    /// The firmware installed, as people know it.
    public var installed: String {
        !connected ? "Not connected" : version.isEmpty ? "Unknown version" : version
    }
    /// "Factory", the custom firmware's name, or "" when unknown.
    public var kind: String {
        !connected || !error.isEmpty ? "" : custom ? customName : "Factory"
    }
    /// Why it can't be updated now, or "".
    public var blocked: String {
        !connected ? hint
            : !error.isEmpty ? error
            : serial.isEmpty ? "This device has no serial number, so it can’t be updated safely." : ""
    }
    /// The list's second line, for a connected device.
    public var summary: String {
        !error.isEmpty ? "Needs attention" : kind.isEmpty ? installed : "Firmware \(installed) · \(kind)"
    }
    /// Only the very version offered is flashed "again": an older custom one is an update.
    public var flashLabel: String {
        custom && version == offered ? "Flash Again" : "Flash Custom Firmware"
    }
}

public enum Phase: String, Decodable, Sendable {
    case idle, preparing, authorizing, writing, restarting, done, failed, cancelled

    public init(from decoder: any Decoder) throws {
        self = Phase(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .idle
    }
    public var running: Bool { [.preparing, .authorizing, .writing, .restarting].contains(self) }
    /// Which of the four steps it is in: 4 once it ended.
    public var stage: Int {
        switch self {
        case .preparing: 0
        case .authorizing: 1
        case .writing: 2
        case .restarting: 3
        default: 4
        }
    }
}

/// The update under way, or how the last one ended.
public struct Job: Decodable, Equatable, Sendable {
    public var deviceId = ""
    public var action = ""
    public var phase = Phase.idle
    public var progress = 0.0
    public var status = ""
    /// Why it failed.
    public var message = ""
    /// Whether any firmware may have reached the device.
    public var touched = false
    /// The log file's path.
    public var log = ""
    public init() {}
}

public struct EngineState: Decodable, Equatable, Sendable {
    /// False until the first look for devices ends.
    public var ready = false
    public var devices: [Device] = []
    public var job = Job()
    public init() {}
}

/// An update of Firmob itself.
public struct AppUpdate: Equatable, Sendable {
    public enum Phase: Equatable, Sendable { case none, available, downloading, installing, failed }
    public var phase = Phase.none
    public var version = ""
    public var progress = 0.0
    public var message = ""
    public init(phase: Phase = .none, version: String = "", progress: Double = 0, message: String = "") {
        (self.phase, self.version, self.progress, self.message) = (phase, version, progress, message)
    }

    public var headline: String {
        switch phase {
        case .available: "Firmob \(version) is available"
        case .downloading: "Downloading Firmob \(version)…"
        case .installing: "Installing. Firmob will restart in a moment."
        case .failed, .none: "Firmob couldn’t update"
        }
    }
}

/// What the confirmation asks about, as it was when it opened.
public struct Aim: Identifiable, Equatable, Sendable {
    public enum Action: String, Sendable { case flash, restore }
    public var action: Action
    public var deviceId: String
    public var plugin: String
    public var name: String
    public var serial: String
    public var caution: String
    public var id: String { "\(action)-\(deviceId)" }

    public var title: String { action == .flash ? "Flash \(name)?" : "Revert \(name) to Factory Firmware?" }
    public var button: String { action == .flash ? "Flash" : "Revert" }
    public var message: String {
        let what = action == .flash ? "unofficial firmware" : "the manufacturer’s latest firmware"
        let text = "This installs \(what) on the device with serial number \(serial).\n\nA failed update can permanently disable it. Stop playback, and keep its power and USB connected until the update ends."
        return action == .flash && !caution.isEmpty ? "\(text) \(caution)" : text
    }
}

/// How an update ended, as its page tells it.
public struct Outcome: Equatable, Sendable {
    public enum Tone: Sendable { case good, neutral, bad, warning }
    public var symbol: String
    public var tone: Tone
    public var title: String
    public var message: String
    public var log = ""
    public var button = "Back"
}

extension Job {
    public var restore: Bool { action == "restore" }
    public var title: String { restore ? "Factory Firmware" : "Firmware Update" }
    public var headline: String {
        switch phase {
        case .preparing: "Preparing firmware…"
        case .authorizing: "Waiting for your password…"
        case .writing: "Installing firmware…"
        default: "Restarting and checking…"
        }
    }
    /// The line under the headline, while it runs (not while writing, which shows a percentage).
    public func detail(name: String) -> String {
        switch phase {
        case .authorizing: "macOS asks for it in a separate window."
        case .restarting: "Waiting for your \(name) to come back."
        default: status
        }
    }
    public var percent: String { "\(Int((progress * 100).rounded()))%" }

    /// Nil while it runs.
    public func outcome(name: String) -> Outcome? {
        switch phase {
        case _ where phase.running: nil
        case .done:
            Outcome(symbol: "checkmark.circle.fill", tone: .good, title: restore ? "Factory Firmware Restored" : "Firmware Installed",
                    message: "Your \(name) restarted and confirmed its new firmware.", button: "Done")
        case .cancelled:
            Outcome(symbol: "xmark.circle", tone: .neutral, title: "Update Cancelled", message: "Nothing was changed on your \(name).")
        case .failed where touched:
            Outcome(symbol: "exclamationmark.triangle.fill", tone: .bad, title: "Update Interrupted",
                    message: "\(message) Some firmware was already sent, so don’t start again right away. Keep your \(name) connected and check whether it still works.",
                    log: log)
        case .failed:
            Outcome(symbol: "exclamationmark.triangle", tone: .warning, title: "Update Didn’t Start",
                    message: "\(message) Nothing was changed on your \(name), so it’s safe to try again.")
        default:
            Outcome(symbol: "info.circle", tone: .neutral, title: "No Update Running", message: "Go back to choose a device.")
        }
    }
}
