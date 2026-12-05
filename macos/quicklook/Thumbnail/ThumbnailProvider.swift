import CoreGraphics
import Foundation
import QuickLookThumbnailing

final class ThumbnailProvider: QLThumbnailProvider {
    private let byteCount = 6912
    private let width = 256
    private let height = 192

    override func provideThumbnail(
        for request: QLFileThumbnailRequest,
        _ handler: @escaping (QLThumbnailReply?, (any Error)?) -> Void
    ) {
        do {
            let input = try readScreen(request.fileURL)
            let image = try image(for: input)
            let size = request.maximumSize
            guard size.width > 0, size.height > 0 else { throw Failure.unsupported }
            let scale = min(size.width / CGFloat(width), size.height / CGFloat(height))
            let frameWidth = CGFloat(width) * scale
            let frameHeight = CGFloat(height) * scale
            // Keep the whole 4:3 screen, including for square Finder requests.
            let frame = CGRect(x: (size.width - frameWidth) / 2, y: (size.height - frameHeight) / 2,
                               width: frameWidth, height: frameHeight)
            let reply = QLThumbnailReply(contextSize: size) { (context: CGContext) in
                context.interpolationQuality = .none
                context.draw(image, in: frame)
                return true
            }
            handler(reply, nil)
        } catch {
            // A nil reply with an error lets Finder use its normal file icon.
            handler(nil, error)
        }
    }

    private func readScreen(_ url: URL) throws -> Data {
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        var data = Data()
        while data.count <= byteCount {
            guard let chunk = try handle.read(upToCount: byteCount + 1 - data.count),
                  !chunk.isEmpty else { break }
            data.append(chunk)
        }
        guard data.count == byteCount else { throw Failure.unsupported }
        return data
    }

    private func image(for input: Data) throws -> CGImage {
        let capacity = width * height * 4
        var pixels = Data(count: capacity)
        let count = pixels.withUnsafeMutableBytes { output in
            input.withUnsafeBytes { bytes in
                play198x_scr_thumbnail(
                    bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count,
                    output.bindMemory(to: UInt8.self).baseAddress, output.count
                )
            }
        }
        guard count == capacity, let provider = CGDataProvider(data: pixels as CFData),
              let color = CGColorSpace(name: CGColorSpace.sRGB),
              let image = CGImage(
                  width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
                  bytesPerRow: width * 4, space: color,
                  bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.last.rawValue),
                  provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent
              ) else { throw Failure.unsupported }
        return image
    }

    private enum Failure: LocalizedError {
        case unsupported

        var errorDescription: String? { "This file could not be read as a Spectrum screen." }
    }
}
