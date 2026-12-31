// Firmob's three pages: the devices, one device, and an update's progress. They know no device:
// everything shown comes from the engine.
import SwiftUI

/// Critically damped, as macOS moves things: no bounce, settled in about 0.4 s.
let flight = Animation.interpolatingSpring(mass: 1, stiffness: 322, damping: 36)
let fade = Animation.easeOut(duration: 0.22)
/// Cards and panels.
let well = Color.primary.opacity(0.05)

public struct RootView: View {
    @Bindable var model: AppModel
    /// Where each page keeps its photos, in this view's space. (`State` itself: without Xcode,
    /// the `@State` macro can't expand.)
    private let places = State(initialValue: [String: CGRect]())
    /// The photo in flight: where it lifted from, where it goes, and how far along it is. Position
    /// and size both follow `progress`, so they move on one curve whatever the places do.
    private let from = State(initialValue: CGRect?.none)
    private let to = State(initialValue: CGRect?.none)
    private let progress = State(initialValue: 0.0)

    public init(model: AppModel) { self.model = model }

    public var body: some View {
        ZStack {
            ForEach(Array(model.stack.enumerated()), id: \.element) { index, route in
                page(route, front: index == model.stack.count - 1)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(.background)
                    .zIndex(Double(index))
                    .transition(.identity)
            }
        }
        .onPreferenceChange(Places.self) { places.wrappedValue = $0 }
        // A page just opened is measured a moment after it appears: the flight starts then.
        .onChange(of: target) { _, place in
            guard model.featured != nil else {
                (from.wrappedValue, to.wrappedValue, progress.wrappedValue) = (nil, nil, 0)
                return
            }
            guard let place else { return }
            guard let start = from.wrappedValue else {
                from.wrappedValue = place // Lifted: it starts where it is.
                return
            }
            let started = to.wrappedValue != nil
            to.wrappedValue = place // Should the place move as it flies, it lands there all the same.
            if !started, place != start {
                withAnimation(flight) { progress.wrappedValue = 1 }
            }
        }
        .overlay {
            // The photo in flight: one view, so nothing doubles or cross-fades. Places are in the
            // window's space: a device page's title bar is taller, with its back button, so the
            // pages move down as one opens, and the photo must stay put while they do.
            GeometryReader { space in
                if let id = model.featured, let d = model.device(id), let start = from.wrappedValue ?? target {
                    Photo(plugin: d.plugin)
                        .modifier(Flight(progress: progress.wrappedValue, from: start, to: to.wrappedValue ?? start,
                                         layer: space.frame(in: .global).origin))
                        .transition(.identity)
                }
            }
            .allowsHitTesting(false)
        }
        .frame(width: 560, height: 520)
        .onAppear(perform: rehearse)
        .navigationTitle(title)
        .toolbar {
            if model.stack.count > 1 {
                ToolbarItem(placement: .navigation) {
                    Button(action: back) { Image(systemName: "chevron.backward") }
                        .help("Back")
                        .disabled(model.held)
                        .keyboardShortcut("[", modifiers: .command)
                }
            }
        }
        .alert(model.aim?.title ?? "", isPresented: Binding { model.aim != nil } set: { if !$0 { model.aim = nil } },
               presenting: model.aim) { aim in
            Button(aim.button) { model.begin(aim) }
            Button("Cancel", role: .cancel) {}
        } message: { aim in
            Text(aim.message)
        }
    }

    private var title: String {
        switch model.top {
        case .devices: "Firmob"
        case .device(let id): model.device(id)?.name ?? "Device"
        case .update: model.job.title
        }
    }

    /// FIRMOB_REHEARSE=1, with pretend devices: opens the first device and comes back, to look at
    /// the flight without touching anything.
    private func rehearse() {
        guard ProcessInfo.processInfo.environment["FIRMOB_REHEARSE"] == "1", let d = model.shown.first else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 3) {
            model.lift(d.id)
            DispatchQueue.main.async { model.open(d) }
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 5, execute: back)
    }

    /// Where the photo in flight goes, once that place is measured.
    private var target: CGRect? {
        model.featured.flatMap { places.wrappedValue[place(of: $0)] }
    }

    /// Where the photo in flight goes, on the page in front.
    private func place(of id: String) -> String {
        model.top == .devices ? "list-\(id)" : "detail-\(id)"
    }

    private func back() {
        if let id = model.photo { model.lift(id) }
        DispatchQueue.main.async { model.back() }
    }

    @ViewBuilder private func page(_ route: Route, front: Bool) -> some View {
        switch route {
        case .devices: DeviceList(model: model, front: front)
        case .device(let id):
            if let d = model.device(id) {
                DeviceDetail(model: model, d: d)
            }
        case .update(let id): UpdateProgress(model: model, device: model.device(id))
        }
    }
}

