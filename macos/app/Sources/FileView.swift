import SwiftUI

struct FileView: View {
    let file: RetroFile
    @Environment(\.openDocument) private var openDocument

    var body: some View {
        MediaView(media: file.media, name: file.name)
        .frame(minWidth: 380, minHeight: 320)
        .dropDestination(for: URL.self) { urls, _ in
            Task { for url in urls { try? await openDocument(at: url) } }
            return !urls.isEmpty
        }
    }
}

struct MediaView: View {
    let media: Result<Media, OpenError>
    let name: String

    var body: some View {
        switch media {
        case .success(.tune(let tune)):
            TuneView(tune: tune, fileName: name)
        case .success(.picture(let picture)):
            PictureView(picture: picture, fileName: name)
        case .success(.archive(let archive)):
            ArchiveView(archive: archive)
        case .failure(let error):
            ContentUnavailableView(
                "Can't Open \(name)", systemImage: "questionmark.folder",
                description: Text(error.message))
        }
    }
}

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
        VStack(spacing: 0) {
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
                        .textSelection(.enabled)
                    TimelineView(.periodic(from: .now, by: 0.1)) { _ in
                        PositionView(position: tune.position, orders: tune.info.orders)
                    }
                    if let problem = player.problem {
                        Text(problem).foregroundStyle(.red)
                    }
                }
            }
            .padding()
            Divider()
            TuneDetails(tune: tune)
        }
        .task { await player.watchOutput() }
        .onDisappear { player.pause() }
    }
}

private struct PositionView: View {
    let position: P198Position
    let orders: UInt32

    var body: some View {
        ProgressView(value: Double(min(position.order + 1, orders)), total: Double(max(orders, 1))) {
            Text("Position \(position.order + 1) of \(orders), row \(position.row)")
                .font(.callout.monospacedDigit())
                .foregroundStyle(.secondary)
        }
    }
}

private struct TuneDetails: View {
    let tune: Tune

    var body: some View {
        Form {
            Section("Details") {
                LabeledContent("Format", value: "ProTracker module (\(tune.formatTag))")
                LabeledContent("Length", value: length)
                LabeledContent("Channels", value: "\(tune.info.channels)")
                LabeledContent("Patterns", value: "\(tune.info.patterns)")
            }
            Section("Samples") {
                ForEach(Array(tune.sampleNames.enumerated()), id: \.offset) { slot, name in
                    HStack(alignment: .firstTextBaseline) {
                        Text("\(slot + 1)")
                            .foregroundStyle(.secondary)
                            .frame(width: 24, alignment: .trailing)
                        Text(name).textSelection(.enabled)
                    }
                    .font(.body.monospaced())
                }
            }
        }
        .formStyle(.grouped)
    }

    private var length: String {
        let time = Duration.milliseconds(tune.info.duration_ms)
            .formatted(.time(pattern: .minuteSecond))
        return tune.info.loops ? "\(time), then loops" : time
    }
}
