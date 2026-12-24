import XCTest

@MainActor
final class UpdatesTests: XCTestCase {
    private var defaults: UserDefaults!
    private let suite = "UpdatesTests"

    override func setUp() async throws {
        defaults = UserDefaults(suiteName: suite)
        defaults.removePersistentDomain(forName: suite)
    }

    override func tearDown() async throws {
        defaults.removePersistentDomain(forName: suite)
    }

    private func updates(
        has version: String = "0.2.0", system: String = "15.6.1",
        answer: String? = #"{"version":"0.10.0","macOS":"15.0"}"#
    ) -> Updates {
        Updates(version: version, system: system, defaults: defaults) {
            guard let answer else { throw URLError(.notConnectedToInternet) }
            return Data(answer.utf8)
        }
    }

    private let newest = Release(version: "0.10.0", macOS: "15.0")

    func testAnswersWhenAsked() async {
        let cases: [(Updates, Updates.State)] = [
            (updates(), .available(newest)),
            (updates(has: "0.10"), .current),
            (updates(has: "1.0.0"), .current),
            (updates(system: "14.9"), .needsNewerSystem(newest)),
            (updates(answer: nil), .failed),
            (updates(answer: "<html>"), .failed),
            (updates(answer: #"{"version":"0.3.0-beta","macOS":"15.0"}"#), .failed),
            (updates(answer: #"{"version":"","macOS":"15.0"}"#), .failed),
            (updates(answer: #"{"version":"1.2.3.4","macOS":"15.0"}"#), .failed),
        ]
        for (updates, expected) in cases {
            await updates.check()
            XCTAssertEqual(updates.state, expected)
        }
    }

    func testAsksForPermissionOnceOnTheSecondLaunch() async {
        var shown: [Bool] = []
        for _ in 0..<4 {
            let updates = updates()
            shown.append(await updates.launched())
            if shown.last == true { XCTAssertEqual(updates.state, .asking) }
        }
        XCTAssertEqual(shown, [false, true, false, false])
    }

    func testNeverLooksAfterANo() async {
        updates().isAutomatic = false
        let updates = Updates(version: "0.2.0", system: "15.0", defaults: defaults) {
            XCTFail("looked without permission")
            return Data()
        }
        for _ in 0..<3 {
            let shown = await updates.launched()
            XCTAssertFalse(shown)
        }
    }

    func testMentionsEachVersionOnceAndLooksWeekly() async {
        updates().isAutomatic = true
        let start = Date(timeIntervalSinceReferenceDate: 0)
        let day: TimeInterval = 86_400
        let later = #"{"version":"0.11.0","macOS":"15.0"}"#
        // Failing doesn't count as having looked.
        var shown = await updates(answer: nil).launched(at: start)
        XCTAssertFalse(shown)
        shown = await updates().launched(at: start)
        XCTAssertTrue(shown)
        shown = await updates(answer: later).launched(at: start + 6 * day)
        XCTAssertFalse(shown, "less than a week")
        shown = await updates().launched(at: start + 7 * day)
        XCTAssertFalse(shown, "already mentioned")
        shown = await updates(answer: later).launched(at: start + 14 * day)
        XCTAssertTrue(shown)
        shown = await updates(system: "14.0", answer: #"{"version":"1.0","macOS":"15.0"}"#).launched(at: start + 21 * day)
        XCTAssertFalse(shown, "can't run it")
    }
}
