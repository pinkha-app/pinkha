import SwiftUI
import PinkhaFFI
import PinkhaCore

/// Chooses a passage of the ONT Bible to quote: a book, a unit, a run of
/// verses. Books and units come from the corpus itself (its table of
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
    @State private var first = 1
    @State private var last = 1

    private var book: VerseCatalogBookFfi? { books.first { $0.id == bookId } }
    private var unit: VerseCatalogUnitFfi? { book?.units.first { $0.id == unitId } }

    /// `bereshit/bereshit-1?v=1-3` — the form the ONT site reads.
    private var reference: String? {
        guard let bookId, let unitId else { return nil }
        return first == last ? "\(bookId)/\(unitId)?v=\(first)" : "\(bookId)/\(unitId)?v=\(first)-\(last)"
    }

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
                    first = 1
                    last = 1
                }
            }
        }
        if let unit {
            Section {
                Stepper(value: $first, in: 1...max(1, unit.verseCount)) {
                    LabeledContent("From verse", value: "\(first)")
                }
                .onChange(of: first) { _, new in if last < new { last = new } }
                Stepper(value: $last, in: first...max(first, unit.verseCount)) {
                    LabeledContent("To verse", value: "\(last)")
                }
            } footer: {
                Text("\(unit.verseCount) verses in \(unit.title).")
            }
        }
        if let failure {
            Section {
                Text(failure)
                    .font(.pinkha(.footnote))
                    .foregroundStyle(.red)
            }
        }
    }

    private func loadCatalog() async {
        let api = self.api
        let result = await Task.detached(priority: .userInitiated) { () -> Result<[VerseCatalogBookFfi], Error> in
            Result {
                try api.verseCatalog(cacheDir: try VerseCorpusCache.directory())
            }
        }.value
        loading = false
        switch result {
        case .success(let catalog):
            books = catalog
            bookId = catalog.first?.id
            unitId = catalog.first?.units.first?.id
        case .failure(let error):
            failure = error.localizedDescription
        }
    }

    private func insert() async {
        guard let reference else { return }
        inserting = true
        failure = nil
        let api = self.api
        // JSON across the actor hop: `BlockContentFfi` is not `Sendable`.
        let result = await Task.detached(priority: .userInitiated) { () -> Result<String, Error> in
            Result {
                try api.ontVerseBlock(reference: reference, cacheDir: try VerseCorpusCache.directory())
            }
        }.value
        inserting = false
        switch result {
        case .success(let json):
            guard let data = json.data(using: .utf8),
                  let content = try? JSONDecoder().decode(BlockContentFfi.self, from: data) else {
                failure = String(localized: "The passage could not be read.")
                return
            }
            onInsert(content)
            dismiss()
        case .failure(let error):
            failure = error.localizedDescription
        }
    }
}
