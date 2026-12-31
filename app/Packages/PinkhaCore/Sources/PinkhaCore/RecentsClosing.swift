import Foundation
import PinkhaFFI

/// When the cards of Recents close by themselves: the reader's choice.
///
/// Every field keeps its value whatever `mode` says, so trying another way
/// and coming back finds the first one as it was. Rust decides which cards
/// go (`PinkhaApi.expireRecents`); this only says by which rule.
public struct RecentsClosing: Codable, Equatable, Sendable {
    public enum Mode: String, Codable, CaseIterable, Identifiable, Sendable {
        case never, together, oneByOne
        public var id: String { rawValue }
    }

    /// What closes them all at once.
    public enum Trigger: String, Codable, CaseIterable, Identifiable, Sendable {
        case atTime, afterLastOpened, afterFirstOpened
        public var id: String { rawValue }
    }

    public var mode: Mode = .never
    public var trigger: Trigger = .atTime
    /// Minutes since midnight, in the reader's own time zone.
    public var minuteOfDay = 4 * 60 + 55
    /// Seconds; at least one.
    public var togetherDelay = Self.hour
    public var oneByOneDelay = Self.day

    public init() {}

    static let hour = 3_600
    static let day = 24 * hour
    /// A month is thirty days, a year three hundred and sixty-five.
    public static let presets = [
        hour, 5 * hour, 10 * hour,
        day, 2 * day, 3 * day, 5 * day, 7 * day,
        30 * day, 60 * day, 90 * day, 365 * day,
    ]

    /// `minuteOfDay` as a date of today, for the system's time picker.
    var time: Date {
        get {
            Calendar.current.date(
                bySettingHour: minuteOfDay / 60, minute: minuteOfDay % 60, second: 0, of: .now) ?? .now
        }
        set {
            let parts = Calendar.current.dateComponents([.hour, .minute], from: newValue)
            minuteOfDay = (parts.hour ?? 0) * 60 + (parts.minute ?? 0)
        }
    }

    /// « 5 hours », « 3 days », « 2 months », in the reader's language.
    static func name(ofDelay seconds: Int, calendar: Calendar = .current) -> String {
        var parts = DateComponents()
        switch seconds {
        case 365 * day: parts.year = 1
        case let s where s >= 30 * day && s % (30 * day) == 0: parts.month = s / (30 * day)
        case let s where s % day == 0: parts.day = s / day
        default:
            parts.hour = seconds / hour
            parts.minute = seconds % hour / 60
            parts.second = seconds % 60
        }
        let formatter = DateComponentsFormatter()
        formatter.calendar = calendar
        formatter.unitsStyle = .full
        formatter.allowedUnits = [.year, .month, .day, .hour, .minute, .second]
        formatter.zeroFormattingBehavior = .dropAll
        return formatter.string(from: parts) ?? "\(seconds) s"
    }

    /// What Rust is asked now; `nil` when nothing closes by itself.
    public func rule(now: Date = .now, calendar: Calendar = .current) -> RecentsExpiryFfi? {
        switch mode {
        case .never: nil
        case .oneByOne: .eachIdle(seconds: UInt64(max(1, oneByOneDelay)))
        case .together:
            switch trigger {
            case .afterLastOpened: .allIdle(seconds: UInt64(max(1, togetherDelay)))
            case .afterFirstOpened: .allAged(seconds: UInt64(max(1, togetherDelay)))
            case .atTime: lastPassage(before: now, calendar: calendar).map {
                .openedBefore(instant: $0.formatted(.iso8601))
            }
            }
        }
    }

    /// The last time the clock showed `minuteOfDay`.
    func lastPassage(before now: Date, calendar: Calendar) -> Date? {
        let time = DateComponents(hour: minuteOfDay / 60, minute: minuteOfDay % 60)
        return calendar.nextDate(after: now, matching: time, matchingPolicy: .nextTime, direction: .backward)
    }
}
