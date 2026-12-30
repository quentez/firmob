// The screens' logic, over the pretend engine: no test reaches a real device.
import Testing
@testable import FirmobKit

/// Time, moved by hand.
@MainActor
final class Clock {
    private var now = 0
    private var due: [(at: Int, step: @MainActor () -> Void)] = []

    func after(_ ms: Int, _ step: @escaping @MainActor () -> Void) { due.append((now + ms, step)) }
    func advance(_ ms: Int) {
        now += ms
        while let index = due.indices.filter({ due[$0].at <= now }).min(by: { due[$0].at < due[$1].at }) {
            due.remove(at: index).step()
        }
    }
}

@MainActor
struct AppModelTests {
    let clock = Clock()
    let model: AppModel

    init() {
        let engine = PretendEngine(), updates = PretendUpdates()
        engine.after = clock.after
        updates.after = clock.after
        model = AppModel(engine: engine, updater: updates)
    }

    func device(_ id: String) -> Device { model.device(id)! }

    @Test func theListFiltersToConnectedDevices() {
        #expect(model.shown.map(\.id) == ["good", "bad", "away"])
        model.connectedOnly = true
        #expect(model.shown.map(\.id) == ["good", "bad"])
    }

    @Test func aDeviceThatIsNotConnectedCannotBeUpdated() {
        let away = device("away")
        #expect(away.installed == "Not connected")
        #expect(model.reason(away) == away.hint)
        model.ask(.flash, away)
        #expect(model.aim == nil)
    }

    @Test func cancellingTheConfirmationStartsNothing() {
        model.open(device("good"))
        #expect(device("good").kind == "Factory")
        #expect(device("good").flashLabel == "Flash Custom Firmware")
        model.ask(.flash, device("good"))
        #expect(model.aim?.message.contains("serial number SN-good") == true)
        model.aim = nil
        clock.advance(5000)
        #expect(model.job.phase == .idle)
        #expect(model.top == .device("good"))
    }

    @Test func flashThenDone() throws {
        model.open(device("good"))
        model.ask(.flash, device("good"))
        model.begin(try #require(model.aim))
        #expect(model.top == .update("good"))
        #expect(model.job.headline == "Preparing firmware…")
        clock.advance(2100)
        #expect(model.job.headline == "Installing firmware…")
        #expect(model.job.percent == "42%")
        #expect(model.held)
        model.back()
        #expect(model.top == .update("good"))
        #expect(model.reason(device("bad")) == "An update is already running.")
        clock.advance(2100)
        #expect(model.job.outcome(name: "Good Speaker")?.title == "Firmware Installed")
        model.finish()
        #expect(model.top == .device("good"))
        #expect(device("good").kind == "Better volume")
        #expect(device("good").flashLabel == "Flash Again")
    }

    @Test func anOlderCustomVersionIsNotFlashedAgain() {
        #expect(device("bad").installed == "1.0")
        #expect(device("bad").kind == "Better volume")
        #expect(device("bad").flashLabel == "Flash Custom Firmware")
        #expect(device("bad").summary == "Firmware 1.0 · Better volume")
    }

    @Test func aFailureMidwayWarnsAgainstTryingAgain() throws {
        model.ask(.flash, device("bad"))
        model.begin(try #require(model.aim))
        clock.advance(3100)
        let outcome = try #require(model.job.outcome(name: "Bad Speaker"))
        #expect(outcome.title == "Update Interrupted")
        #expect(outcome.log == "/tmp/test.log")
        #expect(!model.held)
    }

    @Test func decliningThePasswordChangesNothing() throws {
        model.ask(.restore, device("bad"))
        #expect(model.aim?.title == "Revert Bad Speaker to Factory Firmware?")
        model.begin(try #require(model.aim))
        #expect(model.job.title == "Factory Firmware")
        clock.advance(2100)
        #expect(model.job.outcome(name: "Bad Speaker")?.title == "Update Cancelled")
    }

    @Test func noUpdateRunningSaysSo() {
        #expect(Job().outcome(name: "x")?.title == "No Update Running")
    }

    @Test func theBarOffersAnUpdateOfTheAppAndRecoversWhenItFails() {
        #expect(model.update.headline == "Firmob 9.9 is available")
        model.updateApp()
        clock.advance(1100)
        #expect(model.update.headline == "Downloading Firmob 9.9…")
        clock.advance(1100)
        #expect(model.update.message == "The network connection was lost.")
        model.updateApp()
        clock.advance(2100)
        #expect(model.update.headline == "Installing. Firmob will restart in a moment.")
        #expect(model.reason(device("good")) == "An update is already running.")
    }

    @Test func theEngineStateDecodes() throws {
        let json = #"{"ready":true,"devices":[{"id":"creative-xf1","plugin":"creative-xf1","name":"XF1","vendor":"Creative","model":"XF1","image":"x","customName":"c","offered":"1","improvements":["a"],"caution":"","hint":"h","connected":true,"serial":"S","version":"1","custom":true,"error":""}],"job":{"deviceId":"","action":"","phase":"writing","progress":0.5,"status":"","message":"","touched":true,"log":""}}"#
        let state = try JSONDecoder().decode(EngineState.self, from: Data(json.utf8))
        #expect(state.devices.first?.flashLabel == "Flash Again")
        #expect(state.job.phase == .writing)
    }
}

import Foundation
