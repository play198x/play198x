import SwiftUI

/// What is inside an archive or disk image, with the chosen file beside the list.
struct ArchiveView: View {
    let archive: Archive
    @State private var folders: [Archive.Folder]?
    @State private var selection: [Int]?
    @State private var opened: (item: Archive.Item, media: Result<Media, OpenError>)?

    var body: some View {
        NavigationSplitView {
            List(selection: $selection) {
                ForEach(folders ?? []) { folder in
                    Section(folder.path) {
                        ForEach(folder.items) { ItemRow(item: $0) }
                    }
                }
            }
            .navigationSplitViewColumnWidth(min: 180, ideal: 230, max: 320)
            .overlay {
                if folders == nil { ProgressView("Looking inside…") }
            }
        } detail: {
            if let opened {
                // A new identity for each file, so nothing carries over.
                MediaView(media: opened.media, name: opened.item.name).id(opened.item.id)
            } else if folders != nil {
                ContentUnavailableView("Choose a File", systemImage: "doc")
            }
        }
        .task {
            let found = await archive.contents()
            guard !Task.isCancelled else { return }
            folders = found
            selection = found.lazy.flatMap(\.items).first(where: \.opens)?.id
        }
        .task(id: selection) {
            guard let item = folders?.lazy.flatMap(\.items).first(where: { $0.id == selection }) else {
                opened = nil
                return
            }
            let media = await archive.open(item.id)
            if !Task.isCancelled { opened = (item, media) }
        }
    }
}

private struct ItemRow: View {
    let item: Archive.Item

    var body: some View {
        VStack(alignment: .leading) {
            Text(item.name).lineLimit(1).truncationMode(.middle)
            Text(item.kind ?? "Not recognised")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        .opacity(item.opens ? 1 : 0.5)
        .help(item.name)
    }
}