/// A product photo, on white in dark mode too. Its padding and corners scale with it, so that
/// it keeps its proportions as it flies between pages.
struct Photo: View {
    let plugin: String

    var body: some View {
        GeometryReader { space in
            let scale = space.size.width / 168
            image
                .resizable()
                .scaledToFit()
                .foregroundStyle(Color.gray) // The stand-in symbol, when a device has no photo.
                .padding(8 * scale)
                .frame(width: space.size.width, height: space.size.height)
                .background(.white)
                .clipShape(RoundedRectangle(cornerRadius: 8 * scale))
        }
    }

    private var image: Image {
        guard let picture = Self.picture(plugin) else { return Image(systemName: "hifispeaker") }
        return Image(nsImage: picture)
    }

    /// Read once: a picture read again is new content to SwiftUI, which cross-fades the two
    /// while the photo flies.
    @MainActor private static var pictures: [String: NSImage] = [:]
    @MainActor private static func picture(_ plugin: String) -> NSImage? {
        if let picture = pictures[plugin] { return picture }
        let url = Bundle.main.url(forResource: plugin, withExtension: "png", subdirectory: "devices")
        let picture = url.flatMap(NSImage.init(contentsOf:))
        pictures[plugin] = picture
        return picture
    }
}

/// The photo in flight's frame, `progress` of the way from one place to the other.
struct Flight: ViewModifier, @preconcurrency Animatable {
    var progress: Double
    let from: CGRect
    let to: CGRect
    /// Where the layer that draws it is, in the window.
    let layer: CGPoint

    var animatableData: Double {
        get { progress }
        set { progress = newValue }
    }

    func body(content: Content) -> some View {
        let mix = { (a: CGFloat, b: CGFloat) in a + (b - a) * progress }
        content
            .frame(width: mix(from.width, to.width), height: mix(from.height, to.height))
            .offset(x: mix(from.minX, to.minX) - layer.x, y: mix(from.minY, to.minY) - layer.y)
    }
}

/// Where each page keeps its photos in the window, by "list-<id>" and "detail-<id>".
struct Places: PreferenceKey {
    static let defaultValue: [String: CGRect] = [:]
    static func reduce(value: inout [String: CGRect], nextValue: () -> [String: CGRect]) {
        value.merge(nextValue()) { $1 }
    }
}

extension View {
    /// Reports this view's frame as the place `key` keeps for a photo.
    func place(_ key: String) -> some View {
        background(GeometryReader { space in
            Color.clear.preference(key: Places.self, value: [key: space.frame(in: .global)])
        })
    }
}

struct DeviceList: View {
    @Bindable var model: AppModel
    let front: Bool

