import Foundation

/// A number cell while it is typed. Written with the reader's decimal sign
/// and no grouping: a space or a comma put in between the digits made the
/// next key unreadable.
public enum PropertyNumber {
    public static func text(_ number: Double, locale: Locale = .current) -> String {
        let plain = "\(number)"
        let trimmed = plain.hasSuffix(".0") ? String(plain.dropLast(2)) : plain
        return trimmed.replacingOccurrences(of: ".", with: locale.decimalSeparator ?? ".")
    }

    /// Reads either decimal sign. `nil` for what is no number, « 12, » included
    /// only as 12.
    public static func parse(_ text: String) -> Double? {
        let digits = text.filter { !$0.isWhitespace }.replacingOccurrences(of: ",", with: ".")
        guard let number = Double(digits), number.isFinite else { return nil }
        return number
    }
}
