import CoreGraphics
import Foundation

/// One decoded picture, copied out of the Rust core.
struct Picture: Sendable {
    struct Colour: Hashable {
        let red, green, blue: UInt8
    }

    let format: String
    /// The file has no signature, so `format` is a guess from its size.
    let isGuess: Bool
    /// The shape of one pixel. Few of these machines had square ones.
    let pixelWidth, pixelHeight: Int
    let palette: [Colour]
    private(set) var image: CGImage
    /// How it moves, if it does.
    let motion: PictureMotion?

    /// Takes over a picture from the core, and keeps it only if it moves.
    init(handle: OpaquePointer) throws {
        let motion = PictureMotion(handle: handle)
        let info = p198_picture_info(handle)
        try self.init(info: info, motion: info.motion == P198_MOTION_NONE ? nil : motion)
    }

    /// Copies everything, so what `info` points to can change afterwards.
    init(info: P198PictureInfo, motion: PictureMotion? = nil) throws {
        self.motion = motion
        format = String(cString: info.format)
        isGuess = info.probable
        pixelWidth = Int(info.pixel_width)
        pixelHeight = Int(info.pixel_height)
        palette = (0..<Int(info.colours)).map {
            Colour(
                red: info.palette[$0 * 3], green: info.palette[$0 * 3 + 1],
                blue: info.palette[$0 * 3 + 2])
        }
        image = try Self.image(info)
    }

    /// The same picture as it looks now.
    func showing(_ info: P198PictureInfo) throws -> Picture {
        var picture = self
        picture.image = try Self.image(info)
        return picture
    }

    private static func image(_ info: P198PictureInfo) throws -> CGImage {
        let (width, height) = (Int(info.width), Int(info.height))
        let pixels = Data(bytes: info.pixels, count: width * height * 4)
        guard
            let provider = CGDataProvider(data: pixels as CFData),
            let space = CGColorSpace(name: CGColorSpace.sRGB),
            let image = CGImage(
                width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
                bytesPerRow: width * 4, space: space,
                bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
                provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent)
        else { throw OpenError(message: "This picture is empty.") }
        return image
    }

    /// The largest size, in points, that fits `space` with every pixel the same
    /// size on screen. `isExact` is false when the picture has to shrink to fit.
    func displaySize(in space: CGSize, scale: CGFloat) -> (size: CGSize, isExact: Bool) {
        let width = CGFloat(image.width * pixelWidth)
        let height = CGFloat(image.height * pixelHeight)
        let fit = max(min(space.width * scale / width, space.height * scale / height), 0)
        let factor = fit >= 1 ? fit.rounded(.down) : fit
        return (CGSize(width: width * factor / scale, height: height * factor / scale), fit >= 1)
    }
}
