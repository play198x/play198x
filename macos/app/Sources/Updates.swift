import AppKit
import Observation
import SwiftUI

/// The newest version, as the website's `mac.json` gives it.
struct Release: Decodable, Equatable {
    let version: String
    /// The oldest macOS it runs on.
    let macOS: String
}

/// Tells the reader about a newer version. It never downloads or installs one.
@MainActor @Observable
final class Updates {
    enum State: Equatable {
        /// Whether to look without being asked.
        case asking
        case checking
        case current
        case available(Release)
        /// There is a newer version, but this Mac can't run it.
        case needsNewerSystem(Release)
        case failed
    }

    static let page = URL(string: "https://play198x.github.io/#mac")!
    nonisolated private static let source = URL(string: "https://play198x.github.io/mac.json")!
    private static let week: TimeInterval = 7 * 24 * 60 * 60

    private(set) var state = State.current
    /// Whether to look by itself, at most once a week. Off until the reader
    /// agrees.
    var isAutomatic: Bool {
        didSet { defaults.set(isAutomatic, forKey: "checksForUpdates") }
    }

    let version: String
    private let system: String
    private let defaults: UserDefaults
    private let fetch: @Sendable () async throws -> Data

    init(
        version: String = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "0",
        system: String = Updates.thisSystem,
        defaults: UserDefaults = .standard,
        fetch: @escaping @Sendable () async throws -> Data = Updates.download
    ) {
        self.version = version
        self.system = system
        self.defaults = defaults
        self.fetch = fetch
        isAutomatic = defaults.bool(forKey: "checksForUpdates")
    }

    /// Looks because the reader asked, so every answer is worth showing.
    func check() async {
        guard state != .checking else { return }
        state = .checking
        state = await answer()
    }

    /// Runs when the app opens, and returns whether there is something to show.
    /// It asks permission once, and not the first time, when the reader has only
    /// just met the app. It mentions each new version once.
    func launched(at now: Date = .now) async -> Bool {
        let launches = defaults.integer(forKey: "launches") + 1
        defaults.set(launches, forKey: "launches")
        if defaults.object(forKey: "checksForUpdates") == nil {
            guard launches >= 2, !defaults.bool(forKey: "askedAboutUpdates") else { return false }
            defaults.set(true, forKey: "askedAboutUpdates")
            state = .asking
            return true
        }
        let last = defaults.object(forKey: "lastUpdateCheck") as? Date ?? .distantPast
        // A clock that has gone backwards mustn't stop the checks.
        guard isAutomatic, abs(now.timeIntervalSince(last)) >= Self.week else { return false }
        let found = await answer()
        if found != .failed { defaults.set(now, forKey: "lastUpdateCheck") }
        guard case .available(let release) = found,
            defaults.string(forKey: "mentionedVersion") != release.version
        else { return false }
        defaults.set(release.version, forKey: "mentionedVersion")
        state = found
        return true
    }

    private func answer() async -> State {
        guard let data = try? await fetch(),
            let release = try? JSONDecoder().decode(Release.self, from: data),
            let newest = Self.numbers(release.version),
            let needed = Self.numbers(release.macOS),
            let mine = Self.numbers(version),
            let system = Self.numbers(system)
        else { return .failed }
        guard mine.lexicographicallyPrecedes(newest) else { return .current }
        return system.lexicographicallyPrecedes(needed) ? .needsNewerSystem(release) : .available(release)
    }

    /// `1.10` as `[1, 10, 0]`, or nil for anything that isn't a plain version.
    nonisolated static func numbers(_ version: String) -> [Int]? {
        let parts = version.split(separator: ".", omittingEmptySubsequences: false)
        let numbers = parts.compactMap { part in
            part.allSatisfy { $0.isASCII && $0.isNumber } ? Int(part) : nil
        }
        guard (1...3).contains(parts.count), numbers.count == parts.count else { return nil }
        return numbers + Array(repeating: 0, count: 3 - numbers.count)
    }

    nonisolated private static var thisSystem: String {
        let version = ProcessInfo.processInfo.operatingSystemVersion
        return "\(version.majorVersion).\(version.minorVersion).\(version.patchVersion)"
    }

    /// Asks with nothing but the address: no cookies, and not which version of
    /// the app or of macOS is asking.
    nonisolated private static func download() async throws -> Data {
        let settings = URLSessionConfiguration.ephemeral
        settings.httpAdditionalHeaders = ["User-Agent": "Play198x", "Accept-Language": "en"]
        settings.httpShouldSetCookies = false
        settings.requestCachePolicy = .reloadIgnoringLocalCacheData
        settings.timeoutIntervalForRequest = 15
        let session = URLSession(configuration: settings)
        defer { session.finishTasksAndInvalidate() }
        let (data, response) = try await session.data(from: source)
        guard (response as? HTTPURLResponse)?.statusCode == 200 else {
            throw URLError(.badServerResponse)
        }
        return data
    }
}

/// Shows the answer in a small window that doesn't stop a tune or a picture.
@MainActor
final class UpdateWindow: NSObject, NSApplicationDelegate {
    let updates = Updates()
    private var window: NSWindow?

    func applicationDidFinishLaunching(_ notification: Notification) {
        Task { if await updates.launched() { show() } }
    }

    func check() {
        Task { await updates.check() }
        show()
    }

    private func show() {
        if window == nil {
            let view = UpdateView(updates: updates) { [weak self] in self?.window?.close() }
            let window = NSWindow(contentViewController: NSHostingController(rootView: view))
            window.title = "Software Update"
            window.styleMask = [.titled, .closable]
            window.isReleasedWhenClosed = false
            window.isRestorable = false
            window.center()
            self.window = window
        }
        window?.makeKeyAndOrderFront(nil)
    }
}

struct UpdateView: View {
    let updates: Updates
    let close: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(.headline)
            Text(detail).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            HStack {
                Spacer()
                buttons
            }
            .padding(.top, 8)
        }
        .padding(20)
        .frame(width: 400)
    }

    private var title: String {
        switch updates.state {
        case .asking: "Look for new versions automatically?"
        case .checking: "Looking for a new version…"
        case .current: "You have the newest version"
        case .available(let release): "Play198x \(release.version) is available"
        case .needsNewerSystem(let release): "Play198x \(release.version) needs macOS \(release.macOS)"
        case .failed: "Couldn't look for a new version"
        }
    }

    private var detail: String {
        switch updates.state {
        case .asking:
            "Once a week, Play198x can ask its website for the newest version number. It sends nothing about you or your files. You can change this in the Play198x menu."
        case .checking: "Asking play198x.github.io."
        case .current: "This is Play198x \(updates.version)."
        case .available: "You have \(updates.version). Download the new one from the website, and replace this one in Applications."
        case .needsNewerSystem: "You can keep using \(updates.version), or update macOS first."
        case .failed: "Check your internet connection and try again."
        }
    }

    @ViewBuilder private var buttons: some View {
        switch updates.state {
        case .asking:
            Button("No") { answer(false) }
            Button("Yes") { answer(true) }.keyboardShortcut(.defaultAction)
        case .checking:
            Button("Cancel", action: close).keyboardShortcut(.cancelAction)
        case .available:
            Button("Not Now", action: close).keyboardShortcut(.cancelAction)
            Button("Open Website") {
                NSWorkspace.shared.open(Updates.page)
                close()
            }
            .keyboardShortcut(.defaultAction)
        case .current, .needsNewerSystem, .failed:
            Button("OK", action: close).keyboardShortcut(.defaultAction)
        }
    }

    private func answer(_ yes: Bool) {
        updates.isAutomatic = yes
        close()
    }
}
