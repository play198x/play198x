import SwiftUI

/// The width of the pattern's row numbers, which the channel strips line up with.
private let gutter: CGFloat = 30
private let gap: CGFloat = 6

struct TuneView: View {
    let tune: Tune
    let fileName: String
    @State private var player: TunePlayer

    init(tune: Tune, fileName: String) {
        self.tune = tune
        self.fileName = fileName
        _player = State(initialValue: TunePlayer(tune: tune))
    }

    var body: some View {
        VStack(spacing: 12) {
            HStack(spacing: 16) {
                Button(action: player.toggle) {
                    Label(
                        player.isPlaying ? "Pause" : "Play",
                        systemImage: player.isPlaying ? "pause.fill" : "play.fill"
                    )
                    .labelStyle(.iconOnly)
                    .font(.title)
                    .frame(width: 36, height: 36)
                }
                .keyboardShortcut(.space, modifiers: [])
                .help(player.isPlaying ? "Pause (Space)" : "Play (Space)")
                VStack(alignment: .leading, spacing: 4) {
                    Text(tune.title.isEmpty ? fileName : tune.title)
                        .font(.title2.weight(.semibold))
                        .lineLimit(1)
                        .textSelection(.enabled)
                    TimeSlider(player: player)
                    if let problem = player.problem {
                        Text(problem).foregroundStyle(.red)
                    }
                }
            }
            HStack(spacing: gap) {
                ForEach(0..<Int(tune.info.channels), id: \.self) { channel in
                    ChannelStrip(player: player, channel: channel)
                }
            }
            .padding(.leading, gutter)
            .frame(height: 92)
            TimelineView(.animation(paused: !player.isPlaying)) { _ in
                let _ = player.seeks
                let position = player.position
                PatternGrid(
                    tune: tune, pattern: Int(position.pattern), row: Int(position.row), muted: player.muted
                )
                .equatable()
            }
        }
        .padding()
        .details { TuneDetails(tune: tune, sounding: player.sounding) }
        .task { await player.watchOutput() }
        .task { await player.watchSamples() }
        .onDisappear { player.pause() }
    }
}

/// The time so far, and a slider that goes to wherever it is let go.
private struct TimeSlider: View {
    let player: TunePlayer
    @State private var isDragging = false
    @State private var target = 0.0

    var body: some View {
        TimelineView(.periodic(from: .now, by: 0.1)) { _ in
            let _ = player.seeks
            let position = player.position
            let time = isDragging ? target : Double(position.time_ms) / 1_000
            VStack(alignment: .leading, spacing: 2) {
                HStack {
                    Text(clock(time))
                    Slider(
                        value: Binding(get: { time }, set: { move(to: $0) }), in: 0...max(player.tune.duration, 0.1)
                    ) {
                        Text("Time")
                    } onEditingChanged: { editing in
                        if editing { target = time }
                        isDragging = editing
                        if !editing { player.seek(to: target) }
                    }
                    .labelsHidden()
                    .controlSize(.small)
                    .accessibilityValue(clock(time))
                    Text(clock(player.tune.duration))
                }
                Text("Position \(position.order + 1) of \(player.tune.info.orders), row \(position.row)")
                    .font(.caption)
            }
            .monospacedDigit()
            .foregroundStyle(.secondary)
        }
    }

    private func move(to time: Double) {
        target = time
        // The keyboard and VoiceOver move the slider without dragging it.
        if !isDragging { player.seek(to: time) }
    }
}

func clock(_ seconds: Double) -> String {
    Duration.seconds(seconds.rounded(.down)).formatted(.time(pattern: .minuteSecond))
}

/// One channel's wave, note and sample. Click to mute it.
private struct ChannelStrip: View {
    let player: TunePlayer
    let channel: Int

    var body: some View {
        let isMuted = player.muted.contains(channel)
        Button {
            if NSEvent.modifierFlags.contains(.option) {
                player.toggleSolo(channel)
            } else {
                player.toggleMute(channel)
            }
        } label: {
            TimelineView(.animation(paused: !player.isPlaying)) { _ in
                let _ = player.seeks
                let (note, sample) = sounding
                VStack(alignment: .leading, spacing: 2) {
                    HStack {
                        Text("\(channel + 1)").foregroundStyle(.secondary)
                        Text(note)
                        Spacer()
                        Image(systemName: isMuted ? "speaker.slash.fill" : "speaker.wave.2.fill")
                            .foregroundStyle(isMuted ? .primary : .tertiary)
                    }
                    .font(.caption.monospaced())
                    Wave(samples: player.wave(channel: channel, count: Wave.width * 2))
                    Text(sample)
                        .font(.caption2.monospaced())
                        .lineLimit(1)
                        .foregroundStyle(.secondary)
                }
                .opacity(isMuted ? 0.4 : 1)
            }
            .padding(6)
            .background(.quinary, in: .rect(cornerRadius: 6))
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .help("Click to mute channel \(channel + 1). Option-click to play it alone.")
        .contextMenu {
            Button(isMuted ? "Unmute" : "Mute") { player.toggleMute(channel) }
            Button("Play Only This Channel") { player.toggleSolo(channel) }
            Button("Play All Channels") { player.mute([]) }
        }
        .accessibilityLabel("Channel \(channel + 1)")
        .accessibilityValue(isMuted ? "Muted" : "Playing")
    }

    private var sounding: (note: String, sample: String) {
        let position = player.position
        let samples = [position.samples.0, position.samples.1, position.samples.2, position.samples.3]
        let notes = [position.notes.0, position.notes.1, position.notes.2, position.notes.3]
        guard samples.indices.contains(channel), samples[channel] > 0 else { return ("", " ") }
        let slot = Int(samples[channel])
        let name = player.tune.sampleNames.indices.contains(slot - 1) ? player.tune.sampleNames[slot - 1] : ""
        return (Notes.name(notes[channel]), "\(slot) \(name)")
    }
}

/// A channel's wave, held still by starting where it rises through zero.
struct Wave: View {
    /// Frames across: 16 ms.
    nonisolated static let width = 768
    let samples: [Int8]

