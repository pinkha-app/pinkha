// Keeps only the emoji CoreText draws as one Apple Color Emoji glyph run —
// an emoji newer than the system renders as a fallback box or as pieces.
// Skin tones (`t`) are all or nothing: if one toned form falls apart, the
// emoji keeps its base and loses the tone picker, so the popover never shows
// a broken swatch.
import Foundation
import CoreText

let input = CommandLine.arguments[1], output = CommandLine.arguments[2]
let data = try Data(contentsOf: URL(fileURLWithPath: input))
var groups = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]
let base = CTFontCreateWithName("AppleColorEmoji" as CFString, 32, nil)

func rendersAsOneGlyph(_ s: String) -> Bool {
    let attr = NSAttributedString(string: s, attributes: [kCTFontAttributeName as NSAttributedString.Key: base])
    let line = CTLineCreateWithAttributedString(attr)
    let runs = CTLineGetGlyphRuns(line) as! [CTRun]
    guard runs.count == 1, let run = runs.first else { return false }
    let attrs = CTRunGetAttributes(run) as NSDictionary
    let font = attrs[kCTFontAttributeName] as! CTFont
    let name = CTFontCopyPostScriptName(font) as String
    var glyphs = [CGGlyph](repeating: 0, count: CTRunGetGlyphCount(run))
    CTRunGetGlyphs(run, CFRange(location: 0, length: 0), &glyphs)
    return name == "AppleColorEmoji" && glyphs.count == 1 && glyphs[0] != 0
}

var kept = 0, toned = 0, dropped: [String: Int] = [:], tonesDropped: [String] = []
for g in groups.indices {
    let emojis = groups[g]["emojis"] as! [[String: Any]]
    groups[g]["emojis"] = emojis.compactMap { entry -> [String: Any]? in
        var e = entry
        guard rendersAsOneGlyph(e["e"] as! String) else {
            dropped[e["v"] as! String, default: 0] += 1
            return nil
        }
        kept += 1
        if let forms = e["t"] as? [String] {
            if forms.allSatisfy(rendersAsOneGlyph) {
                toned += 1
            } else {
                e["t"] = nil
                tonesDropped.append(e["e"] as! String)
            }
        }
        return e
    }
}
let out = try JSONSerialization.data(withJSONObject: groups, options: [.sortedKeys])
try out.write(to: URL(fileURLWithPath: output))
print("kept \(kept); dropped by version:", dropped.sorted { $0.key < $1.key })
print("\(toned) take skin tones; tones dropped (a form does not render):", tonesDropped)
