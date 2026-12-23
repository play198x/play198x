import SwiftUI
import UniformTypeIdentifiers

/// One opened file. A file that can't be read still opens, so its window can
/// say why.
struct RetroFile: FileDocument {
    /// Amiga modules are often named `mod.title`, so an extension proves
    /// nothing. The core identifies the bytes.
    static let readableContentTypes: [UTType] = [.data]

    let name: String
    let media: Result<Media, OpenError>

    init(name: String, data: Data) {
        self.name = name
        media = Result { try Media(data: data, name: name) }
            .mapError { $0 as? OpenError ?? OpenError(message: $0.localizedDescription) }
    }

    init(configuration: ReadConfiguration) throws {
        guard let data = configuration.file.regularFileContents else {
            throw CocoaError(.fileReadCorruptFile)
        }
        self.init(name: configuration.file.filename ?? "file", data: data)
    }

    /// Play198x is read-only.
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        throw CocoaError(.featureUnsupported)
    }
}
