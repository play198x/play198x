import Foundation

struct OpenError: LocalizedError {
    let message: String
    var errorDescription: String? { message }
}

/// What a file turned out to hold.
enum Media: Sendable {
    case tune(Tune)
    case picture(Picture)

    init(data: Data, name: String) throws {
        var error = [CChar](repeating: 0, count: 1_024)
        let file = data.withUnsafeBytes { bytes in
            p198_open(
                bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count, name,
                Tune.sampleRate, &error, error.count)
        }
        if let tune = file.tune {
            self = .tune(Tune(handle: tune))
        } else if let picture = file.picture {
            defer { p198_picture_free(picture) }
            self = .picture(try Picture(info: p198_picture_info(picture)))
        } else {
            let message = error.prefix { $0 != 0 }.map(UInt8.init(bitPattern:))
            throw OpenError(message: String(decoding: message, as: UTF8.self))
        }
    }
}
