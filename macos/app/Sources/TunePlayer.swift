import AVFAudio
import Observation

/// The play and pause state of one song.
@MainActor @Observable
final class TunePlayer {
    /// Only one tune sounds at a time, whichever window it is in.
    private static weak var current: TunePlayer?

    let tune: Tune
    private(set) var isPlaying = false
    private(set) var problem: String?
    /// Set when the song reaches its end, which a module never does.
    private(set) var hasEnded = false
    /// Channels left out, counting from zero.
    private(set) var muted: Set<Int> = []
    /// Changes when a seek moves a paused tune, which nothing else redraws.
    private(set) var seeks = 0
    /// Samples being heard, counting from zero.
    private(set) var sounding: Set<Int> = []
    @ObservationIgnored private var delay = 0
    @ObservationIgnored private let audio: TuneAudio

    init(tune: Tune) {
        self.tune = tune
        audio = TuneAudio(tune: tune)
    }

    func toggle() {
        if isPlaying { pause() } else { play() }
    }

    func play() {
        if Self.current !== self { Self.current?.pause() }
        Self.current = self
        do {
            try audio.play()
            delay = audio.delay
            isPlaying = true
            problem = nil
        } catch {
            audio.pause()
            isPlaying = false
            problem = "The Mac's sound output could not start. \(error.localizedDescription)"
        }
    }

    func pause() {
        audio.pause()
        isPlaying = false
    }

    var position: P198Position { tune.position(delay: delay) }

    func wave(channel: Int, count: Int) -> [Int8] {
        tune.wave(channel: channel, delay: delay, count: count)
    }

    func seek(to seconds: Double) {
        tune.seek(to: seconds)
        seeks += 1
    }

    func toggleMute(_ channel: Int) { mute(muted.symmetricDifference([channel])) }

    /// Plays one channel alone, or all of them if it already is alone.
    func toggleSolo(_ channel: Int) {
        let others = Set(0..<Int(tune.info.channels)).subtracting([channel])
        mute(muted == others ? [] : others)
    }

    func mute(_ channels: Set<Int>) {
        muted = channels
        tune.setMuted(channels)
    }

    /// Notices the song ending, and which samples are sounding, for the list
    /// of names.
    func watchSong() async {
        while !Task.isCancelled {
            if isPlaying, tune.status != P198_STATUS_GOING {
                pause()
                hasEnded = tune.status == P198_STATUS_FINISHED
                if !hasEnded { problem = "This song's own program went wrong, so it can't go on." }
            }
            let samples = position.samples
            let now = Set([samples.0, samples.1, samples.2, samples.3, samples.4].filter { $0 > 0 }.map { Int($0) - 1 })
            let shown = isPlaying ? now : []
            if sounding != shown { sounding = shown }
            try? await Task.sleep(for: .milliseconds(50))
        }
    }

    /// Carries on when the output changes: the system stops the engine when
    /// headphones are plugged in or another speaker is chosen.
    func watchOutput() async {
        let changes = NotificationCenter.default.notifications(
            named: .AVAudioEngineConfigurationChange, object: audio.engine
        ).map { _ in () }
        for await _ in changes where isPlaying { play() }
    }
}
