import Foundation

/// One delivery of the app and what it brings: an entry of `app/updates.json`,
/// the file pinkha.app/updates and the testers' notes are made from too.
public struct AppUpdate: Decodable, Identifiable, Sendable, Equatable {
    public struct Highlight: Decodable, Identifiable, Sendable, Equatable {
        public let symbol: String
        let title: Wording
        let text: Wording
        /// Missing for a line every device has.
        let platforms: [String]?
        public var id: String { title.en }
    }

    /// The same words in the app's languages.
    struct Wording: Decodable, Sendable, Equatable {
        let en: String
        let fr: String

        func callAsFunction(_ localizations: [String] = Bundle.main.preferredLocalizations) -> String {
            AppUpdate.speaksFrench(localizations) ? fr : en
        }
    }

    public let channel: String
    public let version: String
    /// Missing from an App Store entry written before its release.
    public let date: String?
    public let highlights: [Highlight]

    /// Every beta is a « 1.0 »: only the date tells two of them apart.
    public var id: String { [channel, version, date ?? ""].joined(separator: " ") }

    static let all = load(from: .main).compactMap { $0.kept(on: thisPlatform) }

    #if targetEnvironment(macCatalyst) || os(macOS)
    private static let thisPlatform = "macos"
    #else
    private static let thisPlatform = "ios"
    #endif

    /// The update as `platform` sees it: nil when none of it is for that device.
    func kept(on platform: String) -> AppUpdate? {
        let lines = highlights.filter { $0.platforms?.contains(platform) ?? true }
        guard !lines.isEmpty else { return nil }
        return AppUpdate(channel: channel, version: version, date: date, highlights: lines)
    }

    /// What this copy of the app brings. The file goes from newest to oldest.
    public static var newest: AppUpdate? { all.first }

    static func load(from bundle: Bundle) -> [AppUpdate] {
        guard let file = bundle.url(forResource: "updates", withExtension: "json"),
              let data = try? Data(contentsOf: file)
        else { return [] }
        return (try? JSONDecoder().decode([AppUpdate].self, from: data)) ?? []
    }

    /// The page of the site that keeps every update.
    static func archive(_ localizations: [String] = Bundle.main.preferredLocalizations) -> URL? {
        URL(string: speaksFrench(localizations) ? "https://pinkha.app/fr/updates" : "https://pinkha.app/updates")
    }

    private static func speaksFrench(_ localizations: [String]) -> Bool {
        localizations.first?.hasPrefix("fr") ?? false
    }
}
