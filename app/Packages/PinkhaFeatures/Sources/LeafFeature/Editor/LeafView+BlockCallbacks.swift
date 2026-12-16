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

public extension LeafView {

    /// Builds the full row for a block in the List: selection HStack + content + gestures.
    @ViewBuilder
    func blockListRow(_ block: Binding<EditableBlock>) -> some View {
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
        HStack(alignment: .center, spacing: 10) {
            if editMode == .active { selectionButton(b.id) }
            // Visual indentation for nested blocks. The Rust domain models
            // nesting as `Block.children`; we flatten the tree at load time
            // and translate the resulting `depth` to a leading padding here.
            // Each level shifts the block right by 20 pt — enough to read at
            // a glance, conservative to fit nested-3 on a narrow phone.
            if b.depth > 0 {
                Spacer().frame(width: CGFloat(b.depth) * 20)
            }
            BlockRowView(
                block: block,
                autoFocusId: $vm.autoFocusId,
                autoFocusOffset: $vm.autoFocusOffset,
                cb: blockCallbacks(for: b)
            )
            // Lock disables editing, NOT navigation. Page-reference
            // blocks are pure navigation targets (tap = push child doc)
            // so we keep them tappable even on a locked / selection-mode
            // parent — otherwise an imported, locked Notion page would
            // trap the user with no way to drill into its sub-pages.
            .disabled((vm.locked || editMode == .active) && !b.content.isNavigationTarget)
            .allowsHitTesting((!vm.locked && editMode != .active) || b.content.isNavigationTarget)
        }
        // contentShape + onTapGesture used to be unconditional, which
        // installed an HStack-level tap recogniser that swallowed taps
        // before they could reach inner controls (notably the Button
        // inside ChildLeafRowView, killing navigation on locked docs).
        // We now only install the tap-to-toggle handler in selection
        // mode, where the behaviour is actually wanted.
        .modifier(SelectionTapModifier(active: editMode == .active,
                                       onTap: {
            withAnimation(.easeInOut(duration: 0.15)) { toggleSelection(b.id) }
        }))
        // Long-press is now reserved for the row's `.contextMenu`
        // (Change to / Delete). Reorganize mode is reachable via the
        // "Select" toolbar button at the top — keeping a competing
        // long-press here would steal the gesture and block the menu.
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
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .listRowInsets({
            // Base inset 20 pt + extra horizontal padding driven by
            // the customize sheet's `MARGINS` slider. The slider's
            // range is 0.0 … 0.6 of leaf width — we map that to a
            // 0 … 80 pt extra horizontal margin via a soft cap.
            let extra = vm.readerSettings.customLayoutEnabled
                ? CGFloat(vm.readerSettings.marginScale * 120)
                : 0
            return EdgeInsets(top: 0, leading: 20 + extra, bottom: 0, trailing: 20 + extra)
        }())
        .swipeActions(edge: .leading) {
            // Right-swipe = indent (block slides right, matches gesture
            // direction). FFI's `indentBlock` no-ops if the block is
            // already the first child or has no previous sibling, so
            // we don't need to gate the button on hierarchy state.
            if !vm.locked && editMode != .active {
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
            if !vm.locked && editMode != .active {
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
                let isListRow: Bool = {
                    switch block.content {
                    case .todo, .bulletedListItem, .numberedListItem: return true
                    default: return false
                    }
                }()
                let blockIsEmpty = block.spans.allSatisfy { $0.content.isEmpty }
                if isListRow && blockIsEmpty && afterSpans.isEmpty {
                    vm.convertBlockContent(id: block.id, to: .text([]))
                    return
                }
                let nextType: NewBlockType
                switch block.content {
                case .todo:              nextType = .todo
                case .bulletedListItem:  nextType = .bulleted
                case .numberedListItem:  nextType = .numbered
                default:                 nextType = .text
                }
                vm.addBlock(type: nextType, initialSpans: afterSpans, afterId: block.id)
            },
            // Backspace at the start of an image's caption would merge the
            // caption up and delete the block — the image with it.
            onMerge: block.content.isImage ? nil : vm.blocks.first?.id == block.id ? { spansToMerge in
                // First block: merge its content into the title.
                let tail = spansToMerge.map(\.content).joined()
                let mergeOffset = vm.title.count
                vm.title += tail
                vm.saveTitle()
                vm.deleteBlock(id: block.id)
                titleFocusOffset = mergeOffset
                focusTitle = true
            } : { spansToMerge in
                guard let idx = vm.blocks.firstIndex(where: { $0.id == block.id }), idx > 0 else { return }
                let prevIdx = idx - 1
                // Text merged up into an image would become its caption.
                if vm.blocks[prevIdx].content.isImage { return }
                // A verbatim block has no spans to receive the text: the
                // merge would delete this block and drop its words.
                if vm.blocks[prevIdx].content.isPreservedVerbatim { return }
                let prevId = vm.blocks[prevIdx].id
                let mergeOffset = vm.blocks[prevIdx].spans.map(\.content).joined().count
                vm.blocks[prevIdx].spans += spansToMerge
                vm.saveBlock(vm.blocks[prevIdx])
                vm.deleteBlock(id: block.id)
                vm.autoFocusOffset = mergeOffset
                vm.autoFocusId = prevId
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
            onLongPressSelection: { selectFromLongPress(block.id) },
            onFocus: { vm.activeBlockId = block.id },
            onToggleDone: { vm.toggleBlockDone(id: block.id) },
            onChangeIcon: { icon in vm.updateBlockIcon(id: block.id, icon: icon) },
            onConvertContent: { content in vm.convertBlockContent(id: block.id, to: content) },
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
            onOpenInternalLeaf: { leafId in pushedLeafId = leafId },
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
