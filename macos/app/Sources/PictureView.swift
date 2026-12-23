import SwiftUI

struct PictureView: View {
    let picture: Picture
    let fileName: String
    @AppStorage("showsPictureDetails") private var showsDetails = true

    var body: some View {
        PictureCanvas(picture: picture)
            .accessibilityLabel(fileName)
            .inspector(isPresented: $showsDetails) {
                PictureDetails(picture: picture)
                    .inspectorColumnWidth(min: 220, ideal: 240, max: 360)
            }
            .toolbar {
                Button {
                    showsDetails.toggle()
                } label: {
                    Label(
                        showsDetails ? "Hide Details" : "Show Details", systemImage: "sidebar.trailing")
                }
                .keyboardShortcut("i")
                .help(showsDetails ? "Hide the details (Command-I)" : "Show the details (Command-I)")
            }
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

private struct PictureDetails: View {
    let picture: Picture

    var body: some View {
        Form {
            Section {
                LabeledContent("Format", value: picture.format)
                LabeledContent("Size", value: "\(picture.image.width) × \(picture.image.height)")
                if let shape { LabeledContent("Pixels", value: shape) }
                LabeledContent("Palette", value: "\(picture.palette.count) colours")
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
