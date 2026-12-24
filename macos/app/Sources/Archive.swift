import Foundation

/// An archive or disk image with several files in it.
///
/// Sendable because the bridge's archive calls are safe from any thread.
final class Archive: @unchecked Sendable {
    struct Item: Identifiable, Sendable, Equatable {
        /// The file's place in each archive on the way down to it.
        let id: [Int]
        let name: String
        /// `nil` when Play198x doesn't recognise the file.
        let kind: String?
        let opens: Bool
    }

    /// The files in one folder.
    struct Folder: Identifiable, Sendable, Equatable {
        /// Unlike any item's, or selecting the first file would select its folder.
        var id: String { "folder \(items[0].id)" }
        /// Empty at the top level.
        let path: String
        var items: [Item]
    }

    /// A damaged archive can nest for ever.
    private static let maxDepth = 4

    private let handle: OpaquePointer

    init(handle: OpaquePointer) { self.handle = handle }

    deinit { p198_archive_free(handle) }

    /// Everything inside, including archives within this one. It reads every
    /// file, so it runs off the main thread and stops if cancelled.
    nonisolated func contents() async -> [Folder] { folders(id: [], path: "") }

    /// Opens the file with this `Item.id`, off the main thread.
    nonisolated func open(_ id: [Int]) async -> Result<Media, OpenError> {
        Media.result {
            var archive = self
            for index in id.dropLast() {
                guard case .archive(let inner) = try archive.media(at: index) else {
                    throw OpenError(message: "There is no such file in here.")
                }
                archive = inner
            }
            return try archive.media(at: id.last ?? 0)
        }
    }

    private func folders(id: [Int], path: String) -> [Folder] {
        var folders: [Folder] = []
        var places: [String: Int] = [:]
        var inner: [Folder] = []
        for index in 0..<p198_archive_count(handle) where !Task.isCancelled {
            let full = bridgeText { p198_archive_path(handle, index, $0, $1) }
            let split = full.lastIndex(of: "/")
            let name = split.map { String(full[full.index(after: $0)...]) } ?? full
            let folder = [path, split.map { String(full[..<$0]) } ?? ""]
                .filter { !$0.isEmpty }.joined(separator: "/")
            let kind = p198_archive_kind(handle, index)
            if kind.is_archive, id.count + 1 < Self.maxDepth,
                case .archive(let archive)? = try? media(at: index)
            {
                inner += archive.folders(
                    id: id + [index], path: folder.isEmpty ? name : "\(folder)/\(name)")
                continue
            }
            let item = Item(
                id: id + [index], name: name, kind: kind.name.map { String(cString: $0) },
                opens: kind.opens && !kind.is_archive)
            if let place = places[folder] {
                folders[place].items.append(item)
            } else {
                places[folder] = folders.count
                folders.append(Folder(path: folder, items: [item]))
            }
        }
        return folders + inner
    }

    private func media(at index: Int) throws -> Media {
        try Media.opening { p198_archive_open(handle, index, Tune.sampleRate, $0, $1) }
    }
}
