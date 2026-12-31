import SwiftUI
import PinkhaCore
import PhotosUI
import LeafFeature
import PinkhaDesignSystem
import PinkhaRichText
import PinkhaFFI

/// Doc-like header for a Book : cover banner (optional) + icon
/// (optional) + large editable title + rich-text description. Mirrors
/// the visual treatment of `LeafDecorView` so a book opens
/// with the same hero it would have as a Notion page. All edits route
/// through the view model — no direct FFI call inside the view.
public struct BookHeaderView: View {
    @Bindable var vm: BookViewModel
    @State private var recentEmojis = loadRecentEmojis()
    @Environment(\.readableColumnMargin) private var columnMargin

    @State private var photoSelection: PhotosPickerItem?
    @State private var photosPickerOpen = false
    @State private var filePickerOpen = false
    @State private var emojiPickerOpen = false
    @State private var coverPickerOpen = false
    @State private var titleDraft = ""
    @FocusState private var titleFocused: Bool
    /// The description is written in the leaf's editor, with its keyboard
    /// bar: styles, highlight, colour, link, undo, line break.
    @State private var descriptionDraft: [InlineTextFfi] = []
    @State private var descriptionEditing = false
    @State private var descriptionHistory = TypingHistory<[InlineTextFfi]>()
    /// Set while undo or redo writes the draft, so the write is not
    /// recorded as a change of its own.
    @State private var replayingHistory = false
    /// Something was typed since the last save. Leaving the book or the
    /// app may take the view away before blur saves it: only a typed draft
    /// is saved then, never one still waiting for the book to load.
    @State private var descriptionTyped = false
    @Environment(AppSettings.self) private var settings
    @Environment(\.scenePhase) private var scenePhase


    public var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let coverId = vm.cover {
                coverBanner(coverId)
                    // `containerRelativeFrame(.horizontal)` makes the
                    // banner ignore parent padding and bleed edge-to-
                    // edge, matching the leaf cover behaviour.
                    .containerRelativeFrame(.horizontal) { width, _ in width + 2 * columnMargin }
                    .frame(height: 220)
                    .clipped()
                    .offset(x: -columnMargin)
                    .overlay(alignment: .bottomLeading) {
                        iconButton
                            .padding(.leading, 24)
                            .offset(y: 42)
                    }
            } else if vm.icon != nil {
                iconButton
                    .padding(.horizontal, 20)
                    .padding(.top, 14)
            }

            if !vm.locked {
                HStack(spacing: 22) {
                    changeCoverButton
                    changeIconButton
                }
                .buttonStyle(.headerAction)
                .foregroundStyle(.secondary)
                .padding(.horizontal, 20)
                .padding(.top, vm.cover == nil && vm.icon == nil ? 12 : 50)
            } else if vm.cover != nil {
                // Reserve the same vertical slot when locked so the
                // title doesn't slide upward — matches the leaf
                // header treatment.
                Color.clear.frame(height: 50)
            }

