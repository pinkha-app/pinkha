import SwiftUI
import PinkhaCore
import PinkhaFFI
import PinkhaRichText

// ── Building callbacks and block rows ────────────────────────────────────────

/// Installs the selection-mode tap-to-toggle recogniser when active.
/// Off, the modifier is a no-op so taps fall through to inner Buttons
/// (notably the navigation Button in `ChildLeafRowView`).
private struct SelectionTapModifier: ViewModifier {
    let active: Bool
    let onTap: () -> Void

    func body(content: Content) -> some View {
        if active {
            content
                .contentShape(Rectangle())
                .onTapGesture(perform: onTap)
        } else {
            content
        }
    }
}

/// Takes a row's height away without removing it from the list, which would
/// disturb the drag in progress.
private struct FoldedRowModifier: ViewModifier {
    let isFolded: Bool

    func body(content: Content) -> some View {
        content
            .frame(height: isFolded ? 0 : nil)
            .opacity(isFolded ? 0 : 1)
            .accessibilityHidden(isFolded)
    }
}

public extension LeafView {

    /// Builds the full row for a block in the List: selection HStack + content + gestures.
    @ViewBuilder
    func blockListRow(_ block: Binding<EditableBlock>, hidden: Set<String>) -> some View {
        if !hidden.contains(block.wrappedValue.id) { shownBlockRow(block).stillWhileSettling(readingPause) }
    }

    @ViewBuilder
    private func shownBlockRow(_ block: Binding<EditableBlock>) -> some View {
        let b = block.wrappedValue
        // Bible-Strong-style spotlight: when this doc was opened from a
        // search hit, the matched block stays crisp while every other
        // block is blurred and dimmed until the user takes back control
        // (tap or scroll past the 0.6s grace window). The optional
        // accent tint behind the focused block is gated by AppSettings
        // so users can pick blur-only or blur-plus-tint.
        let isSpotlit = spotlightBlockId == b.id
        let isDimmed  = spotlightBlockId != nil && !isSpotlit
        let showTint  = isSpotlit && settings.spotlightTinted
        // Lock disables editing, NOT navigation. Page-reference blocks are
        // pure navigation targets (tap = push child doc) so we keep them
        // tappable even on a locked / selection-mode parent — otherwise an
        // imported, locked Notion page would trap the user with no way to
        // drill into its sub-pages.
        LeafBlockRow(
            block: block,
            autoFocusId: $vm.autoFocusId,
            autoFocusOffset: $vm.autoFocusOffset,
            cb: blockCallbacks(for: b),
            ordinal: vm.numberedListOrdinal(of: b),
            bars: vm.enclosingBars(of: b),
            // A table is told it is read-only instead (`isReadOnly`): under
            // `.disabled` it would get no touch, and a wide one could not be
            // scrolled on the locked leaf where it is read.
            editable: !((vm.locked || isSelecting) && !b.content.isNavigationTarget && !b.content.scrollsSideways),
            // In selection mode every tap selects, whatever the block opens.
            interactive: !isSelecting && (!vm.locked || b.content.isNavigationTarget || b.content.scrollsSideways),
            offersMenu: !isSelecting && !(vm.locked && b.content.scrollsSideways),
            card: blockCard(b.id)
        ) {
            if isSelecting { selectionMark(b) }
        }
        // contentShape + onTapGesture used to be unconditional, which
        // installed an HStack-level tap recogniser that swallowed taps
        // before they could reach inner controls (notably the Button
        // inside ChildLeafRowView, killing navigation on locked docs).
        // We now only install the tap-to-toggle handler in selection
        // mode, where the behaviour is actually wanted.
        .modifier(SelectionTapModifier(active: isSelecting,
                                       onTap: {
            toggleSelection(b.id)
        }))
        .modifier(FoldedRowModifier(isFolded: isFolded(b.id)))
        // No long-press here: outside selection mode it opens the row's
        // `.contextMenu`, inside it lifts the block (`offersMenu`).
        // Spotlight visuals — the matched block stays sharp while every
        // other block is blurred + dimmed. An optional accent tint
        // behind the focused row is shown only when the user opted into
        // it in Settings — default is blur-only.
        .background(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(effectiveAccentColor.opacity(showTint ? 0.10 : 0))
                .padding(.horizontal, -8)
        )
        .blur(radius: isDimmed ? 3 : 0)
        .opacity(isDimmed ? 0.45 : 1)
        // Single animation modifier on the shared source of truth.
        // Stacking one `.animation(...)` per derived flag was creating
        // extra preference dependencies on every row and helped trigger
        // the AttributeGraph recursion logged in Sentry (APPLE-IOS-7).
        .animation(.easeInOut(duration: 0.35), value: spotlightBlockId)
        // No `listRow*` here: on iOS 27 `.reorderable()` drops them. The
        // row's chrome is set on the ForEach (`LeafView.blockRows`).
        .swipeActions(edge: .leading) {
            // Right-swipe = indent (block slides right, matches gesture
            // direction). FFI's `indentBlock` no-ops if the block is
            // already the first child or has no previous sibling, so
            // we don't need to gate the button on hierarchy state.
            if !vm.locked && !isSelecting {
                Button {
                    Haptic.tap()
                    vm.indentBlock(id: b.id)
                } label: {
                    Label("Indent", systemImage: "arrow.right.to.line")
                }
                .tint(.blue)
            }
        }
        .swipeActions(edge: .trailing) {
            if !vm.locked && !isSelecting {
                // Destructive primary stays as `.delete` — full-swipe
                // triggers it (preserves the long-standing UX).
                Button(role: .destructive) { vm.deleteBlock(id: b.id) } label: {
                    Label("Delete", systemImage: "trash")
                }
                .tint(.red)
                // Outdent as secondary — left-swipe surfaces both
                // buttons; partial swipe reveals them without firing
                // delete. Direction matches the block's movement (left).
                Button {
                    Haptic.tap()
                    vm.outdentBlock(id: b.id)
                } label: {
                    Label("Outdent", systemImage: "arrow.left.to.line")
                }
                .tint(.orange)
            }
        }
    }

