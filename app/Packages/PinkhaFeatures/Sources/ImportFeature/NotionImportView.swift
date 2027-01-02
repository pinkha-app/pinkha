import SwiftUI
import PinkhaFFI
import PinkhaCore
import PinkhaDesignSystem


// ── Import from Notion sheet ──────────────────────────────────────────────────
//
// Flow:
//   1. User taps "Connect with Notion" → OAuth (ASWebAuthenticationSession)
//      OR pastes a private integration token (`secret_xxx`) manually.
//   2. As soon as a token is in hand, we call `listNotionDatabases(token)`
//      which returns every DB the integration can see — no URL pasting needed.
//   3. User ticks one or more DBs. Optionally adds URLs manually for DBs not
//      yet shared with the integration via Notion's "Add connections" menu.
//   4. Tap Import → loop sequentially through the selection. Progress bar
//      shows current / total. The success screen aggregates the counts.
//   5. "Done" refreshes the home list.

public struct NotionImportView: View {
    public init(api: PinkhaApi?, onDone: @escaping () -> Void) {
        self.api = api
        self.onDone = onDone
    }
    public let api: PinkhaApi?
    public let onDone: () -> Void

    @State private var token = ""
    @State private var availableBooks: [NotionDatabaseSummaryFfi] = []
    @State private var availablePages: [NotionPageSummaryFfi] = []
    @State private var selectedIds: Set<String> = []
    @State private var selectedPageIds: Set<String> = []
    @State private var extraUrls: [String] = []
    @State private var databasesError: String? = nil
    @State private var pagesError: String? = nil
    @State private var isFetchingBooks = false
    @State private var isFetchingPages = false
    @State private var state: ImportState = .idle
    @State private var oauth = NotionOAuth2()
    /// How many of the selected items were imported before — set when the
    /// user presses Import and some were (PRO-235). Drives the « update or
    /// skip » question; `nil` when there is nothing to ask.
    @State private var alreadyImported: Int? = nil
    @Environment(\.dismiss) private var dismiss

    private func loadStoredToken() {
        if let stored = Keychain.load(KeychainKey.notionToken), !stored.isEmpty {
            token = stored
        }
    }

    enum ImportState {
        case idle
        /// `current` = number of books already done (0-indexed),
        /// `total` = total books to import in this run.
        case running(current: Int, total: Int)
        case done(aggregated: ImportTotals)
        case failed(String)
    }

    /// Aggregated counts across every book imported in one Import button
    /// press — the success screen shows the sum, not per-DB breakdowns.
    struct ImportTotals {
        var books: Int
        var leaves: Int
        var entries: Int
        var blocks: Int
        var skipped: Int

        mutating func add(_ result: ImportResultFfi) {
            books += 1
            leaves += Int(result.leaves)
            entries += Int(result.entries)
            blocks += Int(result.blocks)
            skipped += Int(result.skipped)
        }
    }

    private var isRunning: Bool {
        if case .running = state { return true }
        return false
    }

