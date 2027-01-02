import PinkhaDesignSystem
import PinkhaFFI
import SwiftUI
import PinkhaCore

/// The buttons above the grid and the menus. Drawn on the page, in every
/// mode: the system's bar would come and go between them.
extension RecentsView {
    var floatingButtons: some View {
        HStack {
            if isCreatingGroup {
                RoundGlassButton("Cancel", systemImage: "xmark", diameter: barButton.size, action: cancelPulledGroup)
                    .accessibilityIdentifier("cancel-new-group")
                Spacer()
                RoundGlassButton(
                    "Create", systemImage: "checkmark", diameter: barButton.size, isProminent: true,
                    action: createPulledGroup)
                .accessibilityIdentifier("create-new-group")
            } else if isRenamingGroup {
                RoundGlassButton("Cancel", systemImage: "xmark", diameter: barButton.size, action: endRenaming)
                Spacer()
                RoundGlassButton(
                    "Rename", systemImage: "checkmark", diameter: barButton.size, isProminent: true,
                    action: commitRenaming)
            } else {
                RoundGlassButton("Settings", systemImage: "line.3.horizontal", diameter: barButton.size) {
                    composer.showingSettings = true
                }
                .bouncesInPlace()
                .opacity(selection == nil ? 1 : 0)
                .disabled(selection != nil)
                Spacer()
                HStack(spacing: 12) {
                    if let selection {
                        selectionButtons(selection)
                        RoundGlassButton(
                            "Done", systemImage: "checkmark", diameter: barButton.size, isProminent: true,
                            action: endSelecting)
                        .accessibilityIdentifier("done-selecting-button")
                    } else {
                        browsingButtons
                    }
                }
                .animation(nil, value: selection == nil)
            }
        }
        .offset(y: -barButton.growthBeyondBase / 2)
        .font(.pinkha(.body).weight(.medium))
        .imageScale(.large)
        .foregroundStyle(.primary)
        .tint(.primary)
        .dynamicTypeSize(...Self.largestTextInBars)
        .padding(.horizontal, PinkhaLayout.largeTitleMargin)
        .padding(.bottom, max(0, 10 - barButton.growthBeyondBase))
    }

