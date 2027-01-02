import SwiftUI
import PinkhaFFI
import PinkhaCore
import PinkhaDesignSystem

// ── Bind an existing leaf to a book ───────────────────────────────────────
//
// A leaf is in one book. The sheet says which one holds it now, and picking
// another moves the leaf there: what follows it is filled in, what the new
// book has no column for is named before anything happens. The row's title and
// dates are the leaf's own, set by Rust.

public struct BindLeafToBookSheet: View {
    /// UUID of the leaf to file as a row.
    public let leafId: String

    public init(leafId: String) {
        self.leafId = leafId
    }

    @Environment(PinkhaStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @Environment(BriefMessages.self) private var messages: BriefMessages?

    /// The books the leaf is a row of: one at most, but for older data.
    @State private var currentBooks: [BookMetaFfi] = []
    @State private var pickedBookId: String? = nil
    @State private var picked: PickedBook? = nil
    @State private var propertyValues: [String: PropertyValueFfi] = [:]
    @State private var saving: Bool = false
    @State private var confirmingLoss: Bool = false
    @State private var errorMessage: String? = nil

    /// The picked book, once read, and what binding the leaf to it would do.
    private struct PickedBook {
        let book: BookFfi
        let preview: LeafBindingPreview

        /// Off the main actor: a book can hold hundreds of rows.
        @concurrent
        nonisolated static func read(
            bookId: String, leafId: String, api: PinkhaApi
        ) async throws -> sending PickedBook {
            PickedBook(
                book: try api.getBook(id: bookId),
                preview: try api.previewBinding(bookId: bookId, leafId: leafId))
        }
    }

    private var isMove: Bool { !currentBooks.isEmpty }
    private var leftBehind: [LeafBindingPreview.LeftBehind] { picked?.preview.leftBehind ?? [] }

    public var body: some View {
        NavigationStack {
            PinkhaForm {
                if isMove { currentBookSection }
                pickerSection
                if pickedBookId != nil, picked == nil {
                    Section {
                        ProgressView().frame(maxWidth: .infinity)
                    }
                } else if let picked {
                    if !leftBehind.isEmpty { leftBehindSection }
                    propertiesSection(of: picked.book)
                }
            }
            .tint(.primary)
            .scrollDismissesKeyboard(.interactively)
            .navigationTitle(isMove ? "Move to another book" : "Add to book")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(action: { dismiss() }) {
                        Image(systemName: "xmark")
                    }
                        .macGlassButton()
                    .tint(.primary)
                    .accessibilityLabel("Cancel")
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(action: confirm) {
                        if saving {
                            ProgressView().controlSize(.small)
                        } else {
                            Image(systemName: "checkmark")
                        }
                    }
                        .tint(.primary).macGlassButton()
                    .accessibilityLabel(isMove ? "Move" : "Save")
                    .accessibilityIdentifier("bind-confirm")
                    .disabled(picked == nil || saving)
                }
            }
            .alert("Move without these values?", isPresented: $confirmingLoss) {
                Button("Move", role: .destructive, action: commit)
                Button("Cancel", role: .cancel) {}
            } message: {
                Text(verbatim: leftBehind.map(\.line).joined(separator: "\n"))
            }
            .alert("Couldn't add to the book",
                   isPresented: Binding(
                    get: { errorMessage != nil },
                    set: { if !$0 { errorMessage = nil } })) {
                Button("OK") { errorMessage = nil }
            } message: { Text(errorMessage ?? "") }
        }
        .pinkhaSoftScrollEdges()
        .task { currentBooks = (try? store.api?.booksOfLeaf(leafId: leafId)) ?? [] }
        .task(id: pickedBookId) { await readPickedBook() }
    }

    // ── Sections ──────────────────────────────────────────────────────────

    private var currentBookSection: some View {
        Section("Current book") {
            ForEach(currentBooks, id: \.id) { book in
                Label {
                    Self.name(of: book)
                } icon: {
                    Image(systemName: "book.closed")
                }
                .foregroundStyle(.primary)
                .accessibilityIdentifier("bind-current-book")
            }
        }
    }

    private var pickerSection: some View {
        Section {
            Picker(isMove ? "Move to" : "Book", selection: $pickedBookId) {
                Text("Choose…").tag(String?.none)
                ForEach(otherBooks, id: \.id) { book in
                    Self.name(of: book).tag(Optional(book.id))
                }
            }
            .tint(.primary)
            .accessibilityIdentifier("bind-book-picker")
            .onChange(of: pickedBookId) { _, _ in
                Haptic.tap()
                picked = nil
                propertyValues = [:]
            }
        } footer: {
            if isMove {
                Text("A leaf is in one book at a time: choosing another book moves it there.")
                    .foregroundStyle(.primary)
            } else {
                Text("The leaf becomes a row of the picked book. Its title fills the Title column automatically.")
            }
        }
    }

    private var leftBehindSection: some View {
        Section {
            ForEach(leftBehind, id: \.column) { cell in
                LabeledContent {
                    Text(verbatim: cell.shownValue).foregroundStyle(.primary)
                } label: {
                    Text(verbatim: cell.column)
                }
            }
        } header: {
            Label("Values that will not follow", systemImage: "exclamationmark.triangle")
                .foregroundStyle(.primary)
        } footer: {
            Text("The new book has no column for them. They come back if the leaf returns to its current book.")
                .foregroundStyle(.primary)
        }
        .accessibilityIdentifier("bind-left-behind")
    }

    @ViewBuilder
    private func propertiesSection(of book: BookFfi) -> some View {
        let properties = editableProperties(of: book)
        if !properties.isEmpty {
            Section("Properties") {
                ForEach(properties) { prop in
                    PropertyInputRow(
                        property: prop,
                        value: Binding(
                            get: { propertyValues[prop.id] ?? .empty },
                            set: { propertyValues[prop.id] = $0 }
                        )
                    )
                }
            }
        }
    }

    // ── Data ──────────────────────────────────────────────────────────────

    private var otherBooks: [BookMetaFfi] {
        let current = Set(currentBooks.map(\.id))
        return store.books.filter { !current.contains($0.id) }
    }

    private static func name(of book: BookMetaFfi) -> Text {
        book.titlePlain.isEmpty ? Text("Untitled") : Text(verbatim: book.titlePlain)
    }

    /// Properties of the book we render in the inline editor — same logic
    /// as `CreateLeafSheet` : hide the system page-link column and
    /// the Title column (the leaf's title fills it automatically).
    private func editableProperties(of book: BookFfi) -> [PropertyFfi] {
        book.properties.filter { prop in
            if prop.name == "__pinkha_page__" { return false }
            if case .title = prop.propertyType { return false }
            return true
        }
    }

    private func readPickedBook() async {
        guard let bookId = pickedBookId, let api = store.api else { return }
        do {
            let read = try await PickedBook.read(bookId: bookId, leafId: leafId, api: api)
            guard pickedBookId == bookId else { return }
            picked = read
            propertyValues = read.preview.values
        } catch {
            guard pickedBookId == bookId else { return }
            pickedBookId = nil
            errorMessage = error.localizedDescription
        }
    }

    private func confirm() {
        if leftBehind.isEmpty { commit() } else { confirmingLoss = true }
    }

    private func commit() {
        guard let bookId = pickedBookId, let api = store.api else { return }
        saving = true
        defer { saving = false }
        do {
            let data = try JSONEncoder().encode(propertyValues)
            _ = try api.attachLeafToBook(
                bookId: bookId,
                leafId: leafId,
                valuesJson: String(decoding: data, as: UTF8.self))
            // The book left and the book joined both changed.
            store.load()
            Haptic.success()
            if let book = store.books.first(where: { $0.id == bookId }) {
                messages?.show(.added(to: book.titlePlain.isEmpty ? String(localized: "Untitled") : book.titlePlain))
            }
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

extension LeafBindingPreview.LeftBehind {
    /// A ticked box has no text of its own.
    var shownValue: String {
        if case .checkbox(true) = value { return "✓" }
        return value.displayText
    }

    var line: String { "\(column): \(shownValue)" }
}
