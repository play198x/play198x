import Foundation
import Observation

/// The play and pause state behind one animation's window.
@MainActor @Observable
final class FilmPlayer {
    let film: Film
    let frames: Int
    /// Whether the file says how fast it plays.
    let setsSpeed: Bool
    /// Frames a second, or 0 when the file times each frame.
    let rate: Int
    /// `nil` only if the first frame can't be drawn.
    private(set) var picture: Picture?
    private(set) var frame = 0
    private(set) var isPlaying = false
    var isLooping = true { didSet { apply(playing: isPlaying) } }
    /// Sixtieths of a second for each frame, or 0 for the file's own timing.
    var jiffies = 0 { didSet { apply(playing: isPlaying) } }
    @ObservationIgnored private var last: Date?

    init(film: Film) {
        self.film = film
        let state = film.state
        frames = Int(state.frames)
        setsSpeed = state.speed_set
        rate = Int(state.rate)
        picture = try? film.picture()
    }

    func toggle() {
        if isPlaying { return apply(playing: false) }
        // Play from the end means play again.
        if frame + 1 >= frames { show(0) }
        apply(playing: frames > 1)
    }

    func pause() { apply(playing: false) }

    func show(_ frame: Int) {
        if film.show(min(max(frame, 0), frames - 1)) { refresh() }
    }

    /// Steps one frame, pausing first.
    func step(_ by: Int) {
        pause()
        show(frame + by)
    }

    func tick(at now: Date) {
        guard isPlaying else { return }
        defer { last = now }
        guard let last else { return }
        // After a sleep, carry on rather than race to catch up.
        if film.tick(min(now.timeIntervalSince(last), 0.25)) { refresh() }
        isPlaying = film.state.playing
    }

    private func apply(playing: Bool) {
        if playing != isPlaying { last = nil }
        isPlaying = playing
        film.play(playing, looping: isLooping, jiffies: jiffies)
    }

    private func refresh() {
        frame = Int(film.state.frame)
        picture = (try? film.picture()) ?? picture
    }
}