    public var body: some View {
        NavigationStack {
            content
                .overlay { importProgressOverlay }
                // Drives the alert's spring pop in/out — scoping the
                // animation to the state keeps the rest of the form from
                // animating along.
                .animation(.spring(response: 0.32, dampingFraction: 0.82), value: isRunning)
                .reimportQuestion(alreadyImported: $alreadyImported) { updateExisting in
                    runImport(updateExisting: updateExisting)
                }
                .navigationTitle("Import from Notion")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        if !isDone { Button("Cancel") { dismiss() }.tint(.primary).macGlassButton() }
                    }
                    ToolbarItem(placement: .confirmationAction) {
                        if isDone {
                            Button("Done") { onDone(); dismiss() }.tint(.primary).macGlassButton().fontWeight(.semibold)
                        } else {
                            importButton.tint(.primary).macGlassButton()
                        }
                    }
                }
                // When OAuth2 delivers a token, pre-fill the manual field and
                // persist immediately to the Keychain so a sheet dismiss/reopen
                // keeps the token. Also kicks off the auto-fetch via the token
                // onChange below.
                .onChange(of: oauth.token) { _, newToken in
                    if let newToken {
                        token = newToken
                        Keychain.save(newToken, for: KeychainKey.notionToken)
                    }
                }
                // Auto-fetch the book list whenever the token changes —
                // covers both manual paste (debounce-style: every keystroke
                // would be wasteful, but tokens are pasted at once in practice)
                // and OAuth completion. The fetch self-cancels if the token is
                // blank.
                .onChange(of: token) { _, newToken in
                    fetchBooks(token: newToken)
                }
                .onAppear {
                    loadStoredToken()
                    if !token.isEmpty { fetchBooks(token: token) }
                }
        }
        .presentationDetents([.large])
        .pinkhaSoftScrollEdges()
    }

    // ── Content ───────────────────────────────────────────────────────────────

    @ViewBuilder
    private var content: some View {
        if isDone { successView } else { formView }
    }

    // ── Form ──────────────────────────────────────────────────────────────────

    private var formView: some View {
        PinkhaForm {
            connectSection
            tokenSection
            if !token.isEmpty {
                pickerSection
                pagesPickerSection
                manualUrlsSection
            }
            statusSection
        }
        .tint(.primary)
        .scrollDismissesKeyboard(.interactively)
    }

    /// OAuth2 sign-in. Only shown when a public-integration client ID is
    /// configured at build time (otherwise OAuth isn't usable).
    @ViewBuilder
    private var connectSection: some View {
        if !NotionOAuth2.clientId.isEmpty {
            Section {
                Button {
                    // `Task { … }` inside a SwiftUI Button gets cancelled
                    // when the View re-renders (e.g. when oauth.isLoading
                    // flips). `Task.detached` runs free of any View lifecycle.
                    Task.detached { await oauth.authorize() }
                } label: {
                    HStack {
                        if oauth.isLoading {
                            ProgressView().scaleEffect(0.8)
                        } else {
                            Image(systemName: "arrow.triangle.2.circlepath")
                        }
                        Text("Connect with Notion").fontWeight(.medium)
                    }
                    .frame(maxWidth: .infinity)
                }
                .disabled(oauth.isLoading)
            } footer: {
                if let err = oauth.error {
                    Text(err).foregroundStyle(.red)
                } else {
                    Text("Sign in to import any book you've granted access to.")
                }
            }
        }
    }

    private var tokenSection: some View {
        Section {
            SecureField("secret_xxx…", text: $token)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
        } header: {
            Text("API Token")
        } footer: {
            Text("Or paste a private integration token from notion.so/my-integrations.")
        }
    }

    /// Multi-select picker showing every DB the token can see. Auto-populated
    /// after a valid token, with a spinner while we're fetching and an inline
    /// error if Notion rejects the call.
    @ViewBuilder
    private var pickerSection: some View {
        Section {
            if isFetchingBooks {
                HStack(spacing: 12) {
                    ProgressView().scaleEffect(0.8)
                    Text("Loading your books…")
                        .foregroundStyle(.secondary)
                }
            } else if let err = databasesError {
                Text(err)
                    .font(.pinkha(.footnote))
                    .foregroundStyle(.red)
            } else if availableBooks.isEmpty {
                Text("No book visible. In Notion, open a book → ⋯ → Connect to → \(integrationName).")
                    .font(.pinkha(.footnote))
                    .foregroundStyle(.secondary)
            } else {
                ForEach(availableBooks, id: \.id) { db in
                    BookPickerRow(
                        db: db,
                        isSelected: selectedIds.contains(db.id),
                        onTap: {
                            if selectedIds.contains(db.id) { selectedIds.remove(db.id) }
                            else { selectedIds.insert(db.id) }
                        }
                    )
                }
            }
        } header: {
            HStack {
                Text("Pick books")
                Spacer()
                if !selectedIds.isEmpty {
                    Text("\(selectedIds.count) selected")
                        .font(.pinkha(.caption))
                        .foregroundStyle(.secondary)
                        .textCase(nil)
                }
            }
        }
    }

    /// Standalone-page picker. Same shape as the database picker but
    /// pulls non-database pages — useful when the user has a "Project
    /// notes" hub or a one-off page they want to migrate without
    /// wrapping it in a database first. Pages with a database parent
    /// are filtered out upstream (they belong to the DB import path).
    @ViewBuilder
    private var pagesPickerSection: some View {
        Section {
            if isFetchingPages {
                HStack(spacing: 12) {
                    ProgressView().scaleEffect(0.8)
                    Text("Loading your pages…")
                        .foregroundStyle(.secondary)
                }
            } else if let err = pagesError {
                Text(err)
                    .font(.pinkha(.footnote))
                    .foregroundStyle(.red)
            } else if availablePages.isEmpty {
                Text("No standalone page visible. Share a page with \(integrationName) from its ⋯ menu in Notion.")
                    .font(.pinkha(.footnote))
                    .foregroundStyle(.secondary)
            } else {
                ForEach(availablePages, id: \.id) { page in
                    PagePickerRow(
                        page: page,
                        isSelected: selectedPageIds.contains(page.id),
                        onTap: {
                            if selectedPageIds.contains(page.id) { selectedPageIds.remove(page.id) }
                            else { selectedPageIds.insert(page.id) }
                        }
                    )
                }
            }
        } header: {
            HStack {
                Text("Pick pages")
                Spacer()
                if !selectedPageIds.isEmpty {
                    Text("\(selectedPageIds.count) selected")
                        .font(.pinkha(.caption))
                        .foregroundStyle(.secondary)
                        .textCase(nil)
                }
            }
        }
    }

    /// Fallback for books the integration hasn't been granted access to
    /// yet — the user can paste their URL and import them in the same run.
    @ViewBuilder
    private var manualUrlsSection: some View {
        Section {
            ForEach(Array(extraUrls.enumerated()), id: \.offset) { index, _ in
                HStack {
                    TextField("https://www.notion.so/…", text: $extraUrls[index])
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                    Button {
                        extraUrls.remove(at: index)
                    } label: {
                        Image(systemName: "minus.circle.fill")
                            .foregroundStyle(.red)
                    }
                    .buttonStyle(.pinkhaPress)
                }
            }
            Button {
                extraUrls.append("")
            } label: {
                Label("Add book URL", systemImage: "plus")
            }
        } header: {
            Text("Or paste URLs manually")
        } footer: {
            Text("Useful for books not yet shared with this integration.")
        }
    }

    /// Inline error feedback. Progress lives in `importProgressOverlay`
    /// — a centered modal card, not a row buried at the bottom of the
    /// form where the user may never scroll.
    @ViewBuilder
    private var statusSection: some View {
        if case .failed(let msg) = state {
            Section {
                Text(msg).foregroundStyle(.red).font(.pinkha(.footnote))
            }
        }
    }

    /// Modal progress card shown while the import runs. Visual is owned
    /// by [`SystemAlertCard`] — a reusable iOS-26-indistinguishable card
    /// derived from `UIAlertControllerVisualStyle`. Cancellation flips a
    /// Rust-side flag; the import loop rolls back everything the current
    /// book import created before returning. Books that finished
    /// importing before the cancel stay.
    @ViewBuilder
    private var importProgressOverlay: some View {
        if case .running(let current, let total) = state {
            ZStack {
                Color.black.opacity(0.2)
                    .ignoresSafeArea()
                SystemAlertCard(
                    title: "Importing from Notion",
                    message: "Item \(current + 1) of \(total)",
                    showsProgress: true,
                    actions: [
                        .destructive("Cancel import") { api?.cancelImport() },
                    ]
                )
                .transition(.scale(scale: 1.15).combined(with: .opacity))
            }
            .transition(.opacity)
        }
    }

    @ViewBuilder
    private var importButton: some View {
        if case .running = state {
            ProgressView().scaleEffect(0.8)
        } else {
            Button(importButtonLabel) { startImport() }
                .fontWeight(.semibold)
                .disabled(!canImport)
        }
    }

    /// Total = picked books + picked pages + non-empty extra URLs.
    /// Drives the button label so the user sees "Import 3 items"
    /// instead of just "Import".
    private var totalToImport: Int {
        let urls = extraUrls.map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        return selectedIds.count + selectedPageIds.count + urls.count
    }

    private var importButtonLabel: String {
        switch totalToImport {
        case 0, 1: return "Import"
        case let n: return "Import \(n) items"
        }
    }

    private var canImport: Bool {
        !token.trimmingCharacters(in: .whitespaces).isEmpty
            && totalToImport > 0
            && api != nil
    }

    /// Display name of the integration — used in the "share with X" hint.
    /// Falls back to "this integration" when we don't have a name to show.
    private var integrationName: String {
        let configured = Bundle.main.object(forInfoDictionaryKey: "NOTION_INTEGRATION_NAME") as? String
        if let name = configured, !name.isEmpty { return name }
        return "this integration"
    }

    // ── Success ───────────────────────────────────────────────────────────────

    @ViewBuilder
    private var successView: some View {
        VStack(spacing: 24) {
            Spacer()
            Image(systemName: "checkmark.circle.fill")
                .font(.system(size: 64))
                .foregroundStyle(.green)
            if case .done(let totals) = state {
                VStack(spacing: 8) {
                    Text("Import complete!")
                        .font(.pinkha(.title3).weight(.semibold))
                    Text(successSummary(totals))
                        .font(.pinkha(.subheadline))
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                        .padding(.horizontal)
                }
            }
            Spacer()
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func successSummary(_ t: ImportTotals) -> String {
        let dbWord = t.books == 1 ? "book" : "books"
        let docWord = t.leaves == 1 ? "leaf" : "leaves"
        return "\(t.books) \(dbWord), \(t.leaves) \(docWord) imported."
    }

    // ── Fetch books ───────────────────────────────────────────────────────

    private var isDone: Bool { if case .done = state { return true }; return false }

    private func fetchBooks(token rawToken: String) {
        let cleaned = rawToken.trimmingCharacters(in: .whitespaces)
        guard !cleaned.isEmpty, let api else {
            availableBooks = []
            availablePages = []
            selectedIds = []
            selectedPageIds = []
            databasesError = nil
            pagesError = nil
            return
        }
        fetchPages(token: cleaned, api: api)
        isFetchingBooks = true
        databasesError = nil
        Task.detached(priority: .userInitiated) {
            do {
                // Legacy picker only — 1 Notion API call, near-
                // instant. The v2025 path (extra data_source +
                // pages + per-page block walks) is left in the
                // codebase but unused on this surface : it pushed
                // the load time from ~150ms to 5-10s on real
                // accounts. Re-enable selectively if a future user
                // explicitly opts into deeper discovery.
                let dbs = try api.listNotionDatabases(token: cleaned)
                await MainActor.run {
                    availableBooks = dbs
                    isFetchingBooks = false
                    // Drop selections that no longer exist (e.g. token
                    // changed to a different account).
                    let validIds = Set(dbs.map(\.id))
                    selectedIds = selectedIds.intersection(validIds)
                }
            } catch let err as PinkhaError {
                let message = err.userMessage
                await MainActor.run {
                    availableBooks = []
                    databasesError = message
                    isFetchingBooks = false
                }
            } catch {
                let message = error.localizedDescription
                await MainActor.run {
                    availableBooks = []
                    databasesError = message
                    isFetchingBooks = false
                }
            }
        }
    }

    /// Loads the standalone-page list. Runs in parallel with the
    /// database fetch — each picker manages its own spinner so the
    /// slower one doesn't gate the faster.
    private func fetchPages(token cleaned: String, api: PinkhaApi) {
        isFetchingPages = true
        pagesError = nil
        Task.detached(priority: .userInitiated) {
            do {
                let pages = try api.listNotionPages(token: cleaned)
                await MainActor.run {
                    availablePages = pages
                    isFetchingPages = false
                    let validIds = Set(pages.map(\.id))
                    selectedPageIds = selectedPageIds.intersection(validIds)
                }
            } catch let err as PinkhaError {
                let message = err.userMessage
                await MainActor.run {
                    availablePages = []
                    pagesError = message
                    isFetchingPages = false
                }
            } catch {
                let message = error.localizedDescription
                await MainActor.run {
                    availablePages = []
                    pagesError = message
                    isFetchingPages = false
                }
            }
        }
    }

    // ── Import ────────────────────────────────────────────────────────────────

    /// Everything the user picked, in import order.
    private var targets: [NotionImportTarget] {
        NotionImportTarget.list(
            databases: Array(selectedIds),
            manualUrls: extraUrls,
            pages: Array(selectedPageIds))
    }

    /// The Import button. Asks the library first whether some of the
    /// selection was imported before — a local lookup, no network — and only
    /// then asks the user (PRO-235). Nothing imported before: straight in.
    private func startImport() {
        guard let api else { return }
        let ids = targets.map(\.id)
        let found = (try? api.notionAlreadyImported(ids: ids)) ?? []
        if found.isEmpty {
            runImport(updateExisting: true)
        } else {
            alreadyImported = found.count
        }
    }

    private func runImport(updateExisting: Bool) {
        guard let api else { return }
        let t = token.trimmingCharacters(in: .whitespaces)
        let targets = self.targets
        let total = targets.count
        guard total > 0 else { return }

        state = .running(current: 0, total: total)
        let coversDir = try? CoverImageStorage.directory().path

        Task.detached(priority: .userInitiated) {
            var totals = ImportTotals(books: 0, leaves: 0, entries: 0, blocks: 0, skipped: 0)
            for (index, target) in targets.enumerated() {
                await MainActor.run {
                    state = .running(current: index, total: total)
                }
                do {
                    let result: ImportResultFfi
                    switch target {
                    case .database(let id):
                        result = try api.importFromNotion(
                            token: t,
                            bookId: id,
                            coversDir: coversDir,
                            updateExisting: updateExisting
                        )
                    case .page(let id):
                        result = try api.importNotionPage(
                            token: t,
                            pageId: id,
                            coversDir: coversDir,
                            updateExisting: updateExisting
                        )
                    }
                    totals.add(result)
                } catch let err as PinkhaError {
                    // Cancellation is a user action, not a failure — show a
                    // calm confirmation instead of the raw error message.
                    if case .InvalidOperation(let detail) = err, detail == "import cancelled" {
                        await MainActor.run {
                            state = .failed(String(
                                localized: "Import cancelled — pages from the interrupted book were removed."))
                        }
                        return
                    }
                    let message = err.userMessage
                    await MainActor.run { state = .failed(message) }
                    return
                } catch {
                    let message = error.localizedDescription
                    await MainActor.run { state = .failed(message) }
                    return
                }
            }
            // All imports succeeded — persist the token for future runs.
            Keychain.save(t, for: KeychainKey.notionToken)
            // Surface the Rust-side debug log in Files.app for inspection.
            //
            // DEBUG ONLY. That log carries verbatim note titles and
            // paragraph text, and Documents/ is user-visible (Info.plist
            // sets `UIFileSharingEnabled`) as well as included in device
            // backups. Shipping it would put note content somewhere the
            // Files app, iTunes backups and support-bound sysdiagnose
            // bundles can all reach. The Rust writer is gated the same way
            // (`extractors::notion::diagnostics`), so in release there is
            // nothing to copy — this guard is the second line of defence.
            #if DEBUG
            if let coversDir {
                let src = URL(fileURLWithPath: coversDir).appendingPathComponent("notion-debug.log")
                if let docs = try? FileManager.default.url(for: .documentDirectory,
                                                            in: .userDomainMask,
                                                            appropriateFor: nil,
                                                            create: true) {
                    let dst = docs.appendingPathComponent("notion-debug.log")
                    try? FileManager.default.removeItem(at: dst)
                    try? FileManager.default.copyItem(at: src, to: dst)
                }
            }
            #endif
            // Copy before hopping to the main actor — capturing the mutable
            // `totals` var in concurrently-executing code is an error in
            // Swift 6 language mode.
            let aggregated = totals
            await MainActor.run { state = .done(aggregated: aggregated) }
        }
    }
}

// ── Targets and the re-import question (PRO-235) ─────────────────────────────

/// One thing to import: a database (picked, or pasted as a URL) or a page
/// picked on its own. Databases go through `importFromNotion`, pages through
/// `importNotionPage`; one queue so the progress card counts every step.
public enum NotionImportTarget: Equatable, Sendable {
    case database(id: String)
    case page(id: String)

    public var id: String {
        switch self {
        case .database(let id), .page(let id): return id
        }
    }

    /// The picked databases, then the pasted URLs (trimmed, blanks dropped),
    /// then the picked pages.
    public static func list(
        databases: [String], manualUrls: [String], pages: [String]
    ) -> [NotionImportTarget] {
        let urls = manualUrls
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }
        return (databases + urls).map(NotionImportTarget.database)
            + pages.map(NotionImportTarget.page)
    }
}

