import AVFAudio
import CoreAudio
import XCTest

func openTune(_ data: Data, name: String) throws -> Tune {
    guard case .tune(let tune) = try Media(data: data, name: name) else {
        throw OpenError(message: "\(name) is not a tune")
    }
    return tune
}

final class TuneTests: XCTestCase {
    /// A one-pattern module: a square wave on channel 1, a note every 16 rows.
    static func module(title: String = "bridge test") -> Data {
        var data = Data(title.utf8.prefix(20))
        data.append(Data(count: 20 - data.count))
        for slot in 0..<31 {
            var sample = Data("sample \(slot + 1)".utf8)
            sample.append(Data(count: 22 - sample.count))
            // Length, finetune, volume, loop start and loop length, in words.
            sample.append(contentsOf: slot == 0 ? [0, 16, 0, 64, 0, 0, 0, 16] : [0, 0, 0, 0, 0, 0, 0, 1])
            data.append(sample)
        }
        data.append(contentsOf: [1, 127])
        data.append(Data(count: 128))
        data.append(Data("M.K.".utf8))
        for row in 0..<64 {
            data.append(contentsOf: row % 16 == 0 ? [0x01, 0xAC, 0x10, 0] : [0, 0, 0, 0])
            data.append(Data(count: 12))
        }
        data.append(Data((0..<32).map { $0 < 16 ? 100 : 156 }))
        return data
    }

    func testReportsWhatTheCoreRead() throws {
        let tune = try openTune(Self.module(), name: "test.mod")
        XCTAssertEqual(tune.title, "bridge test")
        XCTAssertEqual(tune.format, "ProTracker (M.K.)")
        XCTAssertEqual(tune.info.channels, 4)
        XCTAssertEqual(tune.info.orders, 1)
        XCTAssertEqual(tune.sampleNames.count, 31)
        XCTAssertEqual(tune.sampleNames.last, "sample 31")
        XCTAssertEqual(tune.info.duration_ms, 7_680)
    }

    func testOpensPausedAndSilent() throws {
        let tune = try openTune(Self.module(), name: "test.mod")
        XCTAssertEqual(Set(Self.render(tune, frames: 4_800)), [0])
        XCTAssertEqual(tune.position(delay: 0).row, 0)
    }

    /// The Mac's audio graph must hand on exactly what the core rendered.
    @MainActor func testAudioGraphMatchesTheCore() throws {
        let frames = 48_000
        let direct = try openTune(Self.module(), name: "test.mod")
        direct.setPlaying(true)
        let expected = Self.render(direct, frames: frames)
        XCTAssertGreaterThan(expected.max() ?? 0, 0.01)

        let tune = try openTune(Self.module(), name: "test.mod")
        let audio = TuneAudio(tune: tune)
        let format = AVAudioFormat(standardFormatWithSampleRate: 48_000, channels: 2)!
        try audio.engine.enableManualRenderingMode(.offline, format: format, maximumFrameCount: 512)
        try audio.play()
        var actual: [Float] = []
        let buffer = AVAudioPCMBuffer(pcmFormat: audio.engine.manualRenderingFormat, frameCapacity: 512)!
        while actual.count < frames * 2 {
            XCTAssertEqual(try audio.engine.renderOffline(512, to: buffer), .success)
            let channels = buffer.floatChannelData!
            for frame in 0..<Int(buffer.frameLength) {
                actual.append(channels[0][frame])
                actual.append(channels[1][frame])
            }
        }
        let worst = zip(expected, actual).map { abs($0 - $1) }.max() ?? 1
        XCTAssertLessThan(worst, 1e-6)
    }

    @MainActor func testSeeksWhilePausedAndMutesChannels() throws {
        let player = TunePlayer(tune: try openTune(Self.module(), name: "test.mod"))
        // Rows last 120 ms, so 4 seconds is a little into row 33.
        player.seek(to: 4)
        XCTAssertEqual(player.position.time_ms, 4_000)
        XCTAssertEqual(player.position.row, 33)
        XCTAssertFalse(player.isPlaying)

        player.toggleSolo(1)
        XCTAssertEqual(player.muted, [0, 2, 3])
        player.tune.setPlaying(true)
        XCTAssertEqual(Set(Self.render(player.tune, frames: 4_800)), [0], "only channel 1 has a note")
        XCTAssertGreaterThan(player.wave(channel: 0, count: 4_800).max() ?? 0, 50, "and still shows it")
        player.toggleSolo(1)
        XCTAssertEqual(player.muted, [])
        XCTAssertGreaterThan(Self.render(player.tune, frames: 4_800).max() ?? 0, 0.01)
        player.toggleMute(0)
        XCTAssertEqual(player.muted, [0])
    }

