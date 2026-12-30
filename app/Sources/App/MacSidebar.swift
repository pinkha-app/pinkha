import SwiftUI
import PinkhaComposer
import PinkhaCore

/// The Mac's sidebar (#636). The system's draws its labels at 13 pt and
/// ignores their font; this one follows the app's text size.
///
/// Folded, it keeps a narrow strip: the button that opens it again, and the
/// sections as icons, so nothing is out of reach.
struct MacSidebar: View {
    @Bindable var composer: Composer
    let hasInboxNotification: Bool
    @Environment(AppSettings.self) private var settings

    private typealias Section = PinkhaCommands.Section

    var body: some View {
        VStack(alignment: .leading, spacing: MacTextSize.metric(2)) {
            foldButton
                .padding(.bottom, MacTextSize.metric(10))
            ForEach(Section.shown(withRecents: settings.showsRecentsTab), id: \.self) { section in
                row(section)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, MacTextSize.metric(10))
        .frame(width: composer.showsSidebar ? MacTextSize.metric(230) : MacTextSize.metric(64), alignment: .leading)
        .frame(maxHeight: .infinity, alignment: .top)
        .background(.background.secondary)
        .animation(.snappy(duration: 0.25), value: composer.showsSidebar)
    }

    // Drawn rather than a `List`: on the Mac the sidebar list style is a
    // grouped card with separators, cut at its trailing edge (measured).
    private func row(_ section: Section) -> some View {
        let isSelected = composer.selectedTab == section.tab
        let symbol = section == .inbox && hasInboxNotification ? "tray.badge.fill" : section.systemImage
        return Button {
            composer.selectedTab = section.tab
        } label: {
            HStack(spacing: MacTextSize.metric(10)) {
                Image(systemName: symbol)
                    .frame(width: MacTextSize.metric(26))
                if composer.showsSidebar {
                    Text(section.title)
                        .lineLimit(1)
                    Spacer(minLength: 0)
                }
            }
            .font(.pinkha(.body).weight(isSelected ? .semibold : .regular))
            .foregroundStyle(.primary)
            .padding(.vertical, MacTextSize.metric(7))
            .padding(.horizontal, MacTextSize.metric(8))
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                isSelected ? Color.primary.opacity(0.12) : .clear,
                in: RoundedRectangle(cornerRadius: MacTextSize.metric(8), style: .continuous))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(Text(section.title))
        .accessibilityLabel(Text(section.title))
        .accessibilityAddTraits(isSelected ? .isSelected : [])
    }

    // Typed: a bare ternary of literals may resolve to `String`, which no
    // catalogue translates.
    private var foldTitle: LocalizedStringKey {
        composer.showsSidebar ? "Hide Sidebar" : "Show Sidebar"
    }

    private var foldButton: some View {
        Button {
            composer.showsSidebar.toggle()
        } label: {
            Image(systemName: "sidebar.leading")
                .font(.pinkha(.title3))
                .foregroundStyle(.secondary)
                .frame(width: MacTextSize.metric(44), height: MacTextSize.metric(36))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(foldTitle)
        .accessibilityLabel(foldTitle)
        .padding(.top, MacTextSize.metric(6))
    }
}
