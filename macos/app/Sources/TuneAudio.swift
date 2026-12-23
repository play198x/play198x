import AVFAudio

/// Plays one tune through the Mac's current output.
///
/// The system asks for samples on its audio thread and the core renders them
/// there, with no queue between: rendering neither locks nor allocates.
final class TuneAudio {
    let engine = AVAudioEngine()
    private let tune: Tune

    init(tune: Tune) {
        self.tune = tune
        let rate = Double(Tune.sampleRate)
        let rendered = AVAudioFormat(
            commonFormat: .pcmFormatFloat32, sampleRate: rate, channels: 2, interleaved: true)!
        let node = AVAudioSourceNode(format: rendered) { [tune] _, _, frames, buffers in
            let buffer = UnsafeMutableAudioBufferListPointer(buffers)[0]
            guard let out = buffer.mData?.assumingMemoryBound(to: Float.self) else { return noErr }
            tune.render(into: out, frames: Int(frames))
            return noErr
        }
        engine.attach(node)
        engine.connect(
            node, to: engine.mainMixerNode,
            format: AVAudioFormat(standardFormatWithSampleRate: rate, channels: 2))
    }

    deinit { engine.stop() }

    /// How many frames the speaker is behind the samples being rendered. Over
    /// Bluetooth it can be a good part of a second.
    var delay: Int {
        let latency = engine.outputNode.presentationLatency * Double(Tune.sampleRate)
        return latency.isFinite ? Int(min(max(latency, 0), 48_000)) : 0
    }

    func play() throws {
        tune.setPlaying(true)
        if !engine.isRunning { try engine.start() }
    }

    func pause() {
        tune.setPlaying(false)
        engine.pause()
    }
}
