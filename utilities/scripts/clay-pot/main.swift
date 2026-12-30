// Draws the clay pot of PinkhaClayPot into transparent PNG files, off screen.
// Compiled with the package's own sources by ../render-clay-pot.sh.

import CoreGraphics
import Foundation
import ImageIO
import Metal
import UniformTypeIdentifiers
import simd

struct Failure: Error, CustomStringConvertible {
    let description: String
    init(_ description: String) { self.description = description }
}

/// The angles worth looking at when the pot changes.
let sheet: [(name: String, orientation: simd_quatf)] = [
    ("home", PotMotion.home),
    ("side", simd_quatf(angle: 0, axis: [1, 0, 0])),
    ("above", simd_quatf(angle: 0.75, axis: [1, 0, 0])),
    ("mouth", simd_quatf(angle: 1.45, axis: [1, 0, 0])),
    ("below", simd_quatf(angle: -0.65, axis: [1, 0, 0])),
    ("underneath", simd_quatf(angle: -1.45, axis: [1, 0, 0])),
    ("back", PotMotion.home * simd_quatf(angle: .pi, axis: [0, 1, 0])),
    ("tilted", simd_quatf(angle: 0.6, axis: [0, 0, 1]) * PotMotion.home),
]

@MainActor
func render(_ studio: PotStudio, _ pose: PotStudio.Pose, width: Int, height: Int) async throws -> CGImage {
    let descriptor = MTLTextureDescriptor.texture2DDescriptor(
        pixelFormat: .bgra8Unorm_srgb, width: width, height: height, mipmapped: false)
    descriptor.usage = [.renderTarget, .shaderRead]
    descriptor.storageMode = .shared
    guard let texture = MTLCreateSystemDefaultDevice()?.makeTexture(descriptor: descriptor) else {
        throw Failure("no GPU")
    }
    // The first images are drawn before every texture is ready.
    for _ in 0..<4 {
        await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
            do { try studio.draw(pose, into: texture) { done.resume() } } catch {
                print("draw: \(error)")
                done.resume()
            }
        }
    }
    var bytes = Data(count: width * height * 4)
    bytes.withUnsafeMutableBytes { raw in
        guard let base = raw.baseAddress else { return }
        texture.getBytes(base, bytesPerRow: width * 4,
                         from: MTLRegionMake2D(0, 0, width, height), mipmapLevel: 0)
    }
    let layout = CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.premultipliedFirst.rawValue
    guard let space = CGColorSpace(name: CGColorSpace.sRGB),
          let provider = CGDataProvider(data: bytes as CFData),
          let image = CGImage(width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
                              bytesPerRow: width * 4, space: space,
                              bitmapInfo: CGBitmapInfo(rawValue: layout), provider: provider,
                              decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    else { throw Failure("no picture") }
    return image
}

func save(_ image: CGImage, to url: URL) throws {
    guard let file = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)
    else { throw Failure("cannot write \(url.path)") }
    CGImageDestinationAddImage(file, image, nil)
    guard CGImageDestinationFinalize(file) else { throw Failure("cannot write \(url.path)") }
}

func canvas(width: Int, height: Int) throws -> CGContext {
    guard let space = CGColorSpace(name: CGColorSpace.sRGB),
          let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
                                  bytesPerRow: width * 4, space: space,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
    else { throw Failure("no canvas") }
    context.interpolationQuality = .high
    return context
}

func picture(_ context: CGContext) throws -> CGImage {
    guard let image = context.makeImage() else { throw Failure("no picture") }
    return image
}

/// The smallest box around the opaque part, from the top left.
func opaqueBox(_ image: CGImage) throws -> CGRect {
    let context = try canvas(width: image.width, height: image.height)
    context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
    guard let data = context.data else { throw Failure("no picture") }
    let bytes = data.bindMemory(to: UInt8.self, capacity: image.width * image.height * 4)
    var left = image.width, right = -1, top = image.height, bottom = -1
    for row in 0..<image.height {
        for column in 0..<image.width where bytes[(row * image.width + column) * 4 + 3] > 127 {
            left = min(left, column)
            right = max(right, column)
            top = min(top, row)
            bottom = max(bottom, row)
        }
    }
    guard right >= left else { throw Failure("the picture is empty") }
    return CGRect(x: left, y: top, width: right - left + 1, height: bottom - top + 1)
}

func load(_ path: String) throws -> CGImage {
    guard let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil),
          let image = CGImageSourceCreateImageAtIndex(source, 0, nil)
    else { throw Failure("cannot read \(path)") }
    return image
}

