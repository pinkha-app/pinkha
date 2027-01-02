import SwiftUI
import PinkhaFFI
import PinkhaCore

/// Chooses a passage of the ONT Bible to quote: a book, a unit, a run of
/// verses, its text in view before it is inserted. Books and units come from the corpus itself (its table of
/// contents), never from a list written in the app — the ONT renames books.
struct VerseInsertionSheet: View {
    let api: PinkhaApi
    let onInsert: (BlockContentFfi) -> Void

    @Environment(\.dismiss) private var dismiss

    @State private var books: [VerseCatalogBookFfi] = []
    @State private var loading = true
    @State private var inserting = false
    @State private var failure: String?

    @State private var bookId: String?
    @State private var unitId: String?
    @State private var selection = VerseSelection()
    /// The chosen unit's whole text.
    @State private var unitText: VersePassageFfi?
    @State private var unitFailure: String?

    @Environment(AppSettings.self) private var settings
    @Environment(\.readerTheme) private var theme
    @Environment(\.readerTypography) private var typography
    @Environment(\.readerFontScale) private var fontScale

    private var book: VerseCatalogBookFfi? { books.first { $0.id == bookId } }
    private var unit: VerseCatalogUnitFfi? { book?.units.first { $0.id == unitId } }

    private var unitReference: String? {
        guard let bookId, let unitId else { return nil }
        return "\(bookId)/\(unitId)"
    }

    /// `bereshit/bereshit-1?v=1-3` — the form the ONT site reads.
    private var reference: String? { unitReference.map { "\($0)?v=\(selection.query)" } }

    var body: some View {
        NavigationStack {
            PinkhaForm {
                if loading {
                    ProgressView()
                        .frame(maxWidth: .infinity)
                } else if books.isEmpty {
                    ContentUnavailableView(
                        "La Bible ONT is unreachable",
                        systemImage: "wifi.slash",
                        description: Text(failure ?? String(localized: "Connect to the internet once to load the list of books."))
                    )
                } else {
                    passagePicker
                }
            }
            .tint(.primary)
            .navigationTitle("Quote La Bible ONT")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }.tint(.primary).macGlassButton()
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Insert") { Task { await insert() } }
                        .tint(.primary)
                        .disabled(reference == nil || inserting)
                }
            }
        }
        .task { await loadCatalog() }
        .task(id: unitReference) { await loadUnitText() }
        .pinkhaSoftScrollEdges()
    }

    @ViewBuilder
    private var passagePicker: some View {
        Section {
            Picker("Book", selection: $bookId) {
                ForEach(books) { book in
                    Text(book.french.map { "\(book.title) (\($0))" } ?? book.title)
                        .tag(Optional(book.id))
                }
            }
            .onChange(of: bookId) { _, _ in
                unitId = book?.units.first?.id
            }
            if let book {
                Picker("Unit", selection: $unitId) {
                    ForEach(book.units) { unit in
                        Text(unit.title).tag(Optional(unit.id))
                    }
                }
                .onChange(of: unitId) { _, _ in
                    selection = VerseSelection()
                }
            }
        }
        if let unit {
            Section {
                Stepper(value: Binding(get: { selection.first }, set: { selection.start(at: $0) }),
                        in: 1...max(1, unit.verseCount)) {
                    LabeledContent("From verse", value: "\(selection.first)")
                }
                Stepper(value: Binding(get: { selection.last }, set: { selection.end(at: $0) }),
                        in: 1...max(1, unit.verseCount)) {
                    LabeledContent("To verse", value: "\(selection.last)")
                }
            } footer: {
                Text("Touch a verse, then another: everything between them is quoted.")
            }
            unitVerses
        }
        if let failure {
            Section {
                Text(failure)
                    .font(.pinkha(.footnote))
                    .foregroundStyle(.red)
            }
        }
    }

    @ViewBuilder
    private var unitVerses: some View {
        Section {
            if let unitText {
                ForEach(unitText.verses, id: \.n) { verseRow($0) }
            } else if let unitFailure {
                Text(unitFailure)
                    .font(.pinkha(.footnote))
                    .foregroundStyle(.secondary)
            } else {
                ProgressView()
                    .frame(maxWidth: .infinity)
            }
        }
    }

    private var typesetter: VerseTypesetter {
        VerseTypesetter(
            bodyFont: typography.resolvedFont(
                theme: theme,
                size: UIFont.pinkhaPreferred(forTextStyle: .body).pointSize * fontScale),
            accent: settings.verseAccentColor,
            openGlosses: nil)
    }

    private func verseRow(_ verse: PassageVerseFfi) -> some View {
        let isChosen = selection.contains(verse.n)
        return Button {
            selection.touch(verse.n)
            Haptic.soft()
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: 12) {
                Image(systemName: isChosen ? "checkmark.circle.fill" : "circle")
                    .foregroundStyle(isChosen ? AnyShapeStyle(.primary) : AnyShapeStyle(.tertiary))
                    .accessibilityHidden(true)
                Text(typesetter.attributed(verse))
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("verse-\(verse.n)")
        .accessibilityAddTraits(isChosen ? .isSelected : [])
    }

    private func loadUnitText() async {
        unitText = nil
        unitFailure = nil
        guard let unitReference else { return }
        if UITestVerseSeed.isRequested {
            if case .verse(_, let passage) = UITestVerseSeed.passage { unitText = passage }
            return
        }
        let result = await fetchBlock(unitReference)
        guard !Task.isCancelled else { return }
        switch result {
        case .success(.verse(_, let passage?)): unitText = passage
        case .success: unitFailure = String(localized: "The passage could not be read.")
        case .failure(let error): unitFailure = message(for: error)
        }
    }

    private func fetchBlock(_ reference: String) async -> Result<BlockContentFfi, Error> {
        let api = self.api
        // JSON across the actor hop: `BlockContentFfi` is not `Sendable`.
        let json = await Task.detached(priority: .userInitiated) { () -> Result<String, Error> in
            Result {
                try api.ontVerseBlock(reference: reference, cacheDir: try VerseCorpusCache.directory())
            }
        }.value
        return json.flatMap { json in
            Result { try JSONDecoder().decode(BlockContentFfi.self, from: Data(json.utf8)) }
        }
    }

    private func message(for error: Error) -> String {
        (error as? PinkhaError)?.userMessage ?? error.localizedDescription
    }

    private func loadCatalog() async {
        // The sheet's task runs again each time the sheet reappears.
        guard books.isEmpty else { return }
        if UITestVerseSeed.isRequested {
            loading = false
            books = UITestVerseSeed.catalog
            bookId = books.first?.id
            unitId = books.first?.units.first?.id
            return
        }
        let api = self.api
        let result = await Task.detached(priority: .userInitiated) { () -> Result<[VerseCatalogBookFfi], Error> in
            Result {
                try api.verseCatalog(cacheDir: try VerseCorpusCache.directory())
            }
        }.value
        loading = false
        switch result {
        case .success(let catalog):
            failure = nil
            books = catalog
            bookId = catalog.first?.id
            unitId = catalog.first?.units.first?.id
        case .failure(let error):
            failure = message(for: error)
        }
    }

    private func insert() async {
        guard let reference else { return }
        inserting = true
        failure = nil
        let result = await fetchBlock(reference)
        inserting = false
        switch result {
        case .success(let content):
            onInsert(content)
            dismiss()
        case .failure(let error):
            failure = message(for: error)
        }
    }
}
