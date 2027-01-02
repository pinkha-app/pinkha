import Foundation

/// A date cell: a day, or a moment of a day.
///
/// A cell stores the text it was given: « 2019-09-30 », Notion's
/// « 2019-09-30T12:09:00.000+02:00 », or Obsidian's « 2019-09-30T12:09:00 »,
/// which names no zone and means the reader's. Read as days only, the last
/// two lost their time.
public struct PropertyDate: Equatable, Sendable {
    public var date: Date
    public let hasTime: Bool
    private let hasZone: Bool
    private let zone: TimeZone

    /// A day, for a cell that had no date.
    public init(day: Date, zone: TimeZone = .current) {
        date = day
        hasTime = false
        hasZone = false
        self.zone = zone
    }

    /// `nil` for a text that is no date.
    public init?(stored: String, zone: TimeZone = .current) {
        self.zone = zone
        for (format, hasTime) in [("yyyy-MM-dd", false), ("yyyy-MM-dd'T'HH:mm:ss", true), ("yyyy-MM-dd'T'HH:mm", true)] {
            guard let date = Self.formatter(format, zone).date(from: stored) else { continue }
            (self.date, self.hasTime, hasZone) = (date, hasTime, false)
            return
        }
        guard let date = parsePinkhaDate(stored) else { return nil }
        (self.date, hasTime, hasZone) = (date, true, true)
    }

    /// The cell's text: a day stays a day, and a moment keeps its time. A
    /// moment is written in the reader's zone, so that its text starts with
    /// the day they see.
    public var stored: String {
        let format = !hasTime ? "yyyy-MM-dd" : hasZone ? "yyyy-MM-dd'T'HH:mm:ssXXX" : "yyyy-MM-dd'T'HH:mm:ss"
        return Self.formatter(format, zone).string(from: date)
    }

    /// As the reader writes dates. A leaf says the day of the week; a book's
    /// columns are too narrow for it.
    public func text(withWeekday: Bool = false, locale: Locale = .current) -> String {
        var style = Date.FormatStyle(date: withWeekday ? .complete : .long, time: hasTime ? .shortened : .omitted, locale: locale)
        style.timeZone = zone
        return date.formatted(style)
    }

    private static func formatter(_ format: String, _ zone: TimeZone) -> DateFormatter {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = zone
        formatter.dateFormat = format
        formatter.isLenient = false
        return formatter
    }
}
