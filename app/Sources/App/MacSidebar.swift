import SwiftUI
import PinkhaComposer
import PinkhaCore

/// The Mac's sidebar (#636). The system's draws its labels at 13 pt and
/// ignores their font; this one follows the app's text size.
///
/// Its sections look like the iPhone's tab bar: filled icons, and the one
/// shown in the accent colour.
///
/// Folded, it keeps a narrow strip: the button that opens it again, and the
/// sections as icons, so nothing is out of reach. Settings may have it leave
/// nothing instead (#790): `macShowSidebarButton` then brings it back.
///
/// A click on a section gives it the keyboard: the up and down arrows then
/// move through the sections. Text being edited keeps its arrows.
struct MacSidebar: View {
    @Bindable var composer: Composer
    let hasInboxNotification: Bool
    @Environment(\.isParchment) private var isParchment
    @Environment(AppSettings.self) private var settings
    @FocusState private var hasKeyboard: Bool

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
        // A shade under the list's paper, as the system's is under its page.
        .background(isParchment ? AnyShapeStyle(Parchment.nested) : AnyShapeStyle(.background.secondary))
        .animation(.snappy(duration: 0.25), value: composer.showsSidebar)
        // `onMoveCommand`, the Mac's own, does not exist under Catalyst.
        .focusable()
        .focused($hasKeyboard)
        // The pill already marks where the arrows are.
        .focusEffectDisabled()
        .onKeyPress(keys: [.upArrow, .downArrow]) { press in
            guard press.modifiers.isDisjoint(with: [.command, .option, .control, .shift]) else {
                return .ignored
            }
            composer.selectedTab = Section.tab(
                press.key == .upArrow ? -1 : 1,
                from: composer.selectedTab,
                withRecents: settings.showsRecentsTab)
            return .handled
        }
    }

    // Drawn rather than a `List`: on the Mac the sidebar list style is a
    // grouped card with separators, cut at its trailing edge (measured).
    private func row(_ section: Section) -> some View {
        let isSelected = composer.selectedTab == section.tab
        let symbol = section == .inbox && hasInboxNotification ? "tray.badge.fill" : section.systemImage
        return Button {
            composer.selectedTab = section.tab
            hasKeyboard = true
        } label: {
            HStack(spacing: MacTextSize.metric(12)) {
                // One square for all, so that wide and narrow symbols keep
                // the labels on a line.
                Image(systemName: symbol)
                    .symbolVariant(.fill)
                    .font(.pinkha(.title2).weight(section == .search ? .bold : .regular))
                    .frame(width: MacTextSize.metric(34), height: MacTextSize.metric(32))
                if composer.showsSidebar {
                    Text(section.title)
                        .font(.pinkha(.body).weight(isSelected ? .semibold : .regular))
                        .lineLimit(1)
                    Spacer(minLength: 0)
                }
            }
            .foregroundStyle(isSelected ? AnyShapeStyle(settings.accentColor) : AnyShapeStyle(.primary))
            .padding(.vertical, MacTextSize.metric(6))
            .padding(.horizontal, MacTextSize.metric(composer.showsSidebar ? 8 : 5))
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                isSelected ? Color.primary.opacity(0.12) : .clear,
                in: RoundedRectangle(cornerRadius: MacTextSize.metric(8), style: .continuous))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .pinkhaHoverControl(cornerRadius: MacTextSize.metric(8), outset: 0)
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
        .pinkhaHoverControl(cornerRadius: MacTextSize.metric(8), outset: 0)
        .help(foldTitle)
        .accessibilityLabel(foldTitle)
        .padding(.top, MacTextSize.metric(6))
    }
}