    /// Two songs, each holding a sawtooth on voice 1. The second one's play
    /// routine reads a ROM that Play198x does not have.
    static func sid() -> Data {
        func words(_ values: [UInt16]) -> [UInt8] { values.flatMap { [UInt8($0 >> 8), UInt8($0 & 255)] } }
        func text(_ text: String) -> [UInt8] { text.utf8 + Array(repeating: 0, count: 32 - text.utf8.count) }
        var bytes = Array("PSID".utf8) + words([2, 0x7C, 0x1000, 0x1000, 0x101D, 2, 1, 0, 0])
        bytes += text("Saw") + text("Nobody") + text("2026 Nobody") + words([0, 0, 0])
        bytes += [0x8D, 0x00, 0x20]
        for (register, value) in [(0, 0x45), (1, 0x1D), (6, 0xF0), (4, 0x21), (0x18, 15)] as [(UInt8, UInt8)] {
            bytes += [0xA9, value, 0x8D, register, 0xD4]
        }
        bytes += [0x60, 0xAD, 0x00, 0x20, 0xF0, 0x03, 0xAD, 0x00, 0xE0, 0x60]
        return Data(bytes)
    }

    @MainActor func testPlaysAChipTuneAndItsOtherSongs() throws {
        let tune = try openTune(Self.sid(), name: "test.sid")
        XCTAssertEqual([tune.title, tune.author, tune.comment], ["Saw", "Nobody", "2026 Nobody"])
        XCTAssertEqual(tune.format, "C64 SID tune")
        XCTAssertEqual([tune.info.songs, tune.info.song, tune.info.channels, tune.info.patterns], [2, 0, 3, 0])
        XCTAssertEqual(tune.duration, 0)

        let player = TunePlayer(tune: tune)
        tune.setPlaying(true)
        XCTAssertGreaterThan(Self.render(tune, frames: 9_600).max() ?? 0, 0.01)
        XCTAssertEqual(player.position.time_ms, 200)
        XCTAssertEqual(Notes.name(midi: player.position.notes.0), "A-4")
        XCTAssertEqual(Notes.name(midi: player.position.notes.1), "")
        XCTAssertEqual(tune.status, P198_STATUS_GOING)

        let second = try tune.song(1)
        XCTAssertEqual(second.info.song, 1)
        second.setPlaying(true)
        XCTAssertEqual(Set(Self.render(second, frames: 960)), [0])
        XCTAssertEqual(second.status, P198_STATUS_FAILED)
        XCTAssertThrowsError(try tune.song(2)) {
            XCTAssertEqual($0.localizedDescription, "There is no such song in this file.")
        }
    }

    /// Three songs, starting with the second, that hold A-4 on the first pulse.
    static func nsf(chips: UInt8 = 0) -> Data {
        func text(_ text: String) -> [UInt8] { text.utf8 + Array(repeating: 0, count: 32 - text.utf8.count) }
        var bytes = Array("NESM".utf8) + [0x1A, 1, 3, 2, 0, 0x80, 0, 0x80, 15, 0x80]
        bytes += text("Pulse") + text("Nobody") + text("2026 Nobody")
        bytes += Array(repeating: 0, count: 13) + [chips] + Array(repeating: 0, count: 4)
        for (register, value) in [(0, 0xBF), (2, 0xFD), (3, 0)] as [(UInt8, UInt8)] {
            bytes += [0xA9, value, 0x8D, register, 0x40]
        }
        return Data(bytes + [0x60])
    }

    @MainActor func testPlaysAnNESTune() throws {
        let tune = try openTune(Self.nsf(), name: "test.nsf")
        XCTAssertEqual([tune.title, tune.author, tune.comment], ["Pulse", "Nobody", "2026 Nobody"])
        XCTAssertEqual(tune.format, "NES tune")
        XCTAssertEqual([tune.info.songs, tune.info.song, tune.info.channels], [3, 1, 5])
        XCTAssertEqual((0..<5).map(tune.channelName), ["Pulse 1", "Pulse 2", "Triangle", "Noise", "Samples"])

        let player = TunePlayer(tune: tune)
        tune.setPlaying(true)
        XCTAssertGreaterThan(Self.render(tune, frames: 9_600).max() ?? 0, 0.01)
        XCTAssertEqual(Notes.name(midi: player.position.notes.0), "A-4")
        XCTAssertEqual(Notes.name(midi: player.position.notes.2), "")

        XCTAssertThrowsError(try openTune(Self.nsf(chips: 1), name: "test.nsf")) {
            XCTAssertTrue($0.localizedDescription.contains("Konami VRC6"))
        }
    }

