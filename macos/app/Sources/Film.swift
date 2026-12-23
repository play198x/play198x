import Foundation

/// One open animation. SwiftUI already has an `Animation`.
///
/// Sendable so it can be opened off the main thread. Only the main thread uses
/// it after that.
final class Film: @unchecked Sendable {
    private let handle: OpaquePointer

    init(handle: OpaquePointer) { self.handle = handle }

    deinit { p198_animation_free(handle) }

    @MainActor var state: P198AnimationState { p198_animation_state(handle) }

    /// Copies out the frame on show.
    @MainActor func picture() throws -> Picture { try Picture(info: p198_animation_frame(handle)) }

    /// `jiffies` holds every frame for that many sixtieths of a second, or 0
    /// for the file's own timing.
    @MainActor func play(_ playing: Bool, looping: Bool, jiffies: Int) {
        p198_animation_play(handle, playing, looping, UInt32(jiffies))
    }

    @MainActor func tick(_ seconds: Double) -> Bool {
        p198_animation_tick(handle, UInt64(max(seconds, 0) * 1_000_000_000))
    }

    @MainActor func show(_ frame: Int) -> Bool { p198_animation_show(handle, UInt32(max(frame, 0))) }
}