    private var browsingButtons: some View {
        HStack(spacing: 0) {
            Button(action: openSearch) {
                Label("Search the leaves", systemImage: "magnifyingglass")
                    .labelStyle(.iconOnly)
                    .frame(width: barButton.size + 11, height: barButton.size)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(recents.current.cards.isEmpty)
            .accessibilityIdentifier("tab-search-button")
            optionsMenu.accessibilityIdentifier("options-menu")
        }
        .pinkhaGlassCapsule(in: Capsule())
        .bouncesInPlace()
    }

    /// Words where they fit, symbols where the text is too large for them.
    private func selectionButtons(_ ids: Set<String>) -> some View {
        ViewThatFits(in: .horizontal) {
            selectionButtons(ids, inWords: true)
            selectionButtons(ids, inWords: false)
        }
    }

    private func selectionButtons(_ ids: Set<String>, inWords: Bool) -> some View {
        HStack(spacing: 0) {
            Button {
                close(ids)
                endSelecting()
            } label: {
                barLabel("Take off", systemImage: "xmark", inWords: inWords)
            }
            .buttonStyle(.plain)
            Menu { moveDestinations(ids) } label: {
                barLabel("Move", systemImage: "arrow.right.square", inWords: inWords)
            }
            Menu {
                let arePinned = recents.allCards.filter { ids.contains($0.id) }.allSatisfy(\.isPinned)
                Button(
                    arePinned ? "Unpin leaves" : "Pin leaves", systemImage: arePinned ? "pin.slash" : "pin"
                ) {
                    withAnimation(settling) { recents.setPinned(ids, !arePinned) }
                }
                Button("Copy references", systemImage: "link") { copy(ids) }
            } label: {
                Label("Options", systemImage: "ellipsis")
                    .labelStyle(.iconOnly)
                    .frame(width: barButton.size + 4, height: barButton.size)
                    .contentShape(Rectangle())
            }
        }
        .disabled(ids.isEmpty)
        .opacity(ids.isEmpty ? 0.35 : 1)
        .padding(.horizontal, spacing.xs)
        .pinkhaGlassCapsule(in: Capsule())
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("selection-actions")
    }

    private func barLabel(_ title: LocalizedStringKey, systemImage: String, inWords: Bool) -> some View {
        Group {
            if inWords {
                Text(title).lineLimit(1).fixedSize()
            } else {
                Label(title, systemImage: systemImage).labelStyle(.iconOnly).frame(minWidth: 28)
            }
        }
            .padding(.horizontal, spacing.m)
            .frame(height: barButton.size)
            .contentShape(Rectangle())
    }

    @ViewBuilder
    private func moveDestinations(_ ids: Set<String>) -> some View {
        Section("Move to…") {
            ForEach(recents.groups, id: \.id) { group in
                if ids.isSubset(of: Set(group.cards.map(\.id))) {
                    Toggle(isOn: .constant(true)) {
                        Label { Text(verbatim: group.title) } icon: { Image(systemName: "square.on.square") }
                    }
                } else {
                    Button {
                        tell(withAnimation(settling) { recents.move(ids, toGroup: group.id) })
                        endSelecting()
                    } label: {
                        Label { Text(verbatim: group.title) } icon: { Image(systemName: "square.on.square") }
                    }
                }
            }
        }
        Button("New group…", systemImage: "plus") { nameGroup(taking: .moving(ids)) }
    }

    // MARK: - Menus

    private var optionsMenu: some View {
        Menu {
            let all = Set(recents.current.cards.map(\.id))
            manageAndSelect(all)
            Divider()
            if !recents.current.isMain {
                Button("Rename group", systemImage: "pencil", action: startRenaming)
            }
            ShareLink(item: recents.current.cards.map(reference).joined(separator: "\n\n")) {
                Label("Share", systemImage: "square.and.arrow.up")
            }
            .disabled(all.isEmpty)
            sortMenu.disabled(all.count < 2)
            Button("Copy references", systemImage: "doc.on.doc") { copy(all) }.disabled(all.isEmpty)
        } label: {
            Label("Options", systemImage: "ellipsis")
                .labelStyle(.iconOnly)
                .frame(width: barButton.size + 11, height: barButton.size)
                .contentShape(Rectangle())
        }
    }

    /// What the group capsule offers when it is held, as Safari's does.
    func capsuleMenu() -> [CardAction] {
        let all = Set(recents.current.cards.map(\.id))
        func order(_ title: String, _ symbol: String, _ order: RecentOrderFfi) -> CardAction {
            CardAction(title: title, symbol: symbol, isOn: recents.current.order == order) { arrange(order) }
        }
        return [
            CardAction(title: "", kind: .section([
                CardAction(title: String(localized: "Manage groups"), symbol: "list.bullet") { isShowingGroups = true },
                CardAction(
                    title: String(localized: "Select leaves"), symbol: "checkmark.circle", isDisabled: all.isEmpty
                ) { startSelecting(with: nil) },
            ])),
            CardAction(title: " ", kind: .section([
                CardAction(
                    title: String(localized: "Sort by"), symbol: "arrow.up.arrow.down",
                    kind: .submenu([
                        order(String(localized: "Last opened"), "clock", .lastOpened),
                        order(String(localized: "Free arrangement"), "hand.draw", .byHand),
                        order(String(localized: "Book order"), "book", .book),
                    ]), isDisabled: all.count < 2),
                CardAction(title: String(localized: "Copy references"), symbol: "link", isDisabled: all.isEmpty) {
                    copy(all)
                },
            ])),
            CardAction(title: "  ", kind: .section([
                CardAction(
                    title: String(localized: "Clear the Desk"), symbol: "xmark", kind: .destructive,
                    isDisabled: all.isEmpty, run: closeAll)
            ])),
        ]
    }

    @ViewBuilder
    private func manageAndSelect(_ all: Set<String>) -> some View {
        Button("Manage groups", systemImage: "list.bullet") { isShowingGroups = true }
        Button("Select leaves", systemImage: "checkmark.circle") { startSelecting(with: nil) }
            .disabled(all.isEmpty)
    }

    private var sortMenu: some View {
        Menu {
            Picker("Sort by", selection: Binding(get: { recents.current.order }, set: arrange)) {
                Label("Last opened", systemImage: "clock").tag(RecentOrderFfi.lastOpened)
                Label("Free arrangement", systemImage: "hand.draw").tag(RecentOrderFfi.byHand)
                Label("Book order", systemImage: "book").tag(RecentOrderFfi.book)
            }
            .pickerStyle(.inline)
            .labelsHidden()
        } label: {
            Label("Sort by", systemImage: "arrow.up.arrow.down")
        }
    }
}
