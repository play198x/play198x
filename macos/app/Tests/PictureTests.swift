import SwiftUI
import XCTest

final class PictureTests: XCTestCase {
    /// Bright white ink on blue paper, with a different pattern in each byte.
    private static let screen =
        Data((0..<6_144).map { UInt8(truncatingIfNeeded: $0 &* 37) })
        + Data(repeating: 0b0100_1111, count: 768)

    /// `COLOR0` blue and `COLOR1` yellow, one plane, 16 by 2.
    private static func ilbm(viewMode: UInt32, extra: [UInt8] = []) -> Data {
        func chunk(_ name: String, _ body: [UInt8]) -> [UInt8] {
            Array(name.utf8) + withUnsafeBytes(of: UInt32(body.count).bigEndian, Array.init) + body
        }
        let body =
            Array("ILBM".utf8)
            + chunk("BMHD", [0, 16, 0, 2, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 10, 11, 1, 64, 1, 0])
            + chunk("CMAP", [0, 0, 255, 255, 255, 0])
            + chunk("CAMG", withUnsafeBytes(of: viewMode.bigEndian, Array.init))
            + extra + chunk("BODY", [0xF0, 0x00, 0x00, 0x0F])
        return Data(chunk("FORM", body))
    }

    private static func open(_ data: Data) throws -> Picture {
        guard case .picture(let picture) = try Media(data: data, name: "test") else {
            throw OpenError(message: "not a picture")
        }
        return picture
    }

    private static func bytes(_ image: CGImage) throws -> [UInt8] {
        let space = try XCTUnwrap(CGColorSpace(name: CGColorSpace.sRGB))
        var out = [UInt8](repeating: 0, count: image.width * image.height * 4)
        let context = try XCTUnwrap(
            CGContext(
                data: &out, width: image.width, height: image.height, bitsPerComponent: 8,
                bytesPerRow: image.width * 4, space: space,
                bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue))
        context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        return out
    }

    func testReportsWhatTheCoreRead() throws {
        let picture = try Self.open(Self.screen)
        XCTAssertEqual(picture.format, "ZX Spectrum screen")
        XCTAssertTrue(picture.isGuess)
        XCTAssertEqual([picture.image.width, picture.image.height], [256, 192])
        XCTAssertEqual(picture.palette.count, 16)
        // Byte 1 is 37, 0b00100101, in the cell beside byte 0's eight blanks.
        let row = try Self.bytes(picture.image)
        let blue = (8..<16).map { row[$0 * 4] == 0 }
        XCTAssertEqual(blue, [true, true, false, true, true, false, true, false])

        let ilbm = try Self.open(Self.ilbm(viewMode: 0))
        XCTAssertFalse(ilbm.isGuess)
        XCTAssertEqual(ilbm.palette, [.init(red: 0, green: 0, blue: 255), .init(red: 255, green: 255, blue: 0)])
    }

    func testOpensAtariSTPictures() throws {
        var degas = Data(count: 32_034)
        degas[1] = 1
        let medium = try Self.open(degas)
        XCTAssertEqual(medium.format, "Atari ST DEGAS picture")
        XCTAssertTrue(medium.isGuess)
        XCTAssertEqual([medium.image.width, medium.image.height], [640, 200])
        XCTAssertEqual([medium.pixelWidth, medium.pixelHeight], [1, 2])
        XCTAssertEqual(medium.palette.count, 4)

        // Black and white change places at every refresh.
        var neochrome = Data(count: 32_128)
        neochrome.replaceSubrange(6..<8, with: [0x07, 0x77])
        neochrome.replaceSubrange(48..<52, with: [0x80, 0x01, 0x80, 0x01])
        let moving = try Self.open(neochrome)
        XCTAssertEqual(moving.format, "Atari ST NEOchrome picture")
        XCTAssertEqual(moving.motion?.ranges, 1)
    }

    /// The same screen with its first cell flashing.
    private static let flashing: Data = {
        var data = screen
        data[6_144] |= 0x80
        return data
    }()

    @MainActor func testFlashingStartsByItselfUnlessMotionIsReduced() throws {
        XCTAssertNil(try Self.open(Self.screen).motion)
        let picture = try Self.open(Self.flashing)
        let still = try Self.bytes(picture.image)

        let calm = MotionPlayer(picture: picture)
        calm.start(reducingMotion: true)
        XCTAssertFalse(calm.isMoving)

        let player = MotionPlayer(picture: picture)
        player.start(reducingMotion: false)
        XCTAssertTrue(player.isMoving)
        let now = Date()
        for tenth in 0...4 { player.tick(at: now + Double(tenth) / 10) }
        let moved = try Self.bytes(player.picture.image)
        XCTAssertEqual(moved[0..<4], still[4 * 10..<4 * 11], "blue and white have swapped")
        XCTAssertEqual(moved[(8 * 4)...].prefix(31 * 32), still[(8 * 4)...].prefix(31 * 32))

        player.isMoving = false
        XCTAssertEqual(try Self.bytes(player.picture.image), still)
        player.tick(at: now + 10)
        XCTAssertEqual(try Self.bytes(player.picture.image), still)
    }

