import Foundation

struct TuneError: LocalizedError {
    let message: String
    var errorDescription: String? { message }
}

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

    init(data: Data, name: String) throws {
        var error = [CChar](repeating: 0, count: 1_024)
        let handle = data.withUnsafeBytes { bytes in
            p198_tune_open(
                bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count, name,
                Self.sampleRate, &error, error.count)
        }
        guard let handle else {
            let message = error.prefix { $0 != 0 }.map(UInt8.init(bitPattern:))
            throw TuneError(message: String(decoding: message, as: UTF8.self))
        }
        self.handle = handle
        info = p198_tune_info(handle)
        title = Self.text(handle, P198_TEXT_TITLE.rawValue)
        formatTag = Self.text(handle, P198_TEXT_FORMAT_TAG.rawValue)
        sampleNames = (0..<info.sample_slots).map {
            Self.text(handle, P198_TEXT_SAMPLE.rawValue + $0)
        }
    }

    deinit { p198_tune_free(handle) }

    var position: P198Position { p198_tune_position(handle) }

    func setPlaying(_ playing: Bool) { p198_tune_set_playing(handle, playing) }

    func render(into out: UnsafeMutablePointer<Float>, frames: Int) {
        p198_tune_render(handle, out, frames)
    }

    private static func text(_ handle: OpaquePointer, _ field: UInt32) -> String {
        let length = p198_tune_text(handle, field, nil, 0)
        return String(unsafeUninitializedCapacity: length) { buffer in
            min(p198_tune_text(handle, field, buffer.baseAddress, buffer.count), buffer.count)
        }
    }
}
