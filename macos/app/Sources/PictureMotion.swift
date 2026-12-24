import Foundation
import Observation

/// The part of a picture that moves: a Spectrum screen's flashing cells, or an
/// Amiga picture's cycling colours.
///
/// Sendable so it can be opened off the main thread. Only the main thread uses
/// it after that.
final class PictureMotion: @unchecked Sendable {
    private let handle: OpaquePointer
    let cycles: Bool
    /// How many ranges of colours cycle.
    let ranges: Int

    init(handle: OpaquePointer) {
        self.handle = handle
        let info = p198_picture_info(handle)
        cycles = info.motion == P198_MOTION_CYCLE
        ranges = Int(info.ranges)
    }

    deinit { p198_picture_free(handle) }

    @MainActor var info: P198PictureInfo { p198_picture_info(handle) }

    @MainActor func tick(_ seconds: Double) -> Bool {
        p198_picture_tick(handle, UInt64(max(seconds, 0) * 1_000_000_000))
    }

    @MainActor func restart() -> Bool { p198_picture_restart(handle) }
}

/// Whether one picture's window is moving, and how it looks now.
@MainActor @Observable
final class MotionPlayer {
    let motion: PictureMotion?
    private(set) var picture: Picture
    /// Stopping puts the picture back as it was.
    var isMoving = false {
        didSet {
            last = nil
            if !isMoving, motion?.restart() == true { refresh() }
        }
    }
    @ObservationIgnored private var last: Date?

    init(picture: Picture) {
        self.picture = picture
        motion = picture.motion
    }

    /// A Spectrum always flashed. An Amiga picture can have cycling switched on
    /// that the artist never asked for, so that waits for the reader.
    func start(reducingMotion: Bool) {
        if let motion, !motion.cycles, !reducingMotion { isMoving = true }
    }

    func tick(at now: Date) {
        guard isMoving, let motion else { return }
        defer { last = now }
        guard let last else { return }
        // After a sleep, carry on rather than jump.
        if motion.tick(min(now.timeIntervalSince(last), 0.25)) { refresh() }
    }

    private func refresh() {
        guard let motion else { return }
        picture = (try? picture.showing(motion.info)) ?? picture
    }
}
