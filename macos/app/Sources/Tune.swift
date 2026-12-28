import Foundation

/// One tune held by the Rust core.
///
/// Sendable because the bridge's calls are safe from any thread, except
/// `render`, which only `TuneAudio`'s render block makes.
final class Tune: @unchecked Sendable {
    static let sampleRate: UInt32 = 48_000

    let title: String
    let format: String
    let author: String
    /// Whatever else the file says: often who published it and when.
    let comment: String
    let info: P198TuneInfo
    /// One for each song in the file. Many files leave them empty.
    let songNames: [String]
    /// Every slot, empty ones included: authors left messages in them.
    let sampleNames: [String]
    private let handle: OpaquePointer

    /// Takes over the core's tune and frees it.
    init(handle: OpaquePointer) {
        self.handle = handle
        info = p198_tune_info(handle)
        title = Self.text(handle, P198_TEXT_TITLE.rawValue)
        format = Self.text(handle, P198_TEXT_FORMAT.rawValue)
        author = Self.text(handle, P198_TEXT_AUTHOR.rawValue)
        comment = Self.text(handle, P198_TEXT_COMMENT.rawValue)
        songNames = (0..<info.songs).map { Self.text(handle, P198_TEXT_SONG.rawValue + $0) }
        sampleNames = (0..<info.sample_slots).map {
            Self.text(handle, P198_TEXT_SAMPLE.rawValue + $0)
        }
    }

    deinit { p198_tune_free(handle) }

    var isModule: Bool { info.kind == P198_KIND_MODULE }

    /// Other tunes are programs, and would have to run all the way there.
    var canSeek: Bool { isModule || info.kind == P198_KIND_YM }

    /// Zero when the file does not say, as SID, NES and Game Boy files never do.
    var duration: Double { Double(info.duration_ms) / 1_000 }

    var status: P198Status { p198_tune_status(handle) }

    func channelName(_ channel: Int) -> String {
        let names = switch info.kind {
        case P198_KIND_AY: ["A", "B", "C", "Speaker"]
        case P198_KIND_YM: ["A", "B", "C"]
        case P198_KIND_NSF: ["Pulse 1", "Pulse 2", "Triangle", "Noise", "Samples"]
        case P198_KIND_GBS: ["Pulse 1", "Pulse 2", "Wave", "Noise"]
        case P198_KIND_SAP where info.channels == 5: ["1", "2", "3", "4", "Speaker"]
        case P198_KIND_SAP where info.channels == 8: ["L1", "L2", "L3", "L4", "R1", "R2", "R3", "R4"]
        default: [String]()
        }
        return names.indices.contains(channel) ? names[channel] : "\(channel + 1)"
    }

    /// Another song from this file, or this one again, paused at its start.
    func song(_ index: Int) throws -> Tune {
        var error = [CChar](repeating: 0, count: 1_024)
        if let handle = error.withUnsafeMutableBufferPointer({
            p198_tune_song(handle, UInt32(index), $0.baseAddress!, $0.count)
        }) {
            return Tune(handle: handle)
        }
        throw OpenError(cString: error)
    }

    /// What is being heard when the speaker is `delay` frames behind.
    func position(delay: Int) -> P198Position { p198_tune_position(handle, UInt64(delay)) }

    /// The last `count` frames heard from one channel, oldest first.
    func wave(channel: Int, delay: Int, count: Int) -> [Int8] {
        [Int8](unsafeUninitializedCapacity: count) { buffer, initialised in
            p198_tune_wave(handle, UInt64(delay), UInt32(channel), buffer.baseAddress!, count)
            initialised = count
        }
    }

    func cell(pattern: Int, row: Int, channel: Int) -> P198Cell {
        p198_tune_cell(handle, UInt32(pattern), UInt32(row), UInt32(channel))
    }

    func seek(to seconds: Double) {
        p198_tune_seek(handle, UInt64((max(seconds, 0) * 1_000).rounded()))
    }

    func setMuted(_ channels: Set<Int>) {
        p198_tune_set_muted(handle, channels.reduce(0) { $0 | 1 << UInt32($1) })
    }

    func setPlaying(_ playing: Bool) { p198_tune_set_playing(handle, playing) }

    func render(into out: UnsafeMutablePointer<Float>, frames: Int) {
        p198_tune_render(handle, out, frames)
    }

    private static func text(_ handle: OpaquePointer, _ field: UInt32) -> String {
        bridgeText { p198_tune_text(handle, field, $0, $1) }
    }
}
