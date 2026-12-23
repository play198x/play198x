import Foundation

struct OpenError: LocalizedError {
    let message: String
    var errorDescription: String? { message }
}

/// What a file turned out to hold.
enum Media: Sendable {
    case tune(Tune)
    case picture(Picture)
    case film(Film)
    case archive(Archive)

    init(data: Data, name: String) throws {
        self = try Self.opening { error, capacity in
            data.withUnsafeBytes { bytes in
                p198_open(
                    bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count, name,
                    Tune.sampleRate, error, capacity)
            }
        }
    }

    /// Takes over whatever `open` returns, or throws the message it wrote.
    static func opening(_ open: (UnsafeMutablePointer<CChar>, Int) -> P198File) throws -> Media {
        var error = [CChar](repeating: 0, count: 1_024)
        let file = error.withUnsafeMutableBufferPointer { open($0.baseAddress!, $0.count) }
        if let tune = file.tune { return .tune(Tune(handle: tune)) }
        if let animation = file.animation { return .film(Film(handle: animation)) }
        if let archive = file.archive { return .archive(Archive(handle: archive)) }
        if let picture = file.picture {
            defer { p198_picture_free(picture) }
            return .picture(try Picture(info: p198_picture_info(picture)))
        }
        let message = error.prefix { $0 != 0 }.map(UInt8.init(bitPattern:))
        throw OpenError(message: String(decoding: message, as: UTF8.self))
    }

    static func result(_ open: () throws -> Media) -> Result<Media, OpenError> {
        Result(catching: open)
            .mapError { $0 as? OpenError ?? OpenError(message: $0.localizedDescription) }
    }
}

/// Reads text through one of the bridge's copy-out calls.
func bridgeText(_ copy: (UnsafeMutablePointer<UInt8>?, Int) -> Int) -> String {
    let length = copy(nil, 0)
    return String(unsafeUninitializedCapacity: length) { buffer in
        min(copy(buffer.baseAddress, buffer.count), buffer.count)
    }
}
