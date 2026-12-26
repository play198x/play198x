import SwiftUI

struct FilmView: View {
    let fileName: String
    @State private var player: FilmPlayer

    init(film: Film, fileName: String) {
        self.fileName = fileName
        _player = State(initialValue: FilmPlayer(film: film))
    }

    var body: some View {
        VStack(spacing: 0) {
            if let picture = player.picture {
                PictureCanvas(picture: picture).accessibilityLabel(fileName)
            }
            Divider()
            FilmControls(player: player).padding(10)
        }
        .background {
            TimelineView(.animation(paused: !player.isPlaying)) { timeline in
                Color.clear.onChange(of: timeline.date) { _, now in player.tick(at: now) }
            }
        }
        .details {
            if let picture = player.picture {
                PictureDetails(picture: picture, film: player)
            }
        }
        .onDisappear { player.pause() }
    }
}

private struct FilmControls: View {
    @Bindable var player: FilmPlayer

    /// Frames a second, for each whole number of sixtieths worth offering.
    private static let speeds = [
        (60, 1), (30, 2), (20, 3), (15, 4), (12, 5), (10, 6), (6, 10), (5, 12), (2, 30), (1, 60),
    ]

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 10) {
                buttons
                position.frame(minWidth: 180)
                options
            }
            VStack(spacing: 8) {
                position
                HStack(spacing: 10) {
                    buttons
                    Spacer(minLength: 0)
                    options
                }
            }
        }
        .labelStyle(.iconOnly)
    }

    @ViewBuilder private var buttons: some View {
        Button(action: player.toggle) {
            Label(
                player.isPlaying ? "Pause" : "Play",
                systemImage: player.isPlaying ? "pause.fill" : "play.fill"
            )
            .frame(width: 16)
        }
        .keyboardShortcut(.space, modifiers: [])
        .help(player.isPlaying ? "Pause (Space)" : "Play (Space)")
        Button { player.step(-1) } label: { Label("Previous Frame", systemImage: "backward.frame.fill") }
            .keyboardShortcut(.leftArrow, modifiers: [])
            .help("Previous frame (Left Arrow)")
            .disabled(player.frame == 0)
        Button { player.step(1) } label: { Label("Next Frame", systemImage: "forward.frame.fill") }
            .keyboardShortcut(.rightArrow, modifiers: [])
            .help("Next frame (Right Arrow)")
            .disabled(player.frame + 1 >= player.frames)
    }

    private var position: some View {
        HStack(spacing: 10) {
            Slider(
                value: Binding(get: { Double(player.frame) }, set: { player.show(Int($0.rounded())) }),
                in: 0...Double(max(player.frames - 1, 1))
            ) {
                Text("Frame")
            }
            .labelsHidden()
            .accessibilityValue("Frame \(player.frame + 1) of \(player.frames)")
            Text("\(player.frame + 1) of \(player.frames)")
                .monospacedDigit()
                .foregroundStyle(.secondary)
                .fixedSize()
        }
    }

    @ViewBuilder private var options: some View {
        Toggle(isOn: $player.isLooping) { Label("Loop", systemImage: "repeat") }
            .toggleStyle(.button)
            .help(player.isLooping ? "Stop at the end" : "Play again from the start at the end")
        Picker("Speed", selection: $player.jiffies) {
            Text((player.setsSpeed ? "File's Speed" : "Not Set") + (player.rate > 0 ? " (\(player.rate) fps)" : ""))
                    .tag(0)
            Divider()
            ForEach(Self.speeds, id: \.1) { rate, jiffies in Text("\(rate) fps").tag(jiffies) }
        }
        .labelsHidden()
        // Built with the macOS 26 SDK, the menu inherits the buttons' style and
        // hides the speed.
        .labelStyle(.titleOnly)
        .fixedSize()
        .help(
            player.setsSpeed
                ? "How fast to play" : "This file doesn't say how fast it plays, so choose what looks right")
    }
}
