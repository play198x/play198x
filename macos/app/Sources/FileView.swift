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
