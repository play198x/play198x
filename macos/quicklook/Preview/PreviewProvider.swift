import CoreGraphics
import Foundation
import QuickLookUI
import UniformTypeIdentifiers

final class PreviewProvider: QLPreviewProvider, QLPreviewingController {
    private let maxADFBytes = 1_802_240
    private let maxHTMLBytes = 256 * 1024

    func providePreview(
        for request: QLFilePreviewRequest,
        completionHandler: @escaping (QLPreviewReply?, (any Error)?) -> Void
    ) {
        let html: Data
        do {
            let file = try FileHandle(forReadingFrom: request.fileURL)
            defer { try? file.close() }
            var image = Data()
            while image.count <= maxADFBytes {
                let count = min(64 * 1024, maxADFBytes + 1 - image.count)
                guard let chunk = try file.read(upToCount: count), !chunk.isEmpty else { break }
                image.append(chunk)
            }
            if image.count > maxADFBytes {
                html = unavailable("This file is larger than a supported Amiga floppy image.")
            } else {
                var buffer = Data(count: maxHTMLBytes)
                let count = buffer.withUnsafeMutableBytes { output in
                    image.withUnsafeBytes { input in
                        play198x_adf_preview(
                            input.bindMemory(to: UInt8.self).baseAddress, input.count,
                            output.bindMemory(to: UInt8.self).baseAddress, output.count
                        )
                    }
                }
                html = count > 0 && count <= maxHTMLBytes
                    ? Data(buffer.prefix(count)) : unavailable("The preview exceeded its size limit.")
            }
        } catch {
            html = unavailable("The disk image could not be opened for reading.")
        }
        let reply = QLPreviewReply(dataOfContentType: .html, contentSize: CGSize(width: 620, height: 440)) { reply in
            reply.stringEncoding = .utf8
            return html
        }
        completionHandler(reply, nil)
    }

    private func unavailable(_ message: String) -> Data {
        // Only fixed app-owned strings reach here, never a filename or disk field.
        Data("<meta charset='utf-8'><h1>Preview unavailable</h1><p>\(message)</p>".utf8)
    }
}
