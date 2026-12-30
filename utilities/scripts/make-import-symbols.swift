#!/usr/bin/env swift
// Draws the marks of the apps Pinkha imports from as outline SF Symbols, so
// that they follow the text's size and colour like the system's own.
//
//   swift utilities/scripts/make-import-symbols.swift <Assets.xcassets> [preview.png]
//
// The shapes come from each app's logo; only the outline is kept.
import AppKit

let capHeight: CGFloat = 70.459

/// The three scales of a symbol. Menus use the large one, and draw the medium
/// one too small when it is missing.
struct Scale {
    let name: String
    let baseline: CGFloat
    let height: CGFloat
    let line: CGFloat
}
let scales = [
    Scale(name: "S", baseline: 696, height: 78, line: 6.6),
    Scale(name: "M", baseline: 1126, height: 100, line: 7.8),
    Scale(name: "L", baseline: 1556, height: 128, line: 9.6),
]

/// The bust of Bear's logo, cut by the logo's disc.
func bear() -> CGPath {
    let bust = CGMutablePath()
    bust.move(to: CGPoint(x: 202.5, y: 155.3))
    let curves: [[CGFloat]] = [
        [194.5, 142.3, 161.5, 122.8, 145, 129.3], [131.1, 134.8, 132.5, 153.3, 132.5, 181.8],
        [107.5, 216.3, 100.4, 220.3, 82, 261.3], [56.6, 317.8, 30, 386.3, 14, 525.3],
    ]
    let front: [[CGFloat]] = [
        [333.5, 483.3, 303.5, 458.8, 285.5, 384.8], [272.8, 332.5, 348, 344.3, 376, 333.8],
        [413, 319.9, 431.6, 290.3, 435, 269.3], [441.7, 227.8, 427.5, 236, 411, 233.3],
        [387, 229.3, 343.5, 207.3, 310, 174.3], [287.1, 151.8, 251.5, 151.3, 202.5, 155.3],
    ]
    func add(_ c: [CGFloat]) {
        bust.addCurve(
            to: CGPoint(x: c[4], y: c[5]), control1: CGPoint(x: c[0], y: c[1]),
            control2: CGPoint(x: c[2], y: c[3]))
    }
    curves.forEach(add)
    bust.addLine(to: CGPoint(x: 354, y: 525.3))
    front.forEach(add)
    bust.closeSubpath()
    return bust.intersection(CGPath(ellipseIn: CGRect(x: 14, y: 11, width: 507, height: 507), transform: nil))
}

/// Notion's cube: its silhouette, the three edges that meet at the front
/// corner, and the N.
func notion() -> CGPath {
    func p(_ x: CGFloat, _ y: CGFloat) -> CGPoint { CGPoint(x: x, y: y) }
    let cube = CGMutablePath()
    let outline = [p(10, 14), p(176, 2), p(247, 50), p(247, 250), p(58, 261), p(10, 200)]
    cube.move(to: p(10, 110))
    for (i, corner) in outline.enumerated() {
        cube.addArc(tangent1End: corner, tangent2End: outline[(i + 1) % outline.count], radius: 20)
    }
    cube.closeSubpath()
    cube.move(to: p(16, 20))
    cube.addLine(to: p(58, 62))
    cube.addLine(to: p(238, 50.6))
    cube.move(to: p(58, 62))
    cube.addLine(to: p(58, 256))
    cube.move(to: p(110, 206))
    cube.addLine(to: p(110, 112))
    cube.addLine(to: p(195, 200))
    cube.addLine(to: p(195, 106))
    return cube
}

/// Craft's four quarter discs. Each is given by its square corner and the
/// way its two straight sides leave it.
func craft() -> CGPath {
    let side: CGFloat = 212
    let arm = side * 0.5523
    let near: CGFloat = 244
    let far: CGFloat = 330
    let mark = CGMutablePath()
    let quarters: [(CGFloat, CGFloat, CGFloat, CGFloat)] = [
        (near, near, -1, -1), (far, near - side, 1, 1),
        (near, far, -1, 1), (far, far + side, 1, -1),
    ]
    for (x, y, dx, dy) in quarters {
        mark.move(to: CGPoint(x: x, y: y))
        mark.addLine(to: CGPoint(x: x + dx * side, y: y))
        mark.addCurve(
            to: CGPoint(x: x, y: y + dy * side),
            control1: CGPoint(x: x + dx * side, y: y + dy * arm),
            control2: CGPoint(x: x + dx * arm, y: y + dy * side))
        mark.closeSubpath()
    }
    return mark
}

