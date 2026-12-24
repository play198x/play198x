import XCTest
import zlib

final class ArchiveTests: XCTestCase {
    /// A ZIP with its files stored uncompressed.
    private static func zip(_ files: [(String, Data)]) -> Data {
        func le(_ values: [(Int, Int)]) -> Data {
            Data(values.flatMap { value, size in (0..<size).map { UInt8(value >> ($0 * 8) & 0xFF) } })
        }
        var body = Data()
        var directory = Data()
        for (name, data) in files {
            let crc = data.withUnsafeBytes {
                Int(crc32(0, $0.bindMemory(to: UInt8.self).baseAddress, uInt(data.count)))
            }
            let common = le([
                (20, 2), (0, 2), (0, 2), (0, 2), (0x21, 2), (crc, 4), (data.count, 4), (data.count, 4),
                (name.utf8.count, 2), (0, 2),
            ])
            directory +=
                le([(0x0201_4B50, 4), (20, 2)]) + common
                + le([(0, 2), (0, 2), (0, 2), (0, 4), (body.count, 4)]) + Data(name.utf8)
            body += le([(0x0403_4B50, 4)]) + common + Data(name.utf8) + data
        }
        let end = le([
            (0x0605_4B50, 4), (0, 2), (0, 2), (files.count, 2), (files.count, 2), (directory.count, 4),
            (body.count, 4), (0, 2),
        ])
        return body + directory + end
    }

    /// An LHA archive with its files stored unpacked, under the oldest headers.
    private static func lha(_ files: [(String, Data)]) -> Data {
        files.reduce(Data()) { archive, file in
            let size = (0..<4).map { UInt8(file.1.count >> ($0 * 8) & 0xFF) }
            let header =
                Array("-lh0-".utf8) + size + size + [0, 0, 0, 0, 0x20, 0, UInt8(file.0.utf8.count)]
                + Array(file.0.utf8)
            let sum = header.reduce(UInt8(0), &+)
            return archive + [UInt8(header.count), sum] + header + file.1
        }
    }

    private static let screen = Data(count: 6_912)
    private static let text = Data("hello".utf8)

    private static func open(_ data: Data) throws -> Archive {
        guard case .archive(let archive) = try Media(data: data, name: "test.zip") else {
            throw OpenError(message: "not an archive")
        }
        return archive
    }

    func testListsEveryFileByFolderAndOpensThem() async throws {
        let inner = Self.zip([("Songs/tune", TuneTests.module()), ("b.scr", Self.screen)])
        let archive = try Self.open(
            Self.zip([
                ("read.me", Self.text), ("Art/a.scr", Self.screen), ("disks/one.zip", inner),
                ("mod.x", TuneTests.module()),
            ]))
        let folders = await archive.contents()
        XCTAssertEqual(folders.map(\.path), ["", "Art", "disks/one.zip/Songs", "disks/one.zip"])
        XCTAssertEqual(folders.map { $0.items.map(\.name) }, [["read.me", "mod.x"], ["a.scr"], ["tune"], ["b.scr"]])
        XCTAssertEqual(folders[0].items.map(\.kind), [nil, "ProTracker module"])
        XCTAssertEqual(folders[0].items.map(\.opens), [false, true])

        for item in folders.flatMap(\.items) {
            switch (item.name, await archive.open(item.id)) {
            case ("tune", .success(.tune(let tune))), ("mod.x", .success(.tune(let tune))):
                XCTAssertEqual(tune.title, "bridge test")
            case ("a.scr", .success(.picture(let picture))), ("b.scr", .success(.picture(let picture))):
                XCTAssertEqual(picture.format, "ZX Spectrum screen")
            case ("read.me", .failure(let error)):
                XCTAssertTrue(error.message.contains("doesn't recognise"), error.message)
            case (_, let result):
                XCTFail("\(item.name): \(result)")
            }
        }
    }

    func testLooksInsideLHAArchives() async throws {
        let lha = Self.lha([("Art/a.scr", Self.screen), ("tune", TuneTests.module())])
        let folders = await (try Self.open(lha)).contents()
        XCTAssertEqual(folders.map(\.path), ["Art", ""])
        XCTAssertEqual(
            folders.flatMap { $0.items.map(\.kind) }, ["ZX Spectrum screen", "ProTracker module"])

        // One inside a ZIP is listed the same way, under its own name.
        let outer = Self.zip([("read.me", Self.text), ("in.lha", lha)])
        let nested = await (try Self.open(outer)).contents()
        XCTAssertEqual(nested.map(\.path), ["", "in.lha/Art", "in.lha"])
    }

    func testOneFileOpensAsItself() throws {
        // The Mac adds a hidden twin of each file to the ZIPs it makes.
        let zip = Self.zip([("a.scr", Self.screen), ("__MACOSX/._a.scr", Self.text)])
        for data in [zip, Self.zip([("again.zip", zip)])] {
            guard case .picture = try Media(data: data, name: "x") else { return XCTFail("not a picture") }
        }
    }

    func testRefusesArchivesItCannotUse() {
        var nested = Self.zip([("a.scr", Self.screen)])
        for _ in 0..<8 { nested = Self.zip([("again.zip", nested)]) }
        for (data, expected) in [(Self.zip([]), "no files"), (nested, "inside one another")] {
            XCTAssertThrowsError(try Media(data: data, name: "x")) { error in
                XCTAssertTrue(error.localizedDescription.contains(expected), "\(error.localizedDescription)")
            }
        }
    }

    func testNestingStopsAndCancellingStopsTheScan() async throws {
        var nested = Self.zip([("a", Self.text), ("b", Self.text)])
        for _ in 0..<8 { nested = Self.zip([("a", Self.text), ("in.zip", nested)]) }
        let archive = try Self.open(nested)
        let folders = await archive.contents()
        XCTAssertEqual(folders.count, 4)
        XCTAssertEqual(folders.last?.items.last?.kind, "ZIP archive")

        let scan = Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return await archive.contents()
        }
        let cancelled = await scan.value
        XCTAssertEqual(cancelled, [])
    }

    /// Lists a real archive. Run with TEST_RUNNER_PLAY198X_ARCHIVE=/path/to/it.
    func testRealArchive() async throws {
        guard let path = ProcessInfo.processInfo.environment["PLAY198X_ARCHIVE"] else {
            throw XCTSkip("PLAY198X_ARCHIVE is not set")
        }
        let archive = try Self.open(try Data(contentsOf: URL(fileURLWithPath: path)))
        let start = ContinuousClock.now
        let folders = await archive.contents()
        print("RESULT \(folders.map(\.items.count).reduce(0, +)) files in \(ContinuousClock.now - start)")
    }
}
