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
                .foregroundStyle(isProminent ? AnyShapeStyle(.background) : AnyShapeStyle(.primary))
                .frame(width: diameter, height: diameter)
                .background { if isProminent { Circle().fill(.primary) } }
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .pinkhaGlassCapsule(in: Circle())
    }
}