    var body: some View {
        let devices = model.shown
        VStack(spacing: 0) {
            HStack {
                Text("Choose a device to update").font(.title3.weight(.semibold))
                Spacer()
                Toggle("Connected only", isOn: $model.connectedOnly).toggleStyle(.checkbox)
            }
            .padding(.horizontal, 24)
            .padding(.top, 20)
            .padding(.bottom, 16)
            .opacity(front ? 1 : 0)

            if !model.state.ready {
                ProgressView("Looking for devices…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if devices.isEmpty {
                ContentUnavailableView("No Devices Connected", systemImage: "cable.connector",
                                       description: Text("Connect a supported device by USB and turn it on."))
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .padding(.bottom, 36)
            } else {
                GeometryReader { space in
                    // A sole device fills the available space. Multiple units use compact rows.
                    let height = devices.count == 1 ? max(0, space.size.height - 24) : nil
                    ScrollView {
                        VStack(spacing: 12) {
                            ForEach(devices) { d in
                                Button {
                                    model.lift(d.id)
                                    DispatchQueue.main.async { model.open(d) }
                                } label: { card(d, minimumHeight: height) }
                                    .buttonStyle(.plain)
                            }
                        }
                        .padding(.horizontal, 24)
                        .padding(.bottom, 24)
                    }
                    .scrollBounceBehavior(.basedOnSize)
                }
            }
            if model.update.phase != .none {
                UpdateBar(update: model.update, install: model.updateApp)
            }
        }
        .animation(fade, value: front)
    }

    private func card(_ d: Device, minimumHeight: CGFloat?) -> some View {
        let single = minimumHeight != nil
        let width: CGFloat = single ? 231 : 126
        let status: Color = !d.connected ? .secondary.opacity(0.5) : d.error.isEmpty ? .green : .orange
        let layout = single ? AnyLayout(VStackLayout(spacing: 20)) : AnyLayout(HStackLayout(spacing: 18))
        return layout {
            ZStack {
                // RootView draws the featured one, above the pages.
                if d.id != model.featured {
                    Photo(plugin: d.plugin)
                }
            }
            .frame(width: width, height: width * 136 / 168)
            .place("list-\(d.id)")
            VStack(alignment: single ? .center : .leading, spacing: 4) {
                Text(d.name).font(single ? .title.weight(.semibold) : .title2.weight(.semibold))
                Text("\(d.vendor) \(d.model)").foregroundStyle(.secondary)
                HStack(spacing: 6) {
                    Circle().fill(status).frame(width: 8, height: 8)
                    Text(d.connected ? "Connected" : "Not connected")
                }
                .padding(.top, 8)
                if d.connected {
                    Text(d.summary).font(.callout).foregroundStyle(.secondary)
                }
            }
            .multilineTextAlignment(single ? .center : .leading)
            .frame(maxWidth: .infinity, minHeight: single ? 96 : nil, alignment: single ? .top : .leading)
            .opacity(front ? 1 : 0)
        }
        .padding(.trailing, single ? 0 : 28)
        .padding(.vertical, single ? 20 : 12)
        .padding(.horizontal, 12)
        .frame(minHeight: minimumHeight)
        .overlay(alignment: .trailing) {
            Image(systemName: "chevron.forward")
                .fontWeight(.semibold)
                .foregroundStyle(.tertiary)
                .padding(.trailing, 18)
        }
        .background(well, in: RoundedRectangle(cornerRadius: 20))
        .contentShape(RoundedRectangle(cornerRadius: 20))
    }
}

struct DeviceDetail: View {
    let model: AppModel
    let d: Device
    /// Whether its words have faded in. (`State` itself: without Xcode, the `@State` macro can't expand.)
    private let appeared = State(initialValue: false)
    private var shown: Bool { appeared.wrappedValue }

    var body: some View {
        let reason = model.reason(d)
        VStack(spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    HStack(spacing: 28) {
                        ZStack {
                            if model.featured != d.id {
                                Photo(plugin: d.plugin)
                            }
                        }
                        .frame(width: 252, height: 204)
                        .place("detail-\(d.id)")
                        VStack(alignment: .leading, spacing: 20) {
                            fact("Current firmware", d.installed, d.kind)
                            fact("Custom firmware", d.offered, d.customName)
                        }
                        .opacity(shown ? 1 : 0)
                    }
                    VStack(alignment: .leading, spacing: 12) {
                        Text("What it improves").font(.headline)
                        ForEach(d.improvements, id: \.self) { line in
                            HStack(alignment: .firstTextBaseline, spacing: 10) {
                                Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
                                Text(line).textSelection(.enabled)
                            }
                        }
                    }
                    .padding(20)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(well, in: RoundedRectangle(cornerRadius: 16))
                    .opacity(shown ? 1 : 0)

                    if !d.caution.isEmpty {
                        HStack(alignment: .firstTextBaseline, spacing: 10) {
                            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                            Text(d.caution).foregroundStyle(.secondary)
                        }
                        .opacity(shown ? 1 : 0)
                    }
                    if !reason.isEmpty {
                        Text(reason).font(.callout).foregroundStyle(.secondary)
                            .opacity(shown ? 1 : 0)
                    }
                }
                .padding(.horizontal, 24)
                .padding(.top, 24)
                .padding(.bottom, 16)
            }
            .scrollBounceBehavior(.basedOnSize)
            HStack {
                Button("Revert to Factory") { model.ask(.restore, d) }
                Spacer()
                Button(d.flashLabel) { model.ask(.flash, d) }
                    .buttonStyle(.borderedProminent)
            }
            .disabled(!reason.isEmpty)
            .controlSize(.large)
            .padding(.horizontal, 24)
            .padding(.vertical, 16)
            .overlay(alignment: .top) { Divider() }
            .opacity(shown ? 1 : 0)
        }
        .onAppear { withAnimation(fade) { appeared.wrappedValue = true } }
    }

    private func fact(_ label: String, _ value: String, _ note: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label).font(.callout).foregroundStyle(.secondary)
            Text(value).font(.title2.weight(.semibold)).monospacedDigit().textSelection(.enabled)
            if !note.isEmpty {
                Text(note).foregroundStyle(.secondary)
            }
        }
    }
}

struct UpdateBar: View {
    let update: AppUpdate
    let install: () -> Void