/// Scaled to the height of a symbol, then turned from a line into a shape.
func outlined(_ mark: CGPath, at size: Scale) -> CGPath {
    let box = mark.boundingBoxOfPath
    let scale = (size.height - size.line) / box.height
    var fit = CGAffineTransform(scaleX: scale, y: scale).translatedBy(x: -box.minX, y: -box.minY)
    let line = mark.copy(using: &fit)!
        .copy(strokingWithWidth: size.line, lineCap: .round, lineJoin: .round, miterLimit: 4)
        .union(CGMutablePath())
    let drawn = line.boundingBoxOfPath
    var place = CGAffineTransform(
        translationX: 1400 - drawn.minX, y: size.baseline - capHeight / 2 - drawn.midY)
    return line.copy(using: &place)!
}

func svgData(_ path: CGPath) -> String {
    var d = ""
    func n(_ p: CGPoint) -> String { String(format: "%.3f %.3f", p.x, p.y) }
    path.applyWithBlock { e in
        let p = e.pointee.points
        switch e.pointee.type {
        case .moveToPoint: d += "M\(n(p[0]))"
        case .addLineToPoint: d += "L\(n(p[0]))"
        case .addQuadCurveToPoint: d += "Q\(n(p[0])) \(n(p[1]))"
        case .addCurveToPoint: d += "C\(n(p[0])) \(n(p[1])) \(n(p[2]))"
        case .closeSubpath: d += "Z"
        @unknown default: break
        }
    }
    return d
}

func template(_ mark: CGPath) -> String {
    let margin: CGFloat = 9
    var guides = ""
    var symbols = ""
    func level(_ id: String, _ y: CGFloat) -> String {
        "<line id=\"\(id)\" x1=\"263\" x2=\"3036\" y1=\"\(y)\" y2=\"\(y)\"/>\n"
    }
    func side(_ id: String, _ x: CGFloat, _ y: CGFloat) -> String {
        "<line id=\"\(id)\" x1=\"\(x)\" x2=\"\(x)\" y1=\"\(y - 96)\" y2=\"\(y + 24)\"/>\n"
    }
    for scale in scales {
        let path = outlined(mark, at: scale)
        let box = path.boundingBoxOfPath
        guides += level("Baseline-\(scale.name)", scale.baseline)
        guides += level("Capline-\(scale.name)", scale.baseline - capHeight)
        guides += side("left-margin-Regular-\(scale.name)", box.minX - margin, scale.baseline)
        guides += side("right-margin-Regular-\(scale.name)", box.maxX + margin, scale.baseline)
        symbols += "<g id=\"Regular-\(scale.name)\"><path d=\"\(svgData(path))\"/></g>\n"
    }
    return """
        <?xml version="1.0" encoding="UTF-8"?>
        <svg version="1.1" xmlns="http://www.w3.org/2000/svg" width="3300" height="2200">
        <g id="Notes"><text id="template-version" x="3036" y="1933">Template v.3.0</text></g>
        <g id="Guides">
        \(guides)</g>
        <g id="Symbols">
        \(symbols)</g>
        </svg>

        """
}

let arguments = CommandLine.arguments
let catalog = URL(fileURLWithPath: arguments[1])
let marks = [("import.notion", notion()), ("import.bear", bear()), ("import.craft", craft())]
for (name, path) in marks {
    let folder = catalog.appendingPathComponent("\(name).symbolset")
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    try template(path).write(to: folder.appendingPathComponent("\(name).svg"), atomically: true, encoding: .utf8)
    try """
        {
          "info" : { "author" : "xcode", "version" : 1 },
          "symbols" : [ { "filename" : "\(name).svg", "idiom" : "universal" } ]
        }

        """.write(to: folder.appendingPathComponent("Contents.json"), atomically: true, encoding: .utf8)
}

if arguments.count > 2 {
    let context = CGContext(
        data: nil, width: 2100, height: 700, bitsPerComponent: 8, bytesPerRow: 0,
        space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    context.setFillColor(CGColor(gray: 0.17, alpha: 1))
    context.fill(CGRect(x: 0, y: 0, width: 2100, height: 700))
    context.setFillColor(CGColor(gray: 1, alpha: 1))
    context.translateBy(x: 0, y: 700)
    context.scaleBy(x: 1, y: -1)
    for (index, mark) in marks.enumerated() {
        let mark = outlined(mark.1, at: scales[1])
        for (scale, x, y) in [(5.0, 80.0, 90.0), (0.75, 600.0, 320.0)] {
            context.saveGState()
            context.translateBy(x: CGFloat(index * 700) + x, y: y)
            context.scaleBy(x: scale, y: scale)
            let box = mark.boundingBoxOfPath
            context.translateBy(x: -box.minX, y: -box.minY)
            context.addPath(mark)
            context.fillPath()
            context.restoreGState()
        }
    }
    let png = NSBitmapImageRep(cgImage: context.makeImage()!).representation(using: .png, properties: [:])!
    try png.write(to: URL(fileURLWithPath: arguments[2]))
}