extension View {
    /// « N items were already imported: update them from Notion, or skip
    /// them? » — asked before importing, never during (author's decision,
    /// 2026-12-09). `onChoice(true)` refreshes them, `onChoice(false)` brings
    /// only what is new; Cancel imports nothing.
    func reimportQuestion(
        alreadyImported: Binding<Int?>,
        onChoice: @escaping (Bool) -> Void
    ) -> some View {
        confirmationDialog(
            "Already imported",
            isPresented: Binding(
                get: { alreadyImported.wrappedValue != nil },
                set: { if !$0 { alreadyImported.wrappedValue = nil } }
            ),
            titleVisibility: .visible,
            presenting: alreadyImported.wrappedValue
        ) { _ in
            Button("Update from Notion") { onChoice(true) }
            Button("Skip them") { onChoice(false) }
            Button("Cancel", role: .cancel) {}
        } message: { count in
            Text("Part of your selection was imported before (^[\(count) item](inflect: true)). Update it with its Notion content, or import only what is new? Shelf, pin and order are kept either way.")
        }
    }
}

// ── Picker row ────────────────────────────────────────────────────────────────

/// Single row in the book picker. Shows emoji icon (or generic glyph),
/// title, and a checkmark when selected.
private struct BookPickerRow: View {
    @Environment(AppSettings.self) private var settings
    let db: NotionDatabaseSummaryFfi
    let isSelected: Bool
    let onTap: () -> Void

