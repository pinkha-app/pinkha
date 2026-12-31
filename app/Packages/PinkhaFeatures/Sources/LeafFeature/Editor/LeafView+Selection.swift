import SwiftUI
import PinkhaCore
import PinkhaFFI
import PinkhaRichText

// ── Selection mode ────────────────────────────────────────────────────────────
//
// One mode to select, move and edit blocks. The arrows button of the toolbar
// is the only way in: no gesture on the page enters it.

extension LeafView {
    var isSelecting: Bool { editMode == .active }

    func enterSelection() {
        withAnimation {
            editMode = .active
            focusTitle = false
            vm.stopNavigationRepeat()
        }
    }

    func leaveSelection() {
        withAnimation {
            editMode = .inactive
            selectedBlocks.removeAll()
            skippedBlockCount = 0
            copiedBlockCount = 0
        }
        endDrag()
    }

    func toggleSelection(_ id: String) {
        Haptic.tap()
        withAnimation(.easeInOut(duration: 0.15)) {
            selectedBlocks = BlockSelection.toggling(id, in: selectedBlocks, blocks: vm.blocks)
            skippedBlockCount = 0
            copiedBlockCount = 0
        }
    }

    func applyToSelection(_ action: BlockSelectionActionFfi) {
        Haptic.tap()
        withAnimation(.easeInOut(duration: 0.2)) {
            guard let outcome = vm.editBlocks(selectedBlocks, action) else { return }
            skippedBlockCount = Int(outcome.skipped)
            copiedBlockCount = 0
            // The copies are what one goes on to move or recolour.
            if action == .duplicate { selectedBlocks = Set(outcome.createdIds) }
            selectedBlocks.formIntersection(vm.blocks.map(\.id))
        }
    }

    func copySelection() {
        guard vm.copyBlocks(selectedBlocks) else { return }
        Haptic.success()
        withAnimation(.easeInOut(duration: 0.2)) {
            skippedBlockCount = 0
            copiedBlockCount = selectedBlocks.count
        }
    }

    // MARK: Moving

    /// The rows that move along fold away while the finger holds one of them:
    /// left where they were, they looked abandoned, then jumped after the drop.
    func lift(_ id: String) {
        withAnimation(.easeInOut(duration: 0.2)) {
            draggedBlock = id
            carriedBlocks = BlockSelection.carried(by: id, selection: selectedBlocks, blocks: vm.blocks)
        }
    }

    /// The list animates the drop itself and expects, before this returns, the
    /// held row at its new place and nothing else moved: moving the rows that
    /// go along in the same update crashes UICollectionView (« attempt to move
    /// item … to both … and … »). The real move comes one turn later.
    func drop(before target: String?) {
        guard let held = draggedBlock else { return }
        let carried = carriedBlocks
        let blocksBefore = vm.blocks
        vm.placeRow(held, before: target)
        Task { @MainActor in
            withAnimation(.easeInOut(duration: 0.2)) {
                if vm.moveBlocks(carried, before: target) == nil { vm.blocks = blocksBefore }
            }
            endDrag()
        }
    }

    func endDrag() {
        withAnimation(.easeInOut(duration: 0.2)) {
            draggedBlock = nil
            carriedBlocks = []
        }
    }

    func isFolded(_ id: String) -> Bool {
        id != draggedBlock && carriedBlocks.contains(id)
    }

    /// In selection mode each block sits on its own card, so that what is
    /// selected, and what is lifted over the others, can be told apart. Opaque:
    /// the lifted card passes over text.
    func blockCard(_ id: String) -> Color? {
        guard isSelecting else { return nil }
        let ink = effectiveTheme.effectiveForegroundColor(darkVariant: effectiveThemeDarkVariant)
            ?? Color(uiColor: .label)
        return leafPaper.mix(with: ink, by: selectedBlocks.contains(id) ? 0.22 : 0.07)
    }

    private func spokenValue(of block: EditableBlock) -> String {
        if case .math(let tex) = block.content { return Formula.spoken(tex) }
        return block.spans.isEmpty ? block.content.plainText : spokenText(block.spans)
    }

    /// The circle in front of each block.
    ///
    /// An overlay on a view without height, so that entering the mode does not
    /// make short rows taller and shift the page. The tap is the row's own.
    func selectionMark(_ block: EditableBlock) -> some View {
        let isSelected = selectedBlocks.contains(block.id)
        return Color.clear
            .frame(width: 28, height: 1)
            .overlay {
                Image(systemName: isSelected ? "checkmark.circle.fill" : "circle")
                    .font(.pinkha(.title3))
                    .foregroundStyle(isSelected ? effectiveAccentColor : .secondary)
            }
            .accessibilityElement()
            .accessibilityLabel("Select")
            .accessibilityValue(spokenValue(of: block))
            .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction { toggleSelection(block.id) }
            .accessibilityIdentifier("select-block")
    }

    @ToolbarContentBuilder
    var selectionToolbar: some ToolbarContent {
        ToolbarItem(placement: .principal) {
            Text("\(selectedBlocks.count) selected")
                .font(.pinkha(.headline))
                .monospacedDigit()
                .accessibilityIdentifier("selection-count")
        }
        ToolbarItemGroup(placement: .primaryAction) {
            Button { vm.undo() } label: { Image(systemName: "arrow.uturn.backward") }
                .disabled(!vm.canUndo)
                .tint(.primary)
                .accessibilityLabel("Undo")
            Button { vm.redo() } label: { Image(systemName: "arrow.uturn.forward") }
                .disabled(!vm.canRedo)
                .tint(.primary)
                .accessibilityLabel("Redo")
        }
        ToolbarSpacer(.fixed, placement: .primaryAction)
        ToolbarItem(placement: .primaryAction) {
            Button {
                Haptic.toggle()
                leaveSelection()
            } label: { Image(systemName: "checkmark") }
                .macGlassButton()
                .tint(.primary)
                .accessibilityLabel("Done")
        }
    }
}
