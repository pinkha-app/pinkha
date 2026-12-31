import Foundation

public extension ISO8601DateFormatter {
    /// Shared RFC 3339 formatter — matches the format Rust's
    /// `chrono::Utc::now().to_rfc3339()` produces, so round-tripping a
    /// Date through Swift ↔ Rust stays stable. Used wherever Pinkha
    /// writes a fresh `published_at`, `created_at`, or `updated_at`.
    nonisolated(unsafe) static let fullRfc: ISO8601DateFormatter = {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return f
    }()
}

/// Tolerant RFC 3339 / ISO 8601 date parser shared by every view that
/// displays a `created_at` / `updated_at` / `published_at` value.
///
/// Three passes :
///   1. `withInternetDateTime` + `withFractionalSeconds` — the chrono
///      output (`…45.123456+00:00`).
///   2. `withInternetDateTime` alone — Notion's `created_time` style
///      (`…45.000Z` works either way, bare `…45Z` only here).
///   3. `yyyy-MM-dd` — Notion Date *property* values can be date-only
///      strings ; `ISO8601DateFormatter` refuses them outright. Mainly
///      reaches the home view when a `published_at_source` column
///      propagates a date-only cell to the leaf's `published_at`.
///
/// Returns `nil` only when the string genuinely doesn't match any
/// known shape — empty strings and pure garbage included.
///
/// Remembers its answers: a list draws the same dates again at every pass,
/// and a formatter takes about 0.1 ms a date, thousands of times over.
public func parsePinkhaDate(_ iso: String) -> Date? {
    guard !iso.isEmpty else { return nil }
    let key = iso as NSString
    if let known = PinkhaDates.parsed.object(forKey: key) { return known.date }
    let date = ISO8601DateFormatter.fullRfc.date(from: iso)
        ?? PinkhaDates.withoutFraction.date(from: iso)
        ?? PinkhaDates.dayOnly.date(from: iso)
    PinkhaDates.parsed.setObject(ParsedDate(date), forKey: key)
    return date
}

private final class ParsedDate {
    let date: Date?
    init(_ date: Date?) { self.date = date }
}

/// The formatters and the cache are safe to share between threads
/// (Foundation's documentation of each), and never change once made.
private enum PinkhaDates {
    nonisolated(unsafe) static let parsed: NSCache<NSString, ParsedDate> = {
        let cache = NSCache<NSString, ParsedDate>()
        cache.countLimit = 20_000
        return cache
    }()

    nonisolated(unsafe) static let withoutFraction: ISO8601DateFormatter = {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime]
        return formatter
    }()

    static let dayOnly: DateFormatter = {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = TimeZone(secondsFromGMT: 0)
        formatter.dateFormat = "yyyy-MM-dd"
        return formatter
    }()
}