    @MainActor func testCyclingWaitsToBeAsked() throws {
        // Blue and yellow change places 60 times a second.
        let range: [UInt8] = Array("CRNG".utf8) + [0, 0, 0, 8, 0, 0, 0x40, 0, 0, 1, 0, 1]
        let picture = try Self.open(Self.ilbm(viewMode: 0, extra: range))
        XCTAssertEqual(picture.motion?.ranges, 1)
        let player = MotionPlayer(picture: picture)
        player.start(reducingMotion: false)
        XCTAssertFalse(player.isMoving)

        player.isMoving = true
        let now = Date()
        player.tick(at: now)
        player.tick(at: now + 0.02)
        let (before, after) = (try Self.bytes(picture.image), try Self.bytes(player.picture.image))
        XCTAssertNotEqual(before[0..<4], after[0..<4])
        XCTAssertEqual(before[0..<4], after[4 * 4..<4 * 5])
        XCTAssertEqual(player.picture.palette, picture.palette)
    }

    func testRefusesOtherFilesWithAReadableMessage() {
        for (data, expected) in [
            (Data(), "doesn't recognise"), (Data("hello".utf8), "doesn't recognise"),
            (Data("FORM".utf8) + Data([0, 0, 0, 4]) + Data("ANIM".utf8), "no initial FORM ILBM"),
        ] {
            XCTAssertThrowsError(try Media(data: data, name: "x")) { error in
                XCTAssertTrue(error.localizedDescription.contains(expected), "\(error.localizedDescription)")
            }
        }
    }

    func testPixelsKeepTheirShapeAndOneSize() throws {
        let screen = try Self.open(Self.screen)
        // Three times fits 800 by 600 and four times doesn't.
        XCTAssertEqual(
            screen.displaySize(in: CGSize(width: 800, height: 600), scale: 1).size,
            CGSize(width: 768, height: 576))
        // A Retina screen can go up in half points.
        XCTAssertEqual(
            screen.displaySize(in: CGSize(width: 700, height: 600), scale: 2).size,
            CGSize(width: 640, height: 480))
        let small = screen.displaySize(in: CGSize(width: 128, height: 600), scale: 1)
        XCTAssertEqual(small.size, CGSize(width: 128, height: 96))
        XCTAssertFalse(small.isExact)

        // 16 by 2 in each mode: low, high, low interlaced, high interlaced.
        for (mode, size) in [
            (0, [160, 20]), (0x8000, [160, 40]), (0x4, [160, 10]), (0x8004, [160, 20]),
        ] as [(UInt32, [CGFloat])] {
            let shown = try Self.open(Self.ilbm(viewMode: mode))
                .displaySize(in: CGSize(width: 160, height: 900), scale: 1)
            XCTAssertEqual([shown.size.width, shown.size.height], size, "mode \(mode)")
        }
    }

    /// What reaches the screen must be the core's pixels, each a solid block.
    @MainActor func testTheWindowDrawsExactlyTheCoresPixels() throws {
        let picture = try Self.open(Self.screen)
        // An odd margin, so centring has to round to a whole pixel.
        let (width, height, zoom) = (775, 581, 3)
        let renderer = ImageRenderer(
            content: PictureCanvas(picture: picture)
                .frame(width: CGFloat(width), height: CGFloat(height))
                .environment(\.displayScale, 1))
        // Drawn into memory. `cgImage` uses the graphics chip, and macOS crashes
        // when a virtual Mac hasn't got one.
        let space = try XCTUnwrap(CGColorSpace(name: CGColorSpace.sRGB))
        let context = try XCTUnwrap(
            CGContext(
                data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0, space: space,
                bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue))
        renderer.render { _, draw in draw(context) }
        let shown = try XCTUnwrap(context.makeImage())
        XCTAssertEqual([shown.width, shown.height], [width, height])
        let actual = try Self.bytes(shown)
        let expected = try Self.bytes(picture.image)
        let (left, top) = ((width - 256 * zoom) / 2, (height - 192 * zoom) / 2)
        var wrong: [String] = []
        for y in 0..<(192 * zoom) {
            for x in 0..<(256 * zoom) {
                let (from, to) = ((y / zoom * 256 + x / zoom) * 4, ((top + y) * width + left + x) * 4)
                if (0..<3).contains(where: { abs(Int(expected[from + $0]) - Int(actual[to + $0])) > 1 }) {
                    let (want, got) = (expected[from..<from + 3], actual[to..<to + 3])
                    wrong.append("\(x),\(y) wants \(Array(want)) got \(Array(got))")
                }
            }
        }
        XCTAssertEqual(wrong.count, 0, "\(wrong.prefix(8)), \(String(describing: shown.colorSpace))")
    }
}
