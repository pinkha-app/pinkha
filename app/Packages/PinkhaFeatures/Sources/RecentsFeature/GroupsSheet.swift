import PinkhaCore
import LeafFeature
import PinkhaDesignSystem
import PinkhaFFI
import SwiftUI
import UIKit

/// The groups, one under the other: to go to one, make one, name, move or
/// delete it.
struct GroupsSheet: View {
    /// The references of a group's cards, as they are copied and shared.
    let text: (RecentGroupFfi) -> String
    let open: (RecentGroupFfi, RecentCardFfi) -> Void
    let openSettings: () -> Void

    @Environment(RecentsModel.self) private var recents
    @Environment(BriefMessages.self) private var messages: BriefMessages?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.dynamicTypeSize) private var textSize
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var settling: Animation? { reduceMotion ? nil : PinkhaMotion.settle }
    @State private var isNaming = false
    @State private var name = ""
    @State private var takesOpenCards = false
    @State private var isEditing = false
    @State private var renaming: RecentGroupFfi?
    @State private var newName = ""

    var body: some View {
        NavigationStack {
            PinkhaList {
                ForEach(recents.groups, id: \.id) { group in row(group) }
                    .onMove { source, destination in recents.moveGroups(from: source, to: destination) }

                Section {
                    newGroupRow("New empty group", takesOpenCards: false)
                    newGroupRow("New group with the open leaves", takesOpenCards: true)
                        .disabled(recents.current.cards.isEmpty)
                }

                Section {
                    Button(action: openSettings) {
                        HStack(spacing: 14) {
                            rowIcon("gearshape")
                            Text("Settings").foregroundStyle(.primary)
                            Spacer()
                            Image(systemName: "chevron.right")
                                .font(.pinkha(.footnote).weight(.semibold))
                                .foregroundStyle(.tertiary)
                                .accessibilityHidden(true)
                        }
                        .contentShape(.rect)
                    }
                }
            }
            .tint(.primary)
            .alert(
                "Rename group",
                isPresented: Binding(get: { renaming != nil }, set: { if !$0 { renaming = nil } })
            ) {
                TextField("Group name", text: $newName)
                Button("Rename") {
                    if let group = renaming { recents.rename(group: group.id, to: newName) }
                    renaming = nil
                }
                Button("Cancel", role: .cancel) { renaming = nil }
            }
            .alert("New group", isPresented: $isNaming) {
                TextField("Group name", text: $name)
                Button("Create") {
                    let cards = takesOpenCards ? Set(recents.current.cards.map(\.id)) : []
                    recents.addGroup(named: name, moving: cards, opens: true)
                    name = ""
                    dismiss()
                }
                Button("Cancel", role: .cancel) { name = "" }
            }
            .navigationTitle("Leaf groups")
            .navigationBarTitleDisplayMode(.inline)
            .environment(\.editMode, .constant(isEditing ? .active : .inactive))
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    if isEditing {
                        Button(role: .confirm) { withAnimation { isEditing = false } }.macGlassButton()
                    } else {
                        Button("Edit") { withAnimation { isEditing = true } }.tint(.primary).macGlassButton()
                    }
                }
                if !isEditing {
                    ToolbarItem(placement: .confirmationAction) { Button(role: .confirm) { dismiss() }.macGlassButton() }
                }
            }
        }
        .briefMessages(messages)
        .tint(.primary)
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .pinkhaSoftScrollEdges()
    }

    private func row(_ group: RecentGroupFfi) -> some View {
        let isCurrent = group.id == recents.current.id
        return Button {
            recents.select(group: group.id)
            dismiss()
        } label: {
            HStack(spacing: 14) {
                rowIcon(group.isMain ? "rectangle.stack" : "square.on.square")
                HStack(spacing: 0) {
                    Text(verbatim: group.title)
                    if group.isMain {
                        Text(verbatim: " — \(group.cards.count)").foregroundStyle(.secondary).monospacedDigit()
                    }
                }
                .fontWeight(isCurrent ? .semibold : .regular)
                .lineLimit(textSize.isAccessibilitySize ? 3 : 1)
                Spacer()
                if isEditing {
                    Menu { menu(of: group, withCards: false) } label: {
                        Image(systemName: "ellipsis.circle")
                            .font(.pinkha(.title3))
                            .frame(width: 44, height: 44)
                            .contentShape(.rect)
                    }
                    .accessibilityLabel(Text("Options"))
                } else if isCurrent {
                    Image(systemName: "checkmark").font(.pinkha(.body).weight(.semibold)).accessibilityHidden(true)
                }
            }
            .contentShape(.rect)
        }
        .buttonStyle(.pinkhaRowPress)
        .accessibilityAddTraits(isCurrent ? .isSelected : [])
        .moveDisabled(group.isMain)
        .contextMenu { if !isEditing { menu(of: group, withCards: true) } }
        .swipeActions(edge: .trailing, allowsFullSwipe: true) {
            if !group.isMain {
                Button(role: .destructive) { delete(group) } label: { Label("Delete", systemImage: "trash") }
                    .tint(.red)
                // Darker than `.gray`, on which white reads badly.
                Button("Rename", systemImage: "pencil") { startRenaming(group) }
                    .tint(Color(white: 0.29))
            }
        }
    }

    private func startRenaming(_ group: RecentGroupFfi) {
        newName = group.name
        renaming = group
    }

    private func delete(_ group: RecentGroupFfi) {
        guard let removal = withAnimation(settling, { recents.delete(group: group.id) }) else { return }
        messages?.show(.removed(removal, from: recents, settling: settling))
    }

    @ViewBuilder
    private func menu(of group: RecentGroupFfi, withCards: Bool) -> some View {
        let text = text(group)
        ShareLink(item: text) { Label("Share", systemImage: "square.and.arrow.up") }
            .disabled(group.cards.isEmpty)
        Button("Copy references", systemImage: "link") {
            UIPasteboard.general.string = text
            messages?.show(.copied)
        }
            .disabled(group.cards.isEmpty)
        if !group.isMain {
            Divider()
            Button("Rename", systemImage: "pencil") { startRenaming(group) }
            Button("Delete", systemImage: "trash", role: .destructive) { delete(group) }
                .tint(.red)
        }
        if withCards && !group.cards.isEmpty {
            Divider()
            ForEach(group.cards, id: \.id) { card in
                Button { open(group, card) } label: { Text(verbatim: card.displayTitle) }
            }
        }
    }

    private func newGroupRow(_ title: LocalizedStringKey, takesOpenCards takes: Bool) -> some View {
        Button {
            takesOpenCards = takes
            isNaming = true
        } label: {
            HStack(spacing: 14) {
                rowIcon("plus")
                Text(title).foregroundStyle(.primary)
            }
            .contentShape(.rect)
        }
    }

    private func rowIcon(_ name: String) -> some View {
        Image(systemName: name).font(.pinkha(.title3)).frame(width: 32).accessibilityHidden(true)
    }
}