    var body: some View {
        HStack(spacing: 16) {
            VStack(alignment: .leading, spacing: 4) {
                Text(update.headline).fontWeight(.semibold)
                if update.phase == .failed {
                    Text(update.message).font(.callout).foregroundStyle(.secondary)
                }
            }
            Spacer(minLength: 0)
            switch update.phase {
            case .available, .failed:
                Button(update.phase == .failed ? "Try Again" : "Download and Update", action: install)
                    .buttonStyle(.borderedProminent)
                    .controlSize(.large)
                    .fixedSize()
            case .downloading:
                ProgressView(value: update.progress).frame(width: 160)
            default:
                ProgressView().controlSize(.small)
            }
        }
        .padding(.horizontal, 24)
        .padding(.vertical, 14)
        .frame(minHeight: 64)
        .background(well)
        .overlay(alignment: .top) { Divider() }
    }
}

struct UpdateProgress: View {
    let model: AppModel
    let device: Device?

    var body: some View {
        let job = model.job
        let name = device?.name ?? "device"
        Group {
            if let outcome = job.outcome(name: name) {
                GeometryReader { space in
                    ScrollView {
                        OutcomeView(outcome: outcome) { withAnimation(flight) { model.finish() } }
                            .multilineTextAlignment(.center)
                            .frame(maxWidth: .infinity, minHeight: space.size.height)
                    }
                    .scrollBounceBehavior(.basedOnSize)
                }
            } else {
                VStack(alignment: .leading, spacing: 24) {
                    HStack(spacing: 16) {
                        VStack(alignment: .leading, spacing: 8) {
                            if let device {
                                Text(device.name).font(.headline).foregroundStyle(.secondary)
                            }
                            Text(job.headline).font(.title.weight(.semibold))
                            HStack(spacing: 10) {
                                if job.phase == .writing {
                                    ProgressView(value: job.progress).frame(width: 212)
                                    Text(job.percent).monospacedDigit()
                                } else {
                                    ProgressView().controlSize(.small)
                                    Text(job.detail(name: name)).foregroundStyle(.secondary)
                                }
                            }
                            .frame(minHeight: 20)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        if let device {
                            Photo(plugin: device.plugin).frame(width: 126, height: 102)
                        }
                    }

                    VStack(alignment: .leading, spacing: 0) {
                        ForEach(Array(["Prepare", "Authorize", "Install", "Restart and verify"].enumerated()), id: \.offset) { index, label in
                            if index > 0 { Divider().padding(.leading, 30) }
                            Step(label: label, index: index, at: job.phase.stage)
                                .frame(minHeight: 50)
                        }
                    }
                    .padding(.horizontal, 20)
                    .padding(.vertical, 4)
                    .background(well, in: RoundedRectangle(cornerRadius: 16))

                    HStack(spacing: 12) {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .foregroundStyle(.orange)
                            .frame(width: 18)
                        Text("Keep the power and USB connected.").foregroundStyle(.secondary)
                    }
                    .padding(.horizontal, 20)
                }
            }
        }
        .padding(32)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

struct Step: View {
    let label: String
    let index: Int
    let at: Int

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: at > index ? "checkmark.circle.fill" : at == index ? "circle.inset.filled" : "circle")
                .font(.system(size: 15))
                .foregroundStyle(at > index ? Color.green : at == index ? Color.accentColor : Color.secondary.opacity(0.55))
                .frame(width: 18)
            Text(label)
                .foregroundStyle(at >= index ? Color.primary : Color.secondary)
                .fontWeight(at == index ? .semibold : .regular)
        }
    }
}

struct OutcomeView: View {
    let outcome: Outcome
    let finish: () -> Void

    var body: some View {
        VStack(spacing: 20) {
            Image(systemName: outcome.symbol).font(.system(size: 60)).foregroundStyle(tint)
            VStack(spacing: 8) {
                Text(outcome.title).font(.title.weight(.semibold))
                Text(outcome.message)
                    .lineSpacing(2)
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
            }
            if !outcome.log.isEmpty {
                Text("Log: \(outcome.log)")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
                    .padding(12)
                    .background(well, in: RoundedRectangle(cornerRadius: 12))
            }
            Button(action: finish) {
                Text(outcome.button).frame(minWidth: 64)
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.large)
            .keyboardShortcut(.defaultAction)
        }
        .frame(maxWidth: 400)
    }

    private var tint: Color {
        switch outcome.tone {
        case .good: .green
        case .neutral: .secondary
        case .bad: .red
        case .warning: .orange
        }
    }
}