    /// Three songs, starting with the second, that hold A-4 on the first pulse.
    static func gbs() -> Data {
        func text(_ text: String) -> [UInt8] { text.utf8 + Array(repeating: 0, count: 32 - text.utf8.count) }
        var bytes = Array("GBS".utf8) + [1, 3, 2, 0, 0x40, 0, 0x40, 12, 0x40, 0xFE, 0xFF, 0, 0]
        bytes += text("Pulse") + text("Nobody") + text("2026 Nobody")
        for (register, value) in [(0x12, 0xF0), (0x13, 0xD6), (0x14, 0x86)] as [(UInt8, UInt8)] {
            bytes += [0x3E, value, 0xE0, register]
        }
        return Data(bytes + [0xC9])
    }

    @MainActor func testPlaysAGameBoyTune() throws {
        let tune = try openTune(Self.gbs(), name: "test.gbs")
        XCTAssertEqual([tune.title, tune.author, tune.comment], ["Pulse", "Nobody", "2026 Nobody"])
        XCTAssertEqual(tune.format, "Game Boy tune")
        XCTAssertEqual([tune.info.songs, tune.info.song, tune.info.channels], [3, 1, 4])
        XCTAssertEqual((0..<4).map(tune.channelName), ["Pulse 1", "Pulse 2", "Wave", "Noise"])
        XCTAssertFalse(tune.canSeek)

        let player = TunePlayer(tune: tune)
        tune.setPlaying(true)
        XCTAssertGreaterThan(Self.render(tune, frames: 9_600).max() ?? 0, 0.01)
        XCTAssertEqual(Notes.name(midi: player.position.notes.0), "A-4")
        XCTAssertEqual(Notes.name(midi: player.position.notes.2), "")
    }

    /// Two songs, the first 200 ms long, that hold A-4 on the first channel.
    static func sap(stereo: Bool = false) -> Data {
        var bytes = Data(
            """
            SAP\r
            AUTHOR "Nobody"\r
            NAME "Tone"\r
            DATE "2026"\r
            SONGS 2\r
            \(stereo ? "STEREO\r\n" : "")TYPE B\r
            INIT 2000\r
            PLAYER 200A\r
            TIME 00:00.2\r

            """.utf8)
        bytes += [0xFF, 0xFF, 0x00, 0x20, 0x0A, 0x20]
        return bytes + [0xA9, 71, 0x8D, 0x00, 0xD2, 0xA9, 0xA8, 0x8D, 0x01, 0xD2, 0x60]
    }

    @MainActor func testPlaysAnAtariTune() throws {
        let tune = try openTune(Self.sap(), name: "test.sap")
        XCTAssertEqual([tune.title, tune.author, tune.comment], ["Tone", "Nobody", "2026"])
        XCTAssertEqual(tune.format, "Atari 8-bit tune")
        XCTAssertEqual([tune.info.songs, tune.info.song, tune.info.channels], [2, 0, 4])
        XCTAssertEqual((0..<4).map(tune.channelName), ["1", "2", "3", "4"])
        XCTAssertEqual(tune.duration, 0.2)
        XCTAssertEqual(try tune.song(1).duration, 0)
        XCTAssertFalse(tune.canSeek)

        let player = TunePlayer(tune: tune)
        tune.setPlaying(true)
        XCTAssertGreaterThan(Self.render(tune, frames: 9_000).max() ?? 0, 0.01)
        XCTAssertEqual(Notes.name(midi: player.position.notes.0), "A-4")
        _ = Self.render(tune, frames: 1_000)
        XCTAssertEqual(tune.status, P198_STATUS_FINISHED)

        let stereo = try openTune(Self.sap(stereo: true), name: "stereo.sap")
        XCTAssertEqual(stereo.format, "Atari 8-bit tune, for two sound chips")
        XCTAssertEqual((0..<8).map(stereo.channelName), ["L1", "L2", "L3", "L4", "R1", "R2", "R3", "R4"])
    }

