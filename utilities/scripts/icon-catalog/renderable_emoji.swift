// Keeps only the emoji CoreText draws as one Apple Color Emoji glyph run —
// an emoji newer than the system renders as a fallback box or as pieces.
import Foundation
import CoreText

let input = CommandLine.arguments[1], output = CommandLine.arguments[2]
let data = try Data(contentsOf: URL(fileURLWithPath: input))
var groups = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]
let base = CTFontCreateWithName("AppleColorEmoji" as CFString, 32, nil)
var kept = 0, dropped: [String: Int] = [:]
for g in groups.indices {
    let emojis = groups[g]["emojis"] as! [[String: Any]]
    groups[g]["emojis"] = emojis.filter { e in
        let s = e["e"] as! String
        let attr = NSAttributedString(string: s, attributes: [kCTFontAttributeName as NSAttributedString.Key: base])
        let line = CTLineCreateWithAttributedString(attr)
        let runs = CTLineGetGlyphRuns(line) as! [CTRun]
        var ok = runs.count == 1
        if ok, let run = runs.first {
            let attrs = CTRunGetAttributes(run) as NSDictionary
            let font = attrs[kCTFontAttributeName] as! CTFont
            let name = CTFontCopyPostScriptName(font) as String
            var glyphs = [CGGlyph](repeating: 0, count: CTRunGetGlyphCount(run))
            CTRunGetGlyphs(run, CFRange(location: 0, length: 0), &glyphs)
            ok = name == "AppleColorEmoji" && glyphs.count == 1 && glyphs[0] != 0
        }
        if ok { kept += 1 } else { dropped[e["v"] as! String, default: 0] += 1 }
        return ok
    }
}
let out = try JSONSerialization.data(withJSONObject: groups, options: [.sortedKeys])
try out.write(to: URL(fileURLWithPath: output))
print("kept \(kept); dropped by version:", dropped.sorted { $0.key < $1.key })
