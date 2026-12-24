import SwiftUI

struct PictureView: View {
    let picture: Picture
    let fileName: String
    @State private var player: MotionPlayer
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    init(picture: Picture, fileName: String) {
        self.picture = picture
        self.fileName = fileName
        _player = State(initialValue: MotionPlayer(picture: picture))
    }

    var body: some View {
        VStack(spacing: 0) {
            PictureCanvas(picture: player.picture).accessibilityLabel(fileName)
            if let motion = player.motion {
                Divider()
                MotionControl(player: player, motion: motion).padding(10)
            }
        }
        .task(id: player.isMoving) {
            // Colours cycle up to 60 times a second. Flashing is far slower.
            let interval = player.motion?.cycles == true ? 1.0 / 60 : 1.0 / 20
            while player.isMoving, !Task.isCancelled {
                player.tick(at: .now)
                try? await Task.sleep(for: .seconds(interval))
            }
        }
        .details { PictureDetails(picture: picture) }
        .onAppear { player.start(reducingMotion: reduceMotion) }
        .onDisappear { player.isMoving = false }
    }
}

private struct MotionControl: View {
    @Bindable var player: MotionPlayer
    let motion: PictureMotion

    var body: some View {
        Toggle(isOn: $player.isMoving) {
            Label(
                motion.cycles ? "Cycle Colours" : "Flash",
                systemImage: motion.cycles ? "arrow.trianglehead.2.clockwise" : "bolt.fill")
        }
        .toggleStyle(.button)
        .keyboardShortcut(.space, modifiers: [])
        .help(player.isMoving ? "Show the picture still (Space)" : "Show the colours moving (Space)")
    }
}

struct PictureCanvas: View {
    let picture: Picture
    @Environment(\.displayScale) private var displayScale

    var body: some View {
        GeometryReader { geometry in
            let (size, isExact) = picture.displaySize(in: geometry.size, scale: displayScale)
            Image(picture.image, scale: 1, label: Text(picture.format))
                .resizable()
                .interpolation(isExact ? .none : .high)
                .frame(width: size.width, height: size.height)
                // Start on a whole screen pixel, or edges blur.
                .offset(
                    x: margin(geometry.size.width - size.width),
                    y: margin(geometry.size.height - size.height))
        }
        .background(Color(nsColor: .underPageBackgroundColor))
    }

    private func margin(_ space: CGFloat) -> CGFloat {
        (space / 2 * displayScale).rounded(.down) / displayScale
    }
}

struct PictureDetails: View {
    let picture: Picture
    var film: FilmPlayer?

    var body: some View {
        Form {
            Section {
                LabeledContent("Format", value: picture.format)
                LabeledContent("Size", value: "\(picture.image.width) × \(picture.image.height)")
                if let shape { LabeledContent("Pixels", value: shape) }
                LabeledContent("Palette", value: "\(picture.palette.count) colours")
                if let ranges = picture.motion?.ranges, ranges > 0 {
                    LabeledContent("Cycling", value: ranges == 1 ? "1 range" : "\(ranges) ranges")
                }
                if let film {
                    LabeledContent("Frames", value: "\(film.frames)")
                    LabeledContent("Speed", value: speed(of: film))
                }
            } header: {
                Text("Details")
            } footer: {
                if picture.isGuess {
                    Text("This kind of file doesn't say what it is. Play198x went by its size.")
                }
            }
            Section("Palette") {
                // Eight to a row puts each bright Spectrum colour under its normal one.
                LazyVGrid(columns: Array(repeating: GridItem(spacing: 4), count: 8), spacing: 4) {
                    ForEach(Array(picture.palette.enumerated()), id: \.offset) { index, colour in
                        Swatch(index: index, colour: colour)
                    }
                }
            }
        }
        .formStyle(.grouped)
    }

    private func speed(of film: FilmPlayer) -> String {
        guard film.setsSpeed else { return "Not set by the file" }
        return film.rate > 0 ? "\(film.rate) frames a second" : "Set for each frame"
    }

    private var shape: String? {
        let (width, height) = (picture.pixelWidth, picture.pixelHeight)
        return width == height ? nil : width > height ? "Wide (\(width):\(height))" : "Tall (\(width):\(height))"
    }
}

private struct Swatch: View {
    let index: Int
    let colour: Picture.Colour

    var body: some View {
        let name = String(format: "Colour %d: #%02X%02X%02X", index, colour.red, colour.green, colour.blue)
        RoundedRectangle(cornerRadius: 4)
            .fill(
                Color(
                    .sRGB, red: Double(colour.red) / 255, green: Double(colour.green) / 255,
                    blue: Double(colour.blue) / 255))
            .strokeBorder(.separator)
            .frame(height: 22)
            .help(name)
            .accessibilityElement()
            .accessibilityLabel(name)
    }
}