    /// A snapshot that holds a square wave on the third channel for a second,
    /// then fades for half of one.
    static func spc() -> Data {
        var bytes = [UInt8](repeating: 0, count: 0x10200)
        func put(_ at: Int, _ data: [UInt8]) { bytes.replaceSubrange(at..<at + data.count, with: data) }
        put(0, Array("SNES-SPC700 Sound File Data v0.30".utf8))
        put(0x26, [0x02])
        put(0x2E, Array("Harbour".utf8))
        put(0x4E, Array("A Game".utf8))
        put(0xA9, Array("1\0\u{0}500".utf8))
        put(0xB1, Array("Nobody".utf8))
        // A branch to itself, a sample directory and the sample.
        put(0x300, [0x2F, 0xFE])
        put(0x1100, [0x00, 0x11, 0x00, 0x11])
        put(0x1200, [0xB3, 0x77, 0x77, 0x77, 0x77, 0x99, 0x99, 0x99, 0x99])
        let chip: [(Int, UInt8)] = [
            (0x20, 0x40), (0x21, 0x40), (0x23, 0x04), (0x27, 0x7F), (0x0C, 0x7F), (0x1C, 0x7F),
            (0x4C, 0x04), (0x5D, 0x10), (0x6C, 0x20),
        ]
        for (register, value) in chip { put(0x10100 + register, [value]) }
        return Data(bytes)
    }

    @MainActor func testPlaysASNESTune() throws {
        let tune = try openTune(Self.spc(), name: "test.spc")
        XCTAssertEqual([tune.title, tune.author, tune.comment], ["Harbour", "Nobody", "A Game"])
        XCTAssertEqual(tune.format, "SNES tune")
        XCTAssertEqual([tune.info.songs, tune.info.song, tune.info.channels], [1, 0, 8])
        XCTAssertEqual((0..<8).map(tune.channelName), (1...8).map(String.init))
        XCTAssertEqual(tune.duration, 1.5)
        XCTAssertFalse(tune.canSeek)

        let player = TunePlayer(tune: tune)
        tune.setPlaying(true)
        XCTAssertGreaterThan(Self.render(tune, frames: 9_000).max() ?? 0, 0.01)
        XCTAssertEqual(Notes.name(midi: player.position.notes.2), "")
        _ = Self.render(tune, frames: 72_000)
        XCTAssertEqual(tune.status, P198_STATUS_FINISHED)
    }

    /// Two seconds that hold A-4 on channel B, as a YM5 tune.
    static func ym() -> Data {
        func number(_ value: UInt32) -> [UInt8] { withUnsafeBytes(of: value.bigEndian, Array.init) }
        var bytes = Array("YM5!LeOnArD!".utf8) + number(100) + number(0) + [0, 0] + number(2_000_000)
        bytes += [0, 50] + number(0) + [0, 0] + Array("Harbour\0Nobody\0Test\0".utf8)
        for _ in 0..<100 { bytes += [0, 0, 28, 1, 0, 0, 0, 0x3D, 0, 15, 0, 0, 0, 0xFF, 0, 0] }
        return Data(bytes)
    }

    @MainActor func testPlaysAndSeeksAYMTune() throws {
        let tune = try openTune(Self.ym(), name: "test.ym")
        XCTAssertEqual([tune.title, tune.author, tune.comment], ["Harbour", "Nobody", "Test"])
        XCTAssertEqual(tune.format, "YM tune (YM5)")
        XCTAssertEqual(tune.duration, 2)
        XCTAssertTrue(tune.canSeek && tune.info.loops && !tune.isModule)
        XCTAssertEqual((0..<3).map(tune.channelName), ["A", "B", "C"])

        let player = TunePlayer(tune: tune)
        tune.setPlaying(true)
        tune.seek(to: 1)
        XCTAssertGreaterThan(Self.render(tune, frames: 9_600).max() ?? 0, 0.01)
        XCTAssertEqual(player.position.time_ms, 1_200)
        XCTAssertEqual(Notes.name(midi: player.position.notes.1), "A-4")
    }

    func testWritesPatternsAsTrackersDo() throws {
        let tune = try openTune(Self.module(), name: "test.mod")
        XCTAssertEqual(Notes.text(tune.cell(pattern: 0, row: 16, channel: 0)), "C-2 01 ···")
        XCTAssertEqual(Notes.text(tune.cell(pattern: 0, row: 1, channel: 0)), "··· ·· ···")
        XCTAssertEqual(Notes.text(tune.cell(pattern: 9, row: 99, channel: 9)), "··· ·· ···")
        XCTAssertEqual(Notes.text(P198Cell(note: 36, sample: 31, effect: 12, param: 10)), "B-3 31 C0A")
        XCTAssertEqual(Wave.start(of: Array(repeating: 0, count: 1_536)), 768)
        XCTAssertEqual(Wave.start(of: [-1, -1, 1] + Array(repeating: 0, count: 1_533)), 1)
    }

