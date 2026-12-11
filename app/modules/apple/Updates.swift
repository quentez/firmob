// Updates of Firmob itself. Sparkle checks, downloads, verifies and installs them; the bar at the
// bottom of the device list is its whole interface, in place of Sparkle's windows.
import AppKit
import Sparkle

@MainActor
final class Updates: NSObject, SPUUserDriver {
    /// "" (nothing to say), available, downloading, installing or failed.
    private(set) var phase = "" { didSet { changed() } }
    private var version = ""
    private var progress = 0.0
    private var message = ""
    var state: [String: Any] { ["phase": phase, "version": version, "progress": progress, "message": message] }

    private let changed: () -> Void
    /// Whether firmware is being installed: Firmob must not restart then.
    private let busy: () -> Bool
    private var updater: SPUUpdater?
    private var answer: ((SPUUserUpdateChoice) -> Void)?
    private var restart: ((SPUUserUpdateChoice) -> Void)?
    /// The person has pressed the button, so an update that is found installs at once.
    private var accepted = false
    private var expected = 0.0, received = 0.0

    init(changed: @escaping () -> Void, busy: @escaping () -> Bool) {
        self.changed = changed
        self.busy = busy
        super.init()
    }

    func start() {
        let updater = SPUUpdater(hostBundle: .main, applicationBundle: .main, userDriver: self, delegate: nil)
        do { try updater.start() } catch { return NSLog("Firmob can't update itself: \(error)") }
        self.updater = updater
        updater.checkForUpdatesInBackground()
    }

    /// The bar's button.
    func install() {
        guard phase == "available" || phase == "failed" else { return }
        accepted = true
        progress = 0
        phase = "downloading"
        if let answer {
            self.answer = nil
            answer(.install)
        } else {
            updater?.checkForUpdates()
        }
    }

    /// Restarts into the update that is ready, once no firmware is being installed.
    func restartIfReady() {
        guard let restart, !busy() else { return }
        self.restart = nil
        restart(.install)
    }

    // MARK: SPUUserDriver

    func showUpdateFound(with item: SUAppcastItem, state: SPUUserUpdateState, reply: @escaping (SPUUserUpdateChoice) -> Void) {
        version = item.displayVersionString
        if item.isInformationOnlyUpdate { return reply(.dismiss) }
        if accepted { return reply(.install) }
        answer = reply
        phase = "available"
    }
    func showDownloadInitiated(cancellation: @escaping () -> Void) {
        (expected, received, progress) = (0, 0, 0)
        phase = "downloading"
    }
    func showDownloadDidReceiveExpectedContentLength(_ length: UInt64) { expected = Double(length) }
    func showDownloadDidReceiveData(ofLength length: UInt64) {
        received += Double(length)
        guard expected > 0 else { return }
        let percent = (min(received / expected, 1) * 100).rounded() / 100
        guard percent != progress else { return }
        progress = percent
        changed()
    }
    func showDownloadDidStartExtractingUpdate() { phase = "installing" }
    func showExtractionReceivedProgress(_ progress: Double) {}
    func showReady(toInstallAndRelaunch reply: @escaping (SPUUserUpdateChoice) -> Void) {
        phase = "installing"
        restart = reply
        restartIfReady()
    }
    func showInstallingUpdate(withApplicationTerminated terminated: Bool, retryTerminatingApplication: @escaping () -> Void) {
        phase = "installing"
    }
    func showUpdateInstalledAndRelaunched(_ relaunched: Bool, acknowledgement: @escaping () -> Void) { acknowledgement() }

    // Sparkle reports errors only for what a person asked for: a failed check at launch stays silent.
    func showUpdaterError(_ error: any Error, acknowledgement: @escaping () -> Void) {
        acknowledgement()
        accepted = false
        message = error.localizedDescription
        phase = "failed"
    }
    func showUpdateNotFoundWithError(_ error: any Error, acknowledgement: @escaping () -> Void) {
        acknowledgement()
        accepted = false
        phase = ""
    }
    /// Sparkle is finished, for whatever reason.
    func dismissUpdateInstallation() {
        (answer, restart) = (nil, nil)
        accepted = false
        if phase != "failed", phase != "" { phase = "" }
    }

    // app.json turns automatic checks on, so Sparkle has no need to ask.
    func show(_ request: SPUUpdatePermissionRequest, reply: @escaping (SUUpdatePermissionResponse) -> Void) {
        reply(SUUpdatePermissionResponse(automaticUpdateChecks: true, sendSystemProfile: false))
    }
    func showUserInitiatedUpdateCheck(cancellation: @escaping () -> Void) {}
    func showUpdateReleaseNotes(with downloadData: SPUDownloadData) {}
    func showUpdateReleaseNotesFailedToDownloadWithError(_ error: any Error) {}
    func showUpdateInFocus() {}
}