    public var body: some View {
        Button(action: onTap) {
            HStack(spacing: 12) {
                // Icon: emoji if Notion gave one, generic book glyph
                // otherwise. Image icons aren't surfaced yet — the picker
                // never falls into them.
                if let emoji = db.iconEmoji, !emoji.isEmpty {
                    Text(emoji).font(.pinkha(.title3))
                } else {
                    Image(systemName: "tablecells")
                        .foregroundStyle(.secondary)
                }
                Text(displayTitle)
                    .lineLimit(1)
                Spacer()
                Image(systemName: isSelected ? "checkmark.circle.fill" : "circle")
                    .foregroundStyle(isSelected ? settings.accentColor : Color.secondary)
                    .imageScale(.large)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.pinkhaRowPress)
    }

    private var displayTitle: String {
        let trimmed = db.title.trimmingCharacters(in: .whitespaces)
        return trimmed.isEmpty ? "Untitled" : trimmed
    }
}

/// Single row in the standalone-page picker. Same shape as
/// [`BookPickerRow`] but defaults to a document glyph instead of the
/// `tablecells` book icon. Kept as a sibling type so the two rows can
/// drift apart without needing a generic protocol.
private struct PagePickerRow: View {
    @Environment(AppSettings.self) private var settings
    let page: NotionPageSummaryFfi
    let isSelected: Bool
    let onTap: () -> Void

    var body: some View {
        Button(action: onTap) {
            HStack(spacing: 12) {
                if let emoji = page.iconEmoji, !emoji.isEmpty {
                    Text(emoji).font(.pinkha(.title3))
                } else {
                    Image(systemName: "doc.text")
                        .foregroundStyle(.secondary)
                }
                Text(displayTitle)
                    .lineLimit(1)
                Spacer()
                Image(systemName: isSelected ? "checkmark.circle.fill" : "circle")
                    .foregroundStyle(isSelected ? settings.accentColor : Color.secondary)
                    .imageScale(.large)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.pinkhaRowPress)
    }

    private var displayTitle: String {
        let trimmed = page.title.trimmingCharacters(in: .whitespaces)
        return trimmed.isEmpty ? "Untitled" : trimmed
    }
}
