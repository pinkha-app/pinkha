import SwiftUI

/// A round button on glass, for bars drawn on the page. Neutral by default;
/// `isProminent` fills it — the one that confirms, or brings back to reading.
public struct RoundGlassButton: View {
    private let title: LocalizedStringKey
    private let systemImage: String
    private let diameter: CGFloat
    private let isProminent: Bool
    private let action: () -> Void

    public init(
        _ title: LocalizedStringKey, systemImage: String, diameter: CGFloat = 44,
        isProminent: Bool = false, action: @escaping () -> Void
    ) {
        self.title = title
        self.systemImage = systemImage
        self.diameter = diameter
        self.isProminent = isProminent
        self.action = action
    }

    public var body: some View {
        Button(action: action) {
            Label(title, systemImage: systemImage)
                .labelStyle(.iconOnly)
                .foregroundStyle(isProminent ? Color(uiColor: .systemBackground) : .primary)
                .frame(width: diameter, height: diameter)
                // A plain colour: on glass, `.primary` is a pale vibrancy.
                .background { if isProminent { Circle().fill(Color(uiColor: .label)) } }
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .accessibilityShowsLargeContentViewer { Label(title, systemImage: systemImage) }
        .pinkhaGlassCapsule(in: Circle())
    }
}
