import SwiftUI

/// The width of the pattern's row numbers, which the channel strips line up with.
private let gutter: CGFloat = 30
private let gap: CGFloat = 6

struct TuneView: View {
    let fileName: String
    @State private var player: TunePlayer
    @State private var songProblem: String?

    init(tune: Tune, fileName: String) {
        self.fileName = fileName
        _player = State(initialValue: TunePlayer(tune: tune))
    }

    private var tune: Tune { player.tune }

    /// The names in an `.ay` file belong to its songs, not to the whole file, so
    /// the song picker shows them when there are several.
    private var heading: String {
        let namesSongs = tune.info.kind == P198_KIND_AY && tune.info.songs > 1
        return tune.title.isEmpty || namesSongs ? fileName : tune.title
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
                    Text(heading)
                        .font(.title2.weight(.semibold))
                        .lineLimit(1)
                        .textSelection(.enabled)
                    if tune.canSeek { TimeSlider(player: player) } else { TimeSoFar(player: player) }
                    if let problem = player.problem ?? songProblem {
                        Text(problem).foregroundStyle(.red)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            if tune.info.songs > 1 {
                SongPicker(tune: tune, choose: choose)
            }
            HStack(spacing: gap) {
                ForEach(0..<Int(tune.info.channels), id: \.self) { channel in
                    ChannelStrip(player: player, channel: channel)
                }
            }
            .padding(.leading, tune.isModule ? gutter : 0)
            .frame(minHeight: 92, maxHeight: tune.isModule ? 92 : .infinity)
            if tune.isModule {
                TimelineView(.animation(paused: !player.isPlaying)) { _ in
                    let _ = player.seeks
                    let position = player.position
                    PatternGrid(
                        tune: tune, pattern: Int(position.pattern), row: Int(position.row), muted: player.muted
                    )
                    .equatable()
                }
            }
        }
        .padding()
        .details { TuneDetails(tune: tune, sounding: player.sounding) }
        .task(id: ObjectIdentifier(player)) { await player.watchOutput() }
        .task(id: ObjectIdentifier(player)) { await player.watchSong() }
        .onChange(of: player.hasEnded) { _, hasEnded in
            // Ready to play again from the start.
            if hasEnded { open(song: Int(tune.info.song), playing: false) }
        }
        .onDisappear { player.pause() }
    }

    private func choose(_ song: Int) { open(song: song, playing: player.isPlaying) }

    private func open(song: Int, playing: Bool) {
        do {
            let next = TunePlayer(tune: try tune.song(song))
            next.mute(player.muted)
            player.pause()
            player = next
            songProblem = nil
            if playing { next.play() }
        } catch {
            songProblem = "Song \(song + 1) can't be played. \(error.localizedDescription)"
        }
    }
}

/// Chooses among the songs in one file.
private struct SongPicker: View {
    let tune: Tune
    let choose: (Int) -> Void

    var body: some View {
        let song = Int(tune.info.song)
        let last = Int(tune.info.songs) - 1
        HStack {
            Button("Previous Song", systemImage: "backward.end.fill") { choose(song - 1) }
                .disabled(song == 0)
                .keyboardShortcut(.leftArrow)
                .help("Previous song (Command-Left Arrow)")
            Picker("Song", selection: Binding(get: { song }, set: { choose($0) })) {
                ForEach(0...last, id: \.self) { index in
                    let name = tune.songNames[index]
                    Text(name.isEmpty ? "Song \(index + 1) of \(last + 1)" : "\(index + 1). \(name)").tag(index)
                }
            }
            .labelsHidden()
            // Built with the macOS 26 SDK, the menu inherits the buttons' style
            // and hides the song's name.
            .labelStyle(.titleOnly)
            Button("Next Song", systemImage: "forward.end.fill") { choose(song + 1) }
                .disabled(song == last)
                .keyboardShortcut(.rightArrow)
                .help("Next song (Command-Right Arrow)")
        }
        .labelStyle(.iconOnly)
    }
}

/// The time so far in a tune that can't go to another time.
private struct TimeSoFar: View {
    let player: TunePlayer

