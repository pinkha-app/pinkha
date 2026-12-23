import SwiftUI
import UIKit
import PinkhaFFI

// ── Tags in a text ────────────────────────────────────────────────────────────

/// Where a tag leads: `pinkha://tag/<name>`. Never stored: a tag is text, and
/// this only shows it and makes it answer a tap.
public enum TagLink {
    static let host = "tag"

    static func url(for name: String) -> URL? {
        name.addingPercentEncoding(withAllowedCharacters: .alphanumerics)
            .flatMap { URL(string: "pinkha://\(host)/\($0)") }
    }

    public static func name(of url: URL) -> String? {
        guard url.scheme == "pinkha", url.host() == host else { return nil }
        let name = url.path(percentEncoded: false).dropFirst()
        return name.isEmpty ? nil : String(name)
    }
}

extension NSMutableAttributedString {
    /// Shows the tags of the text as they are now, and no longer the ones that
    /// were. What makes a tag is decided in Rust (`tags_in_text`).
    func decorateTags() {
        let whole = NSRange(location: 0, length: length)
        var stale: [NSRange] = []
        enumerateAttribute(.link, in: whole) { value, range, _ in
            if let url = value as? URL, TagLink.name(of: url) != nil { stale.append(range) }
        }
        for range in stale { removeAttribute(.link, range: range) }
        guard string.contains("#") else { return }
        for tag in tagsInText(text: string) {
            let range = NSRange(location: Int(tag.start), length: Int(tag.length))
            guard NSMaxRange(range) <= length, let url = TagLink.url(for: tag.name), holdsText(in: range) else { continue }
            addAttribute(.link, value: url, range: range)
        }
    }

    /// Code, source and links keep what they are.
    private func holdsText(in range: NSRange) -> Bool {
        var isText = true
        enumerateAttributes(in: range) { attrs, _, stop in
            if attrs[.pinkhaCode] != nil || attrs[.pinkhaRaw] != nil || attrs[.link] != nil {
                isText = false
                stop.pointee = true
            }
        }
        return isText
    }
}
