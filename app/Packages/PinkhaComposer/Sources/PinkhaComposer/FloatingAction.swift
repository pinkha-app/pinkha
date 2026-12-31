import SwiftUI
import UIKit
import PinkhaCore

private let diameter: CGFloat = 54
private let gap: CGFloat = 8

extension View {
    /// What a list creates, above the tab bar on the left, under the thumb:
    /// the size and the height of a leaf's undo pill (Gloire's choice,
    /// 2026-12-31). The Mac keeps its creation buttons in the toolbar.
    public func floatingAction(isShown: Bool = true, @ViewBuilder _ action: () -> some View) -> some View {
        modifier(FloatingAction(isShown: isShown, action: action()))
    }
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

private struct FloatingAction<Action: View>: ViewModifier {
    let isShown: Bool
    let action: Action

    private var floats: Bool { isShown && UIDevice.current.userInterfaceIdiom != .mac }

    func body(content: Content) -> some View {
        content
            // The last row can be scrolled clear of it.
            .contentMargins(.bottom, floats ? diameter + 2 * gap : 0, for: .scrollContent)
            .overlay(alignment: .bottomLeading) {
                if floats {
                    action
                        .buttonStyle(.plain)
                        .bouncesInPlace()
                        .padding(.leading, 24)
                        .padding(.bottom, gap)
                        .transition(.opacity)
                }
            }
    }
}
