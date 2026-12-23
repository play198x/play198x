import Foundation

/// One tune held by the Rust core.
///
/// Sendable because the bridge's calls are safe from any thread, except
/// `render`, which only `TuneAudio`'s render block makes.
final class Tune: @unchecked Sendable {
    static let sampleRate: UInt32 = 48_000

    let title: String
    let formatTag: String
    let info: P198TuneInfo
    /// Every slot, empty ones included: authors left messages in them.
    let sampleNames: [String]
    private let handle: OpaquePointer

    /// Takes over the core's tune and frees it.
    init(handle: OpaquePointer) {
        self.handle = handle
        info = p198_tune_info(handle)
        title = Self.text(handle, P198_TEXT_TITLE.rawValue)
        formatTag = Self.text(handle, P198_TEXT_FORMAT_TAG.rawValue)
        sampleNames = (0..<info.sample_slots).map {
            Self.text(handle, P198_TEXT_SAMPLE.rawValue + $0)
        }
    }

    deinit { p198_tune_free(handle) }

    var duration: Double { Double(info.duration_ms) / 1_000 }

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
