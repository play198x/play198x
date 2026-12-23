import XCTest

final class FilmTests: XCTestCase {
    private static func chunk(_ name: String, _ body: [UInt8]) -> [UInt8] {
        Array(name.utf8) + withUnsafeBytes(of: UInt32(body.count).bigEndian, Array.init) + body
    }

    /// 16 by 2 in blue, then a yellow line on the top row, then one on the
    /// bottom row as well, each `jiffies` after the last.
    static func anim(jiffies: UInt8) -> Data {
        func frame(_ rows: [UInt8]) -> [UInt8] {
            var header = [UInt8](repeating: 0, count: 40)
            (header[0], header[17]) = (5, jiffies)
            // One run of bytes down each of the two columns.
            let column = [1, 0x80 | UInt8(rows.count)] + rows
            let delta = [0, 0, 0, 64] + [UInt8](repeating: 0, count: 60) + column + column
            return chunk("FORM", Array("ILBM".utf8) + chunk("ANHD", header) + chunk("DLTA", delta))
        }
        let first =
            Array("ILBM".utf8)
            + chunk("BMHD", [0, 16, 0, 2, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 10, 11, 1, 64, 1, 0])
            + chunk("CMAP", [0, 0, 255, 255, 255, 0])
            + chunk("BODY", [0, 0, 0, 0])
        return Data(
            chunk("FORM", Array("ANIM".utf8) + chunk("FORM", first) + frame([255, 0]) + frame([255, 255])))
    }

    @MainActor private static func open(jiffies: UInt8) throws -> FilmPlayer {
        guard case .film(let film) = try Media(data: anim(jiffies: jiffies), name: "test") else {
            throw OpenError(message: "not an animation")
        }
        return FilmPlayer(film: film)
    }

    /// Whether each row is yellow.
    private static func rows(_ picture: Picture?) throws -> [Bool] {
        let data = try XCTUnwrap(picture?.image.dataProvider?.data) as Data
        return [data[0] == 255, data[16 * 4] == 255]
    }

    @MainActor func testPlaysAtTheFilesSpeedAndLoops() throws {
        let player = try Self.open(jiffies: 6)
        XCTAssertEqual(player.frames, 3)
        XCTAssertTrue(player.setsSpeed)
        XCTAssertEqual(player.rate, 0)
        XCTAssertFalse(player.isPlaying)
        XCTAssertEqual(try Self.rows(player.picture), [false, false])
        let start = Date(timeIntervalSinceReferenceDate: 0)
        player.tick(at: start)
        player.toggle()
        var seen: [Int] = []
        for step in 0..<8 {
            // Frames last 100 ms, so each shows for two of these.
            player.tick(at: start + Double(step) * 0.0501)
            seen.append(player.frame)
        }
        XCTAssertEqual(seen, [0, 0, 1, 1, 2, 2, 0, 0])

        player.isLooping = false
        for step in 8..<20 { player.tick(at: start + Double(step) * 0.0501) }
        XCTAssertEqual(player.frame, 2)
        XCTAssertFalse(player.isPlaying)
        XCTAssertEqual(try Self.rows(player.picture), [true, true])
        player.toggle()
        XCTAssertEqual(player.frame, 0, "playing from the end starts again")
        XCTAssertTrue(player.isPlaying)
    }

    @MainActor func testStepsJumpsAndTakesASpeed() throws {
        let player = try Self.open(jiffies: 0)
        XCTAssertFalse(player.setsSpeed)
        XCTAssertEqual(player.rate, 15)
        player.show(2)
        XCTAssertEqual(try Self.rows(player.picture), [true, true])
        player.step(-1)
        XCTAssertEqual(player.frame, 1)
        XCTAssertEqual(try Self.rows(player.picture), [true, false])
        player.step(-5)
        XCTAssertEqual(player.frame, 0)
        player.jiffies = 60
        player.toggle()
        let start = Date(timeIntervalSinceReferenceDate: 0)
        for step in 0...4 { player.tick(at: start + Double(step) * 0.2 + 0.001 * Double(step)) }
        XCTAssertEqual(player.frame, 0)
        player.tick(at: start + 1.01)
        XCTAssertEqual(player.frame, 1, "one frame a second")
        // An hour asleep doesn't run through the whole animation.
        player.tick(at: start + 3_600)
        XCTAssertEqual(player.frame, 1)
    }
}