            // Title + description. A locked title renders plain Text —
            // not a disabled TextField, which proved bypassable on device
            // (iOS 26 quirk with `axis: .vertical` fields). The locked
            // description keeps its styles in a read-only editor, and is
            // left out when empty: no "Add a description" placeholder.
            if vm.locked {
                Text(vm.titlePlain.isEmpty ? String(localized: "Untitled") : vm.titlePlain)
                    .font(.system(size: 34, weight: .bold))
                    .padding(.horizontal, 20)
                    .padding(.top, 12)
                if !vm.descriptionSpans.isEmpty {
                    descriptionEditor
                        .disabled(true)
                        .padding(.horizontal, 20)
                        .padding(.top, 8)
                        .padding(.bottom, 4)
                }
            } else {
                // Title — large, freely-editable, syncs to VM on blur.
                TextField("Untitled", text: $titleDraft, axis: .vertical)
                    .font(.system(size: 34, weight: .bold))
                    .focused($titleFocused)
                    .padding(.horizontal, 20)
                    .padding(.top, 12)
                    .onAppear { titleDraft = vm.titlePlain }
                    .onChange(of: vm.titlePlain) { _, v in
                        if !titleFocused { titleDraft = v }
                    }
                    .onChange(of: titleFocused) { _, focused in
                        if !focused, titleDraft != vm.titlePlain {
                            vm.saveTitle(titleDraft)
                        }
                    }

                descriptionEditor
                    .padding(.horizontal, 20)
                    .padding(.top, 8)
                    .padding(.bottom, 4)
                    .onAppear { descriptionDraft = vm.descriptionSpans }
                    .onChange(of: vm.descriptionSpans) { _, spans in
                        guard !descriptionEditing, spans != descriptionDraft else { return }
                        descriptionDraft = spans
                        descriptionHistory.reset()
                    }
                    // Only what is typed is a step: the book read again
                    // writes the draft too, while nobody edits it.
                    .onChange(of: descriptionDraft) { old, _ in
                        if descriptionEditing {
                            descriptionTyped = true
                            if !replayingHistory { descriptionHistory.record(old) }
                        }
                        replayingHistory = false
                    }
                    .onChange(of: descriptionEditing) { _, editing in
                        if !editing { commitDescription() }
                    }
                    .onChange(of: scenePhase) { _, phase in
                        if phase != .active { commitDescription() }
                    }
                    .onDisappear { commitDescription() }
            }
        }
        .photosPicker(isPresented: $photosPickerOpen, selection: $photoSelection, matching: .images)
        .fileImporter(isPresented: $filePickerOpen, allowedContentTypes: [.image]) { result in
            if case .success(let url) = result {
                Task { await vm.saveCoverFromFile(url) }
            }
        }
        .onChange(of: photoSelection) { _, item in
            guard let item else { return }
            Task {
                if let data = try? await item.loadTransferable(type: Data.self) {
                    photoSelection = nil
                    await vm.saveCoverFromData(data)
                }
            }
        }
        .sheet(isPresented: $coverPickerOpen) {
            CoverPickerSheet(cover: vm.cover, onPhotos: { photosPickerOpen = true },
                             onFiles: { filePickerOpen = true }, onPick: { vm.saveCover($0) })
        }
        .sheet(isPresented: $emojiPickerOpen) {
            EmojiPickerSheet(selection: vm.icon, recents: recentEmojis,
                             onRemove: vm.icon == nil ? nil : { pickIcon(nil) }, onSelect: pickIcon)
        }
    }

    /// Return closes the keyboard: a description is one paragraph, and the
    /// bar's line-break button breaks a line, as in a leaf.
    private var descriptionEditor: some View {
        RichTextEditor(
            spans: vm.locked ? .constant(vm.descriptionSpans) : $descriptionDraft,
            isFocused: $descriptionEditing,
            placeholder: String(localized: "Add a description"),
            baseFont: .pinkhaPreferred(forTextStyle: .body),
            onReturn: { descriptionEditing = false },
            onUndo: { replay(descriptionHistory.undo(from: descriptionDraft)) },
            onRedo: { replay(descriptionHistory.redo(from: descriptionDraft)) },
            canUndoProvider: { descriptionHistory.canUndo },
            canRedoProvider: { descriptionHistory.canRedo },
            accentColor: UIColor(settings.accentColor)
        )
    }

    private func commitDescription() {
        guard descriptionTyped else { return }
        vm.commitDescriptionDraft(descriptionDraft)
        descriptionTyped = false
    }

    private func replay(_ spans: [InlineTextFfi]?) {
        guard let spans, spans != descriptionDraft else { return }
        replayingHistory = true
        descriptionDraft = spans
    }

    private var iconButton: some View {
        Button { emojiPickerOpen = true } label: {
            IconView(icon: vm.icon ?? "🗂️", size: 58, platesSymbol: vm.cover != nil)
                .frame(width: 76, height: 76)
                .contentShape(Rectangle())
        }
        .buttonStyle(.icon)
        .disabled(vm.locked)
    }

    private var changeCoverButton: some View {
        Button { coverPickerOpen = true } label: {
            Label(vm.cover == nil ? "Add cover" : "Change cover", systemImage: "photo")
        }
    }

    private var changeIconButton: some View {
        Button { emojiPickerOpen = true } label: {
            Label(vm.icon == nil ? "Add icon" : "Change icon", systemImage: "face.smiling")
        }
    }

    private func pickIcon(_ icon: String?) {
        vm.saveIcon(icon)
        if let icon { recentEmojis = saveRecentEmoji(icon) }
    }

    // ── Cover rendering ──────────────────────────────────────────────────────

    @ViewBuilder
    private func coverBanner(_ id: String) -> some View {
        if id.hasPrefix("http://") || id.hasPrefix("https://"),
           let url = URL(string: id) {
            AsyncImage(url: url) { phase in
                switch phase {
                case .success(let image):
                    image.resizable().scaledToFill().clipped()
                case .empty, .failure:
                    Color.secondary.opacity(0.1)
                @unknown default:
                    Color.secondary.opacity(0.1)
                }
            }
        } else if let preset = CoverPreset.named(id) {
            CoverGradient(preset)
        } else {
            // Local file in the covers directory (reuse the leaf
            // covers directory — they share storage).
            if let dir = try? LeafViewModel.coversDirectory(),
               let image = UIImage(contentsOfFile: dir.appendingPathComponent(id).path) {
                Image(uiImage: image).resizable().scaledToFill().clipped()
            } else {
                Color.secondary.opacity(0.1)
            }
        }
    }

}