    @MainActor func testStartingOneTunePausesTheOther() throws {
        let players = try (0..<2).map { _ in
            TunePlayer(tune: try openTune(Self.module(), name: "test.mod"))
        }
        try XCTSkipIf(Self.outputDevice() == nil, "this Mac has no sound output")
        players[0].play()
        players[1].play()
        XCTAssertFalse(players[0].isPlaying)
        XCTAssertTrue(players[1].isPlaying)
        players[1].pause()
    }

    /// Plays a real module, muted, on the real output, and times each render on
    /// the audio thread's terms. Run with TEST_RUNNER_PLAY198X_TUNE=/path/to/a/tune.
    @MainActor func testRealTuneRendersInTime() async throws {
        guard let path = ProcessInfo.processInfo.environment["PLAY198X_TUNE"] else {
            throw XCTSkip("PLAY198X_TUNE is not set")
        }
        let url = URL(fileURLWithPath: path)
        let data = try Data(contentsOf: url)

        // The whole song, or three minutes when the file gives no length. A chip
        // tune does a fiftieth of a second's work at once, so it gets the Mac's
        // usual buffer; a module has to manage in a much smaller one.
        // Timed three times, keeping each buffer's fastest, so that other work on
        // the Mac doesn't count.
        var frames = 128
        var fastest: [Duration] = []
        for _ in 0..<3 {
            let timed = try openTune(data, name: url.lastPathComponent)
            timed.setPlaying(true)
            if !timed.isModule { frames = 512 }
            let length = timed.duration > 0 ? timed.duration : 180
            var out = [Float](repeating: 0, count: frames * 2)
            let times = (0..<(Int(length * 48_000) / frames)).map { _ in
                ContinuousClock().measure {
                    out.withUnsafeMutableBufferPointer { timed.render(into: $0.baseAddress!, frames: frames) }
                }
            }
            fastest = fastest.isEmpty ? times : zip(fastest, times).map { min($0, $1) }
        }
        let slowest = try XCTUnwrap(fastest.max())
        let deadline = Duration.seconds(Double(frames) / 48_000)
        print("RESULT slowest \(slowest) of \(deadline)")
        XCTAssertLessThan(slowest, deadline)

        // Overloads are the device's, so another app can cause one. Report
        // them with a silent spell for comparison, and don't fail on them.
        let device = try XCTUnwrap(Self.outputDevice())
        let clock = ContinuousClock()
        let start = clock.now
        nonisolated(unsafe) var overloads: [Duration] = []
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioDeviceProcessorOverload, mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain)
        let listener: AudioObjectPropertyListenerBlock = { _, _ in overloads.append(clock.now - start) }
        XCTAssertEqual(AudioObjectAddPropertyListenerBlock(device, &address, .main, listener), noErr)
        defer { AudioObjectRemovePropertyListenerBlock(device, &address, .main, listener) }
        let tune = try openTune(data, name: url.lastPathComponent)
        let audio = TuneAudio(tune: tune)
        audio.engine.mainMixerNode.outputVolume = 0
        try audio.play()
        try await Task.sleep(for: .seconds(20))
        audio.pause()
        let position = tune.position(delay: 0)
        try await Task.sleep(for: .seconds(5))
        print("RESULT overloads at \(overloads), playing from 0 to 20 s")
        XCTAssertGreaterThan(position.time_ms, 15_000)
    }

    private static func render(_ tune: Tune, frames: Int) -> [Float] {
        var out = [Float](repeating: 1, count: frames * 2)
        out.withUnsafeMutableBufferPointer { tune.render(into: $0.baseAddress!, frames: frames) }
        return out
    }

    private static func outputDevice() -> AudioDeviceID? {
        var device = AudioDeviceID(0)
        var size = UInt32(MemoryLayout<AudioDeviceID>.size)
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioHardwarePropertyDefaultOutputDevice,
            mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        let status = AudioObjectGetPropertyData(
            AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &device)
        return status == noErr && device != 0 ? device : nil
    }
}