/// The pot where it is in the picture it may replace, and as wide, unless its
/// foot, which that picture does not show, would then leave the frame.
@MainActor
func logo(like model: CGImage) async throws -> CGImage {
    let studio = try await PotStudio(textureSide: 6144)
    let wanted = try opaqueBox(model)
    let side = 3600
    let first = try opaqueBox(await render(studio, .init(), width: side, height: side))
    let room = CGFloat(model.height) - 2 * 40
    let zoom = Float(min(wanted.width / first.width, room / first.height))
    let large = try await render(studio, .init(zoom: zoom), width: side, height: side)
    let box = try opaqueBox(large)
    let context = try canvas(width: model.width, height: model.height)
    let left = (wanted.midX - box.midX).rounded()
    let top = (CGFloat(model.height) / 2 - box.midY).rounded()
    context.draw(large, in: CGRect(x: left, y: CGFloat(model.height) - top - CGFloat(side),
                                   width: CGFloat(side), height: CGFloat(side)))
    return try picture(context)
}

/// The pot as `OpeningPotView` draws it in full light, smoothed.
@MainActor
func still(side: Int) async throws -> CGImage {
    let large = try await render(try await PotStudio(textureSide: 6144), .init(), width: side * 4, height: side * 4)
    let context = try canvas(width: side, height: side)
    context.draw(large, in: CGRect(x: 0, y: 0, width: side, height: side))
    return try picture(context)
}

/// The pot filling a square: `IconView` draws it at the size of an emoji.
@MainActor
func glyph(side: Int) async throws -> CGImage {
    let large = try await render(try await PotStudio(textureSide: 6144), .init(), width: side * 6, height: side * 6)
    let box = try opaqueBox(large)
    let scale = CGFloat(side) * 0.96 / max(box.width, box.height)
    let context = try canvas(width: side, height: side)
    let half = CGFloat(side) / 2
    context.draw(large, in: CGRect(x: half - box.midX * scale, y: half - (CGFloat(large.height) - box.midY) * scale,
                                   width: CGFloat(large.width) * scale, height: CGFloat(large.height) * scale))
    return try picture(context)
}

/// Pictures in rows, 1000 points each and more, on a dark ground.
func comparison(_ rows: [[CGImage]], cell: Int = 1200, gap: Int = 80, ground: CGFloat = 0.075) throws -> CGImage {
    let columns = rows.map(\.count).max() ?? 0
    let context = try canvas(width: columns * (cell + gap) + gap, height: rows.count * (cell + gap) + gap)
    context.setFillColor(CGColor(red: ground, green: ground, blue: ground, alpha: 1))
    context.fill(CGRect(x: 0, y: 0, width: context.width, height: context.height))
    for (row, images) in rows.enumerated() {
        for (column, image) in images.enumerated() {
            let scale = CGFloat(cell) / CGFloat(max(image.width, image.height))
            let size = CGSize(width: CGFloat(image.width) * scale, height: CGFloat(image.height) * scale)
            let x = CGFloat(gap + column * (cell + gap)) + (CGFloat(cell) - size.width) / 2
            let y = CGFloat(context.height - (row + 1) * (cell + gap)) + (CGFloat(cell) - size.height) / 2
            context.draw(image, in: CGRect(origin: CGPoint(x: x, y: y), size: size))
        }
    }
    return try picture(context)
}

let arguments = CommandLine.arguments
switch arguments.dropFirst().first {
case "logo" where arguments.count == 4:
    try save(await logo(like: load(arguments[2])), to: URL(fileURLWithPath: arguments[3]))
case "still" where arguments.count == 4:
    guard let side = Int(arguments[2]) else { throw Failure("not a size: \(arguments[2])") }
    try save(await still(side: side), to: URL(fileURLWithPath: arguments[3]))
case "glyph" where arguments.count == 4:
    guard let side = Int(arguments[2]) else { throw Failure("not a size: \(arguments[2])") }
    try save(await glyph(side: side), to: URL(fileURLWithPath: arguments[3]))
case "opening" where arguments.count == 3:
    let studio = try await PotStudio(textureSide: 1024)
    let steps = (0..<12).map { Float($0) / 11 }
    var images: [CGImage] = []
    for step in steps { images.append(try await render(studio, .init(light: .at(step)), width: 900, height: 900)) }
    let rows = stride(from: 0, to: images.count, by: 4).map { Array(images[$0..<$0 + 4]) }
    try save(comparison(rows, cell: 600, gap: 10, ground: 0), to: URL(fileURLWithPath: arguments[2]))
case "sheet" where arguments.count == 3:
    let folder = URL(fileURLWithPath: arguments[2])
    let studio = try await PotStudio(textureSide: 2048)
    for (name, orientation) in sheet {
        try save(await render(studio, .init(orientation: orientation), width: 1400, height: 1400),
                 to: folder.appendingPathComponent("\(name).png"))
    }
case "compare" where arguments.count > 4:
    let images = try arguments.dropFirst(3).map(load)
    let rows = stride(from: 0, to: images.count, by: 2).map { Array(images[$0..<min($0 + 2, images.count)]) }
    try save(comparison(rows), to: URL(fileURLWithPath: arguments[2]))
default:
    print("usage: render logo <model.png> <out.png> | still <side> <out.png> | glyph <side> <out.png> | opening <out.png> | sheet <folder> | compare <out.png> <pictures…>")
    exit(2)
}
