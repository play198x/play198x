import AVFAudio
import Observation

/// The play and pause state behind one window.
@MainActor @Observable
final class TunePlayer {
    /// Only one tune sounds at a time, whichever window it is in.
    private static weak var current: TunePlayer?

    let tune: Tune
    private(set) var isPlaying = false
    private(set) var problem: String?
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

    /// Carries on when the output changes: the system stops the engine when
    /// headphones are plugged in or another speaker is chosen.
    func watchOutput() async {
        let changes = NotificationCenter.default.notifications(
            named: .AVAudioEngineConfigurationChange, object: audio.engine
        ).map { _ in () }
        for await _ in changes where isPlaying { play() }
    }
}
