import SwiftUI
#if canImport(UIKit)
import UIKit
#endif

/// The warm paper the whole app can be laid on (#812): the same colours as
/// the ONT reader's parchment.
public enum Parchment {
    public static let page = Color(red: 0.98, green: 0.96, blue: 0.92)
    /// A row or a card: lighter paper, not white.
    public static let card = Color(red: 1.0, green: 0.99, blue: 0.965)
    /// What is laid on a card.
    public static let nested = Color(red: 0.9452, green: 0.9219, blue: 0.8791)
    public static let ink = Color(red: 0.16, green: 0.13, blue: 0.11)

    private static let burgundy = Color(red: 0.259, green: 0.106, blue: 0.149)
    private static let gold = Color(red: 0.804, green: 0.745, blue: 0.514)
    private static let deepGold = Color(red: 0.65, green: 0.53, blue: 0.31)

    /// The selected tab and the controls.
    public static let accent = legible(burgundy, onDark: gold)
    /// The numbers and the terms of a verse.
    public static let verseAccent = legible(deepGold, onDark: gold)

    /// A leaf may keep a dark theme of its own, where burgundy cannot be read.
    private static func legible(_ color: Color, onDark dark: Color) -> Color {
        #if canImport(UIKit)
        let (color, dark) = (UIColor(color), UIColor(dark))
        return Color(uiColor: UIColor { $0.userInterfaceStyle == .dark ? dark : color })
        #else
        return color
        #endif
    }
}

public extension AppSettings {
    /// The paper of a leaf. « Match App Appearance » has no colour of its own:
    /// `nil` leaves it the app's surface, except on parchment.
    func paper(of theme: Theme, darkVariant: Bool) -> Color? {
        theme.effectiveBackgroundColor(darkVariant: darkVariant)
            ?? (isOnParchment(theme, darkVariant) ? Parchment.page : nil)
    }

    /// The ink of a leaf, `nil` for the system's label colour.
    func ink(of theme: Theme, darkVariant: Bool) -> Color? {
        theme.effectiveForegroundColor(darkVariant: darkVariant)
            ?? (isOnParchment(theme, darkVariant) ? Parchment.ink : nil)
    }

    private func isOnParchment(_ theme: Theme, _ darkVariant: Bool) -> Bool {
        appearance == .parchment && theme == .original && !darkVariant
    }
}

#if canImport(UIKit)
/// Carried by the window scene, so that every window, sheet and UIKit view
/// resolves the colours below again when the appearance changes.
public struct ParchmentTrait: UITraitDefinition {
    public static let defaultValue = false
    public static let affectsColorAppearance = true
}

public struct ParchmentKey: UITraitBridgedEnvironmentKey, EnvironmentKey {
    public static let defaultValue = false
    public static func read(from traitCollection: UITraitCollection) -> Bool {
        traitCollection[ParchmentTrait.self]
    }
    public static func write(to mutableTraits: inout any UIMutableTraits, value: Bool) {
        mutableTraits[ParchmentTrait.self] = value
    }
}

public extension EnvironmentValues {
    var isParchment: Bool {
        get { self[ParchmentKey.self] }
        set { self[ParchmentKey.self] = newValue }
    }
}

public extension UIColor {
    /// The system's colour, or `paper` on parchment. A dark page (a leaf with
    /// its own theme) keeps the system's.
    static func system(_ system: UIColor, parchment paper: Color) -> UIColor {
        let paper = UIColor(paper)
        return UIColor { traits in
            traits[ParchmentTrait.self] && traits.userInterfaceStyle != .dark
                ? paper : system.resolvedColor(with: traits)
        }
    }

    static let pinkhaPage = system(.systemBackground, parchment: Parchment.page)
    static let pinkhaPageCard = system(.secondarySystemBackground, parchment: Parchment.nested)
    static let pinkhaPageNested = system(.tertiarySystemBackground, parchment: Parchment.card)
    static let pinkhaGroupedPage = system(.systemGroupedBackground, parchment: Parchment.page)
    static let pinkhaRow = system(.secondarySystemGroupedBackground, parchment: Parchment.card)
    static let pinkhaRowNested = system(.tertiarySystemGroupedBackground, parchment: Parchment.nested)
}
#else
public extension EnvironmentValues {
    @Entry var isParchment: Bool = false
}
#endif

public extension Color {
    /// The card a row of a grouped list lies on.
    static var groupedRow: Color {
        #if canImport(UIKit)
        Color(uiColor: .pinkhaRow)
        #else
        Color(nsColor: .controlBackgroundColor)
        #endif
    }
}

/// `List`, on the app's paper.
public struct PinkhaList<Selection: Hashable, Content: View>: View {
    private let selection: Binding<Set<Selection>>?
    private let content: Content

    public init(selection: Binding<Set<Selection>>, @ViewBuilder content: () -> Content) {
        self.selection = selection
        self.content = content()
    }

    public var body: some View {
        List(selection: selection) { PaperRows { content } }.modifier(PaperPage())
    }
}

public extension PinkhaList where Selection == Never {
    init(@ViewBuilder content: () -> Content) {
        selection = nil
        self.content = content()
    }
}

/// `Form`, on the app's paper.
public struct PinkhaForm<Content: View>: View {
    private let content: Content

    public init(@ViewBuilder content: () -> Content) { self.content = content() }

    public var body: some View {
        Form { PaperRows { content } }.modifier(PaperPage())
    }
}

public extension EnvironmentValues {
    /// Set on a list an iPad or a Mac would draw as a sidebar, which strips
    /// the cards off its rows.
    @Entry var keepsRowCards: Bool = false
}

/// Rows with no background of their own take the paper's.
private struct PaperRows<Content: View>: View {
    @ViewBuilder let content: Content
    @Environment(\.isParchment) private var isParchment
    @Environment(\.keepsRowCards) private var keepsRowCards

    var body: some View {
        Group { content }.listRowBackground(isParchment || keepsRowCards ? Color.groupedRow : nil)
    }
}

private struct PaperPage: ViewModifier {
    @Environment(\.isParchment) private var isParchment
    @Environment(\.keepsRowCards) private var keepsRowCards

    private var laysItsPage: Bool { isParchment || keepsRowCards }

    func body(content: Content) -> some View {
        content
            .scrollContentBackground(laysItsPage ? .hidden : .automatic)
            .background { if laysItsPage { Color.groupedPage.ignoresSafeArea() } }
    }
}

public extension View {
    /// For a screen that is not a list — an empty state, a wait, a report of
    /// failure: a list lays its own paper, these would stay white on it.
    func pinkhaPaper() -> some View { modifier(BarePage()) }
}

private struct BarePage: ViewModifier {
    @Environment(\.isParchment) private var isParchment

    func body(content: Content) -> some View {
        content
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background {
                // Left alone elsewhere: a sheet keeps its own surface in dark.
                if isParchment {
                    #if canImport(UIKit)
                    Color(uiColor: .pinkhaPage).ignoresSafeArea()
                    #else
                    Parchment.page.ignoresSafeArea()
                    #endif
                }
            }
    }
}
