import SwiftUI
import PinkhaFFI
import PinkhaCore

/// Chooses a passage of the ONT Bible to quote: a book, a unit, its
/// verses, their text in view before it is inserted. Books and units come from
/// the corpus itself (its table of contents), never from a list written in the
/// app — the ONT renames books.
struct VerseInsertionSheet: View {
    /// A passage already in the leaf.
    struct Quoted {
        let reference: String
        let passage: VersePassageFfi?
    }

    let api: PinkhaApi
    /// The passage to choose again; `nil` for a new one.
    var replacing: Quoted?
    let onInsert: (BlockContentFfi) -> Void

    @Environment(\.dismiss) private var dismiss

    @State private var books: [VerseCatalogBookFfi] = []
    @State private var loading = true
    @State private var inserting = false
    @State private var failure: String?

    @State private var bookId: String?
    @State private var unitId: String?
    @State private var selection = VerseSelection()
    /// The verses under the finger held on the list.
    @State private var sweep: VerseSweep?
    @State private var places = VersePlaces()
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

    /// `bereshit/bereshit-1?v=1-3,7` — the form the ONT site reads.
    private var reference: String? {
        guard let unitReference, !selection.isEmpty else { return nil }
        return "\(unitReference)?v=\(selection.query)"
    }

    var body: some View {
        NavigationStack {
            ScrollViewReader { scroll in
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
                .onChange(of: unitText) { _, text in
                    // The quoted verses may be far down their chapter.
                    if text != nil, replacing != nil, let first = selection.verses.min(), first > 1 {
                        scroll.scrollTo(first, anchor: .center)
                    }
                }
            }
            .gesture(HeldVerseSelection(onHold: hold))
            // Out of the list: what is chosen stays in view however far the
            // chapter is scrolled.
            .safeAreaInset(edge: .bottom) {
                if let unitText { chosenVerses(among: unitText.verses.map(\.n)) }
            }
            .tint(.primary)
            .navigationTitle(replacing == nil ? "Quote La Bible ONT" : "Change passage")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    cancelButton
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(replacing == nil ? "Insert" : "Replace") { Task { await insert() } }
                        .tint(.primary)
                        .disabled(reference == nil || inserting)
                }
            }
        }
        .task { await loadCatalog() }
        .task(id: unitReference) { await loadUnitText() }
        .pinkhaSoftScrollEdges()
        // The text being chosen is what the sheet is for.
        .pinkhaMacPageSheet()
    }

    @ViewBuilder
    private var cancelButton: some View {
        if Platform.isMac {
            // A word is cut short in a sheet this narrow.
            Button { dismiss() } label: { Image(systemName: "xmark") }
                .macGlassButton()
                .accessibilityLabel("Cancel")
        } else {
            Button("Cancel") { dismiss() }.tint(.primary)
        }
    }

    private func choose(book id: String?) {
        bookId = id
        choose(unit: book?.units.first?.id)
    }

    private func choose(unit id: String?) {
        unitId = id
        selection = VerseSelection()
    }

    /// Opens on the passage to replace, or on the first unit of the corpus.
    private func show(_ catalog: [VerseCatalogBookFfi]) {
        books = catalog
        for book in catalog {
            for unit in book.units where replacing?.reference.split(separator: "?").first == "\(book.id)/\(unit.id)" {
                (bookId, unitId) = (book.id, unit.id)
                selection = VerseSelection(of: replacing?.passage)
                return
            }
        }
        choose(book: catalog.first?.id)
    }

    @ViewBuilder
    private var passagePicker: some View {
        Section {
            Picker(selection: Binding(get: { bookId }, set: { choose(book: $0) })) {
                ForEach(books) { book in
                    Text(book.french.map { "\(book.title) (\($0))" } ?? book.title)
                        .tag(Optional(book.id))
                }
            } label: {
                Text("Book").fixedSize()
            }
            if let book {
                Picker(selection: Binding(get: { unitId }, set: { choose(unit: $0) })) {
                    ForEach(book.units) { unit in
                        Text(unit.title).tag(Optional(unit.id))
                    }
                } label: {
                    Text("Unit").fixedSize()
                }
            }
        }
        if unit != nil {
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

    private func hold(_ phase: HeldVerseSelection.Phase, at point: CGPoint) {
        guard phase != .ended else {
            sweep = nil
            return
        }
        guard let verse = places.verse(at: point) else { return }
        if phase == .began { sweep = VerseSweep(from: verse, in: selection) }
        guard let swept = sweep?.selection(upTo: verse), swept != selection else { return }
        selection = swept
        Haptic.soft()
    }

    private func chosenVerses(among all: [Int]) -> some View {
        HStack(spacing: 16) {
            Group {
                if selection.isEmpty {
                    Text("Touch the verses to quote")
                        .foregroundStyle(.secondary)
                } else {
                    Text("Verses \(selection.label)")
                        .fontWeight(.semibold)
                }
            }
            .lineLimit(3)
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityIdentifier("chosen-verses")
            Button(selection.isEmpty ? "Select all" : "Clear selection") {
                if selection.isEmpty { selection.take(all: all) } else { selection.clear() }
                Haptic.soft()
            }
            .fixedSize()
        }
        .font(.pinkha(.body))
        .padding(.horizontal, 20)
        .padding(.vertical, 14)
        // Opaque, and not glass: the verses going by behind it would be read
        // through the numbers.
        .background(Color.groupedRow, in: .rect(cornerRadius: 26))
        .overlay { RoundedRectangle(cornerRadius: 26).strokeBorder(.tertiary) }
        .shadow(color: .black.opacity(0.25), radius: 12, y: 2)
        .padding(.horizontal, 16)
        .padding(.bottom, 8)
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
        return HStack(alignment: .firstTextBaseline, spacing: 12) {
            Image(systemName: isChosen ? "checkmark.circle.fill" : "circle")
                .foregroundStyle(isChosen ? AnyShapeStyle(.primary) : AnyShapeStyle(.tertiary))
                .accessibilityHidden(true)
            Text(typesetter.attributed(verse))
                .multilineTextAlignment(.leading)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .contentShape(.rect)
        .background(VerseMarker(verse: verse.n, places: places))
        // Not a `Button`: it takes the finger as soon as it lands, and the
        // held finger would never get it.
        .onTapGesture {
            selection.toggle(verse.n)
            Haptic.soft()
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("verse-\(verse.n)")
        .accessibilityAddTraits(isChosen ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { selection.toggle(verse.n) }
    }

    private func loadUnitText() async {
        unitText = nil
        unitFailure = nil
        guard let unitReference else { return }
        if UITestVerseSeed.isRequested {
            unitText = UITestVerseSeed.unit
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
            show(UITestVerseSeed.catalog)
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
            show(catalog)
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