    var body: some View {
        Canvas { context, size in
            let start = Self.start(of: samples)
            let shown = samples[start..<min(start + Self.width, samples.count)]
            guard shown.count > 1 else { return }
            var path = Path()
            for (index, sample) in shown.enumerated() {
                let point = CGPoint(
                    x: size.width * CGFloat(index) / CGFloat(shown.count - 1),
                    y: size.height / 2 * (1 - CGFloat(sample) / 128))
                if index == 0 { path.move(to: point) } else { path.addLine(to: point) }
            }
            context.stroke(path, with: .style(.tint), lineWidth: 1)
        }
        .accessibilityHidden(true)
    }

    nonisolated static func start(of samples: [Int8]) -> Int {
        let last = max(samples.count - width, 0)
        return (0..<last).first { samples[$0] < 0 && samples[$0 + 1] >= 0 } ?? last
    }
}

enum Notes {
    private static let names = ["C-", "C#", "D-", "D#", "E-", "F-", "F#", "G-", "G#", "A-", "A#", "B-"]

    /// A note as trackers write it. Notes count from 1 at C-1.
    static func name(_ note: UInt8) -> String {
        note == 0 ? "···" : "\(names[(Int(note) - 1) % 12])\((Int(note) - 1) / 12 + 1)"
    }

    /// Note, sample and effect, with dots for what is empty.
    static func text(_ cell: P198Cell) -> String {
        let sample = cell.sample == 0 ? "··" : String(format: "%02d", cell.sample)
        let effect =
            cell.effect == 0 && cell.param == 0 ? "···" : String(format: "%X%02X", cell.effect, cell.param)
        return "\(name(cell.note)) \(sample) \(effect)"
    }
}

/// The pattern as a tracker shows it, with the row being heard in the middle.
struct PatternGrid: View, Equatable {
    let tune: Tune
    let pattern: Int
    let row: Int
    let muted: Set<Int>
    private static let rowHeight: CGFloat = 16

    nonisolated static func == (a: Self, b: Self) -> Bool {
        a.tune === b.tune && a.pattern == b.pattern && a.row == b.row && a.muted == b.muted
    }

    var body: some View {
        Canvas { context, size in
            let channels = Int(tune.info.channels)
            let column = (size.width - gutter + gap) / CGFloat(max(channels, 1))
            let middle = ((size.height - Self.rowHeight) / 2).rounded()
            let reach = Int(middle / Self.rowHeight) + 1
            for line in max(row - reach, 0)...min(row + reach, 63) {
                let y = middle + CGFloat(line - row) * Self.rowHeight
                let strip = CGRect(x: 0, y: y, width: size.width, height: Self.rowHeight)
                if line == row {
                    context.fill(Path(roundedRect: strip, cornerRadius: 3), with: .style(.tint.opacity(0.3)))
                } else if line % 4 == 0 {
                    context.fill(Path(strip), with: .style(.quinary))
                }
                func draw(_ text: String, x: CGFloat, _ style: some ShapeStyle, opacity: Double = 1) {
                    let text = Text(text).font(.system(size: 11, design: .monospaced)).foregroundStyle(style)
                    var context = context
                    context.opacity = opacity
                    context.draw(text, at: CGPoint(x: x, y: strip.midY), anchor: .leading)
                }
                draw(String(format: "%02d", line), x: 6, .secondary)
                for channel in 0..<channels {
                    let cell = tune.cell(pattern: pattern, row: line, channel: channel)
                    let isEmpty = cell.note == 0 && cell.sample == 0 && cell.effect == 0 && cell.param == 0
                    draw(
                        Notes.text(cell), x: gutter + column * CGFloat(channel) + 6,
                        isEmpty ? .tertiary : .primary, opacity: muted.contains(channel) ? 0.4 : 1)
                }
            }
        }
        .accessibilityElement()
        .accessibilityLabel("Pattern \(pattern), row \(row)")
    }
}

private struct TuneDetails: View {
    let tune: Tune
    let sounding: Set<Int>

    var body: some View {
        Form {
            Section("Details") {
                LabeledContent("Format", value: "ProTracker (\(tune.formatTag))")
                LabeledContent("Length", value: length)
                LabeledContent("Channels", value: "\(tune.info.channels)")
                LabeledContent("Patterns", value: "\(tune.info.patterns)")
            }
            Section("Samples") {
                ForEach(Array(tune.sampleNames.enumerated()), id: \.offset) { slot, name in
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Text("\(slot + 1)")
                            .foregroundStyle(.secondary)
                            .frame(width: 18, alignment: .trailing)
                        Text(name).textSelection(.enabled)
                    }
                    .font(.caption.monospaced())
                    .listRowBackground(sounding.contains(slot) ? Color.accentColor.opacity(0.3) : nil)
                }
            }
        }
        .formStyle(.grouped)
    }

    private var length: String {
        tune.info.loops ? "\(clock(tune.duration)), then loops" : clock(tune.duration)
    }
}
