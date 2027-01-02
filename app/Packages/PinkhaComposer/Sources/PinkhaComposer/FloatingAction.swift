import SwiftUI
import UIKit
import PinkhaCore

private let diameter: CGFloat = 54
private let gap: CGFloat = 28

/// The height a floating button takes at the foot of a screen, for what must
/// not cover it. The Mac floats none.
@MainActor public var floatingActionClearance: CGFloat {
    UIDevice.current.userInterfaceIdiom == .mac ? 0 : gap + diameter
}

extension View {
    /// What a list creates, floating where a leaf's undo pill does
    /// (Gloire's choice, 2026-12-31). The Mac keeps its creation buttons in
    /// the toolbar.
    public func floatingAction(isShown: Bool = true, @ViewBuilder _ action: () -> some View) -> some View {
        modifier(FloatingAction(isShown: isShown, action: action()))
    }

    /// The place of every floating button: clear of the tab bar, on the side
    /// of the hand chosen in Settings.
    public func floatingSpot() -> some View { modifier(FloatingSpot()) }
}

/// The round glass of a floating action.
public struct FloatingActionLabel: View {
    private let title: LocalizedStringKey
    private let symbol: String

    public init(_ title: LocalizedStringKey, systemImage symbol: String) {
        self.title = title
        self.symbol = symbol
    }

    public var body: some View {
        Label(title, systemImage: symbol)
            .labelStyle(.iconOnly)
            .font(.pinkha(.title3).weight(.semibold))
            .foregroundStyle(Color(uiColor: .label))
            .frame(width: diameter, height: diameter)
            .contentShape(Circle())
            .glassEffect(.regular.interactive(), in: .circle)
    }
}

private struct FloatingSpot: ViewModifier {
    @Environment(AppSettings.self) private var settings: AppSettings?
    @Environment(\.layoutDirection) private var direction

    private var side: HorizontalAlignment {
        (settings?.handedness ?? .right).edge(in: direction)
    }

    func body(content: Content) -> some View {
        content
            .padding(.horizontal, 24)
            .padding(.bottom, gap)
            .frame(maxWidth: .infinity, alignment: Alignment(horizontal: side, vertical: .bottom))
    }
}

private struct FloatingAction<Action: View>: ViewModifier {
    let isShown: Bool
    let action: Action

    private var floats: Bool { isShown && UIDevice.current.userInterfaceIdiom != .mac }

    func body(content: Content) -> some View {
        content
            // The last row can be scrolled clear of it.
            .contentMargins(.bottom, floats ? diameter + gap + 8 : 0, for: .scrollContent)
            .overlay(alignment: .bottom) {
                if floats {
                    action
                        .buttonStyle(.plain)
                        .bouncesInPlace()
                        .floatingSpot()
                        .transition(.opacity)
                }
            }
    }
}