    var body: some View {
        TimelineView(.periodic(from: .now, by: 0.1)) { _ in
            let time = Double(player.position.time_ms) / 1_000
            let duration = player.tune.duration
            HStack {
                Text(clock(time))
                if duration > 0 {
                    ProgressView(value: min(time, duration), total: duration)
                        .accessibilityLabel("Time")
                    Text(clock(duration))
                }
            }
            .monospacedDigit()
            .foregroundStyle(.secondary)
        }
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
                if player.tune.isModule {
                    Text("Position \(position.order + 1) of \(player.tune.info.orders), row \(position.row)")
                        .font(.caption)
                }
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
        let name = player.tune.channelName(channel)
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
                    let name = Text(name).foregroundStyle(.secondary)
                    // Always as wide as a note, so that the layout holds still.
                    let note = Text(note.padding(toLength: max(note.count, 3), withPad: " ", startingAt: 0))
                    let speaker = Image(systemName: isMuted ? "speaker.slash.fill" : "speaker.wave.2.fill")
                        .foregroundStyle(isMuted ? .primary : .tertiary)
                    ViewThatFits(in: .horizontal) {
                        HStack { name; note; Spacer(minLength: 0); speaker }
                        VStack(alignment: .leading, spacing: 2) {
                            name
                            HStack { note; Spacer(minLength: 0); speaker }
                        }
                    }
                    .lineLimit(1)
                    .font(.caption.monospaced())
                    Wave(samples: player.wave(channel: channel, count: Wave.width * 2))
                    if player.tune.isModule {
                        Text(sample)
                            .font(.caption2.monospaced())
                            .lineLimit(1)
                            .foregroundStyle(.secondary)
                    }
                }
                .opacity(isMuted ? 0.4 : 1)
            }
            .padding(6)
            .background(.quinary, in: .rect(cornerRadius: 6))
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .help("Click to mute \(spoken). Option-click to play it alone.")
        .contextMenu {
            Button(isMuted ? "Unmute" : "Mute") { player.toggleMute(channel) }
            Button("Play Only This Channel") { player.toggleSolo(channel) }
            Button("Play All Channels") { player.mute([]) }
        }
        .accessibilityLabel(spoken.capitalized)
        .accessibilityValue(isMuted ? "Muted" : "Playing")
    }

    private var spoken: String {
        let name = player.tune.channelName(channel)
        if name.count == 1 { return "channel \(name)" }
        // One of two sound chips, each playing to a speaker.
        if name.count == 2 { return "\(name.first == "L" ? "left" : "right") channel \(name.suffix(1))" }
        return name.hasPrefix("Pulse") ? name.lowercased() : "the \(name.lowercased())"
    }

    private var sounding: (note: String, sample: String) {
        let position = player.position
        let (s, n) = (position.samples, position.notes)
        let samples = [s.0, s.1, s.2, s.3, s.4, s.5, s.6, s.7]
        let notes = [n.0, n.1, n.2, n.3, n.4, n.5, n.6, n.7]
        if !player.tune.isModule {
            return (notes.indices.contains(channel) ? Notes.name(midi: notes[channel]) : "", "")
        }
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

    /// The nearest note to a chip's pitch, with A-4 at 440 Hz.
    static func name(midi note: UInt8) -> String {
        note < 12 ? "" : "\(names[Int(note) % 12])\(Int(note) / 12 - 1)"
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

    private var commentLabel: String {
        switch tune.info.kind {
        case P198_KIND_SID: "Released"
        case P198_KIND_NSF, P198_KIND_GBS: "Copyright"
        case P198_KIND_SAP: "Date"
        case P198_KIND_SPC: "Game"
        default: "Notes"
        }
    }

    var body: some View {
        Form {
            Section("Details") {
                LabeledContent("Format", value: tune.format)
                if !tune.author.isEmpty { LabeledContent("Author", value: tune.author) }
                if !tune.comment.isEmpty {
                    LabeledContent(commentLabel, value: tune.comment)
                }
                LabeledContent("Length", value: length)
                if tune.info.songs > 1 { LabeledContent("Songs", value: "\(tune.info.songs)") }
                if tune.isModule {
                    LabeledContent("Channels", value: "\(tune.info.channels)")
                    LabeledContent("Patterns", value: "\(tune.info.patterns)")
                }
            }
            .textSelection(.enabled)
            if tune.isModule { samples }
        }
        .formStyle(.grouped)
    }

    private var samples: some View {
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

    private var length: String {
        if tune.duration == 0 { return "Not set by the file" }
        return tune.info.loops ? "\(clock(tune.duration)), then loops" : clock(tune.duration)
    }
}
