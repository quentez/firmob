// Updates of Firmob itself. Sparkle checks, downloads, verifies and installs them; the bar at the
// bottom of the device list is its whole interface, in place of Sparkle's windows.
import AppKit
import Sparkle

@MainActor
public protocol Updater: AnyObject {
    var update: AppUpdate { get }
    /// Called whenever `update` may differ.
    var changed: () -> Void { get set }
    /// Whether firmware is being installed: Firmob must not restart then.
    var busy: () -> Bool { get set }
    /// The bar's button.
    func install()
    /// Restarts into the update that is ready, once nothing is busy.
    func restartIfReady()
}

@MainActor
public final class SparkleUpdates: NSObject, Updater, SPUUserDriver {
    public var update: AppUpdate { AppUpdate(phase: phase, version: version, progress: progress, message: message) }
    private var phase = AppUpdate.Phase.none { didSet { changed() } }
    private var version = ""
    private var progress = 0.0
    private var message = ""

    public var changed: () -> Void = {}
    public var busy: () -> Bool = { false }
    private var updater: SPUUpdater?
    private var answer: ((SPUUserUpdateChoice) -> Void)?
    private var restart: ((SPUUserUpdateChoice) -> Void)?
    /// The person has pressed the button, so an update that is found installs at once.
    private var accepted = false
    private var expected = 0.0, received = 0.0

    override public init() { super.init() }

    /// Checks once, in the background. Sparkle checks again each day.
    public func start() {
        let updater = SPUUpdater(hostBundle: .main, applicationBundle: .main, userDriver: self, delegate: nil)
        do { try updater.start() } catch { return NSLog("Firmob can't update itself: \(error)") }
        self.updater = updater
        updater.checkForUpdatesInBackground()
    }

    /// The bar's button.
    public func install() {
        guard phase == .available || phase == .failed else { return }
        accepted = true
        progress = 0
        phase = .downloading
        if let answer {
            self.answer = nil
            answer(.install)
        } else {
            updater?.checkForUpdates()
        }
    }

    /// Restarts into the update that is ready, once no firmware is being installed.
    public func restartIfReady() {
        guard let restart, !busy() else { return }
        self.restart = nil
        restart(.install)
    }

    // MARK: SPUUserDriver

    public func showUpdateFound(with item: SUAppcastItem, state: SPUUserUpdateState, reply: @escaping (SPUUserUpdateChoice) -> Void) {
        version = item.displayVersionString
        if item.isInformationOnlyUpdate { return reply(.dismiss) }
        if accepted { return reply(.install) }
        answer = reply
        phase = .available
    }
    public func showDownloadInitiated(cancellation: @escaping () -> Void) {
        (expected, received, progress) = (0, 0, 0)
        phase = .downloading
    }
    public func showDownloadDidReceiveExpectedContentLength(_ length: UInt64) { expected = Double(length) }
    public func showDownloadDidReceiveData(ofLength length: UInt64) {
        received += Double(length)
        guard expected > 0 else { return }
        let percent = (min(received / expected, 1) * 100).rounded() / 100
        guard percent != progress else { return }
        progress = percent
        changed()
    }
    public func showDownloadDidStartExtractingUpdate() { phase = .installing }
    public func showExtractionReceivedProgress(_ progress: Double) {}
    public func showReady(toInstallAndRelaunch reply: @escaping (SPUUserUpdateChoice) -> Void) {
        phase = .installing
        restart = reply
        restartIfReady()
    }
    public func showInstallingUpdate(withApplicationTerminated terminated: Bool, retryTerminatingApplication: @escaping () -> Void) {
        phase = .installing
    }
    public func showUpdateInstalledAndRelaunched(_ relaunched: Bool, acknowledgement: @escaping () -> Void) { acknowledgement() }

    // Sparkle reports errors only for what a person asked for: a failed check at launch stays silent.
    public func showUpdaterError(_ error: any Error, acknowledgement: @escaping () -> Void) {
        acknowledgement()
        accepted = false
        message = error.localizedDescription
        phase = .failed
    }
    public func showUpdateNotFoundWithError(_ error: any Error, acknowledgement: @escaping () -> Void) {
        acknowledgement()
        accepted = false
        phase = .none
    }
    /// Sparkle is finished, for whatever reason.
    public func dismissUpdateInstallation() {
        (answer, restart) = (nil, nil)
        accepted = false
        if phase != .failed, phase != .none { phase = .none }
    }

    // Info.plist turns automatic checks on, so Sparkle has no need to ask.
    public func show(_ request: SPUUpdatePermissionRequest, reply: @escaping (SUUpdatePermissionResponse) -> Void) {
        reply(SUUpdatePermissionResponse(automaticUpdateChecks: true, sendSystemProfile: false))
    }
    public func showUserInitiatedUpdateCheck(cancellation: @escaping () -> Void) {}
    public func showUpdateReleaseNotes(with downloadData: SPUDownloadData) {}
    public func showUpdateReleaseNotesFailedToDownloadWithError(_ error: any Error) {}
    public func showUpdateInFocus() {}
}