    /// Builds the `BlockCallbacks` bundle for a given block.
    /// Centralises block event routing logic to the VM.
    func blockCallbacks(for block: EditableBlock) -> BlockCallbacks {
        BlockCallbacks(
            onSave: {
                guard let idx = vm.blocks.firstIndex(where: { $0.id == block.id }) else { return }
                vm.saveBlock(vm.blocks[idx])
            },
            onSaveSpans: { spans in vm.saveBlock(id: block.id, spans: spans) },
            onDelete: {
                if let idx = vm.blocks.firstIndex(where: { $0.id == block.id }) {
                    if idx > 0 {
                        let prevId = vm.blocks[idx - 1].id
                        vm.deleteBlock(id: block.id)
                        vm.autoFocusId = prevId
                    } else {
                        vm.deleteBlock(id: block.id)
                        focusTitle = true
                    }
                }
            },
            onNewBlock: { afterSpans in
                // Notion-style continuation : pressing Return on a Todo /
                // bulleted / numbered item creates another row of the
                // SAME kind so the user can keep listing without re-
                // picking the type from the block menu. On all other
                // blocks (paragraph, heading, quote…) we fall back to a
                // plain text block — headings shouldn't cascade.
                //
                // Empty-row exit : pressing Return on an *empty* list
                // row converts the current block back to text and does
                // NOT create a new row — same break-out shortcut as
                // Notes / Notion.
                // Code leaves the same way.
                let isListRow: Bool = {
                    switch block.content {
                    case .todo, .bulletedListItem, .numberedListItem, .code, .comment: return true
                    default: return false
                    }
                }()
                let blockIsEmpty = block.spans.allSatisfy { $0.content.isEmpty }
                if isListRow && blockIsEmpty && afterSpans.isEmpty {
                    vm.convertWhileTyping(id: block.id, TypedConversion(
                        typed: [], content: .text([]), caret: 0))
                    return
                }
                if afterSpans.isEmpty, vm.startTableFromTypedHeader(id: block.id) { return }
                if afterSpans.isEmpty, vm.startCommentFromTypedMark(id: block.id) { return }
                let nextType: NewBlockType
                switch block.content {
                case .todo:              nextType = .todo
                case .bulletedListItem:  nextType = .bulleted
                case .numberedListItem:  nextType = .numbered
                default:                 nextType = .text
                }
                let newId = vm.addBlock(type: nextType, initialSpans: afterSpans, afterId: block.id)
                // Inside the callout, the row comes with a new bar and maybe
                // a fold that opens: it takes the keyboard as it appears.
                if case .callout = block.content { vm.keyboardHandoverId = newId }
            },
            // Backspace at the start of the block. What happens is decided
            // by `BackspaceAtStart.decide`, whose rule is that no text may
            // disappear; a refusal is felt, not silent.
            onMerge: { spansToMerge in
                let titleLength = vm.title.count
                let action = vm.backspaceAtStart(of: block.id, spans: spansToMerge)
                switch action {
                case .mergeIntoTitle:
                    titleFocusOffset = titleLength
                    focusTitle = true
                case .keep:
                    Haptic.soft()
                case .mergeIntoPrevious, .deletePreviousDivider:
                    break
                }
                return action.removesBlock
            },
            onNavigatePrevious: {
                guard !vm.isNavigating else { return }
                guard let idx = vm.blocks.firstIndex(where: { $0.id == block.id }) else { return }
                if idx > 0 {
                    let nid = vm.blocks[idx - 1].id
                    vm.autoFocusOffset = nil; vm.autoFocusId = nid
                    vm.startNavigationRepeat(from: nid, next: false)
                } else { focusTitle = true }
            },
            onNavigateNext: {
                guard !vm.isNavigating else { return }
                guard let idx = vm.blocks.firstIndex(where: { $0.id == block.id }),
                      idx < vm.blocks.count - 1 else { return }
                let nid = vm.blocks[idx + 1].id
                vm.autoFocusOffset = 0; vm.autoFocusId = nid
                vm.startNavigationRepeat(from: nid, next: true)
            },
            onStopNavigationRepeat: { vm.stopNavigationRepeat() },
            onFocus: { vm.activeBlockId = block.id },
            onToggleDone: { vm.toggleBlockDone(id: block.id) },
            onChangeIcon: { icon in vm.updateBlockIcon(id: block.id, icon: icon) },
            onConvertContent: { content in vm.convertBlockContent(id: block.id, to: content) },
            onChangeKind: { kind in vm.editBlocks([block.id], .changeKind(kind: kind)) },
            onConvertTyped: { conversion in vm.convertWhileTyping(id: block.id, conversion) },
            onSetTaskState: { state in vm.setTaskState(id: block.id, state) },
            onSetListStart: { start in vm.setListStart(id: block.id, start) },
            onSaveTable: { table in vm.saveTable(id: block.id, table) },
            onEndUndoStep: { vm.endUndoStep() },
            onOpenFootnote: { label in showBlock(vm.note(for: label)) },
            onOpenFootnoteMark: { label in showBlock(vm.firstMark(of: label)) },
            onTypeFootnoteMark: { label in vm.addNoteIfMissing(for: label) },
            onEditFormula: { edit in editedFormula = edit },
            onOpenTag: { name in openedTag = OpenedTag(name: name) },
            onTagLookup: { [weak vm] in (try? vm?.api.listTags())?.map(\.name) ?? [] },
            isFolded: vm.foldedCallouts.contains(block.id),
            onToggleFold: { withAnimation(.easeInOut(duration: 0.2)) { vm.toggleFold(id: block.id) } },
            onPasteText: { text in vm.pasteBlocks(text, at: block.id) },
            onPasteBlocks: { board in vm.pasteFromBoard(board, at: block.id) },
            onCopy: { if vm.copyBlock(id: block.id) { Haptic.success() } },
            isActive: vm.activeBlockId == block.id,
            isReadOnly: vm.locked || isSelecting,
            onSettleTyping: { spans in vm.settleTyping(id: block.id, typed: spans) },
            takesKeyboardOnEntry: vm.keyboardHandoverId == block.id,
            onSlashCommand: { pick in
                guard let type = NewBlockType(rawValue: pick.command.id) else { return }
                vm.applySlashCommand(type, to: block.id, pick: pick)
                if type.comesFromAPicker {
                    vm.activeBlockId = block.id
                    insertBlock(type)
                }
            },
            onUndo: { vm.undo() },
            onRedo: { vm.redo() },
            canUndoProvider: { vm.canUndo },
            canRedoProvider: { vm.canRedo },
            onIndent: { vm.indentBlock(id: block.id) },
            onOutdent: { vm.outdentBlock(id: block.id) },
            onSetBlockColor: { color in vm.setBlockColor(id: block.id, color: color) },
            onSetBlockBackgroundColor: { color in
                vm.setBlockBackgroundColor(id: block.id, color: color)
            },
            // Per-block override wins; otherwise inherit the
            // leaf-level direction (already loaded into the VM).
            effectiveTextDirection: block.textDirection ?? vm.textDirection,
            onSetBlockTextDirection: { dir in
                vm.setBlockTextDirection(id: block.id, direction: dir)
            },
            // `@`-mention candidates : every leaf the user can
            // link to. We include the doc currently being edited so
            // a library with a single doc still gets a non-empty
            // list (otherwise the bar wouldn't appear on first use).
            onMentionLookup: { [weak vm] in
                guard let vm,
                      let docs = try? vm.api.listLeaves() else { return [] }
                return docs.map { MentionCandidate(
                    id: $0.id,
                    title: $0.titlePlain.isEmpty ? "Untitled" : $0.titlePlain) }
            },
            onDuplicate: { vm.duplicateBlock(id: block.id) },
            accentColor: effectiveAccentColor,
            themeForegroundColor: effectiveTheme.effectiveForegroundColor(darkVariant: effectiveThemeDarkVariant),
            keyboardAppearance: effectiveKeyboardAppearance,
            onOpenInternalLeaf: { leafId in pushedLeaf = PushedLeaf(id: leafId) },
            onOpenLeafLink: { url in openLeafLink(url) },
            onLinkToHeading: {
                vm.copyLink(toHeading: block)
            },
            loadSection: { url in vm.section(at: url) },
            resolveChildLeaf: { childId in
                // The child-page row needs a title + optional icon. We load
                // the leaf JSON synchronously off the SQLite store —
                // cheap on local disk, and the call is gated by `.onAppear`
                // in `ChildLeafRowView` so we hit the store at most once
                // per child block surfaced.
                guard let doc = try? vm.api.getLeaf(id: childId) else { return nil }
                let title = doc.title.map(\.content).joined()
                return (title: title, icon: doc.icon)
            }
        )
    }
}
