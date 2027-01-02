import SwiftUI
import UniformTypeIdentifiers
import PinkhaFFI
import PinkhaCore

// ── Import from Bear sheet ─────────────────────────────────────────────────────
//
// Bear stores notes in a SQLite database inside its app group container:
//   ~/Library/Group Containers/9K33E3U3T4.net.shinyfrog.bear/Application Data/database.sqlite
//
// Flow:
//   1. User taps "Choose Bear book" → file picker opens
//   2. User selects database.sqlite — on the Mac, the folder that holds it
//   3. Tap "Import" → Rust extractor reads the SQLite and creates Pinkha leaves
//   4. Success screen shows leaf count; "Done" refreshes the list.

public struct BearImportView: View {
    public init(api: PinkhaApi?, onDone: @escaping () -> Void) {
        self.api = api
        self.onDone = onDone
    }
    public let api: PinkhaApi?
    public let onDone: () -> Void

    /// What the panel handed over: the database file, or its folder on the Mac.
    @State private var picked: URL?
    @State private var showingFilePicker = false
    @State private var importState: ImportState = .idle
    @Environment(\.dismiss) private var dismiss

    enum ImportState {
        case idle
        case running
        case done(ImportResultFfi)
        case failed(String)
    }

    public var body: some View {
        NavigationStack {
            content
                .navigationTitle("Import from Bear")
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
                .fileImporter(
                    isPresented: $showingFilePicker,
                    allowedContentTypes: Self.pickableTypes,
                    allowsMultipleSelection: false
                ) { result in
                    if case .success(let urls) = result, let url = urls.first {
                        pick(url)
                    }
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
            Section {
                Button {
                    showingFilePicker = true
                } label: {
                    HStack {
                        Image(systemName: "folder")
                            .foregroundStyle(.tint)
                        if let picked {
                            Text(picked.lastPathComponent)
                                .foregroundStyle(.primary)
                        } else {
                            Text(Self.pickerPrompt)
                                .foregroundStyle(.secondary)
                        }
                        Spacer()
                        if picked != nil {
                            Image(systemName: "checkmark")
                                .foregroundStyle(.green)
                                .font(.pinkha(.footnote).weight(.semibold))
                        }
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.pinkhaRowPress)
            } header: {
                Text("Bear Book")
            } footer: {
                Text(Self.pickerHint)
                    .font(.pinkha(.caption2))
                    .textSelection(.enabled)
            }

            if case .running = importState {
                Section {
                    HStack(spacing: 12) {
                        ProgressView()
                        Text("Importing leaves…").foregroundStyle(.secondary)
                    }
                }
            }

            if case .failed(let msg) = importState {
                Section {
                    Text(msg).foregroundStyle(.red).font(.pinkha(.footnote))
                }
            }
        }
        .tint(.primary)
        .scrollDismissesKeyboard(.interactively)
    }

    @ViewBuilder
    private var importButton: some View {
        if case .running = importState {
            ProgressView().scaleEffect(0.8)
        } else {
            Button("Import") { runImport() }
                .fontWeight(.semibold)
                .disabled(!canImport)
        }
    }

    private var canImport: Bool { picked != nil && api != nil }

    // ── What is picked ────────────────────────────────────────────────────────

    #if targetEnvironment(macCatalyst)
    private static let pickableTypes: [UTType] = [.folder]
    private static let pickerPrompt: LocalizedStringKey = "Choose Bear’s “Application Data” folder…"
    private static let pickerHint: LocalizedStringKey = "In the panel, press ⇧⌘G and paste:\n~/Library/Group Containers/9K33E3U3T4.net.shinyfrog.bear/Application Data"

    private static func databaseURL(from picked: URL) -> URL? { BearDatabase.url(in: picked) }
    #else
    private static let pickableTypes: [UTType] = [UTType(filenameExtension: "sqlite") ?? .data]
    private static let pickerPrompt: LocalizedStringKey = "Choose database.sqlite…"
    private static let pickerHint: LocalizedStringKey = "On a Mac, Bear keeps it at:\n~/Library/Group Containers/9K33E3U3T4.net.shinyfrog.bear/Application Data/database.sqlite"

    private static func databaseURL(from picked: URL) -> URL? { picked }
    #endif

    private func pick(_ url: URL) {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let found = Self.databaseURL(from: url) != nil
        picked = found ? url : nil
        importState = found ? .idle : .failed(String(localized: "No Bear database in this folder."))
    }

    // ── Success ───────────────────────────────────────────────────────────────

    private var successView: some View {
        VStack(spacing: 24) {
            Spacer()
            Image(systemName: "checkmark.circle.fill")
                .font(.system(size: 64))
                .foregroundStyle(.green)
            if case .done(let result) = importState {
                VStack(spacing: 8) {
                    Text("Import complete!")
                        .font(.pinkha(.title3).weight(.semibold))
                    let noun = result.leaves == 1 ? "leaf" : "leaves"
                    Text("\(result.leaves) \(noun) imported from Bear.")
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

    // ── Import ────────────────────────────────────────────────────────────────

    private var isDone: Bool { if case .done = importState { return true }; return false }

    private func runImport() {
        guard let api, let picked, let database = Self.databaseURL(from: picked) else { return }
        importState = .running
        Task {
            // Held while Rust reads, then given back.
            let scoped = picked.startAccessingSecurityScopedResource()
            defer { if scoped { picked.stopAccessingSecurityScopedResource() } }
            do {
                let result = try await api.importFromBear(dbPath: database.path)
                importState = .done(result)
            } catch let err as PinkhaError {
                importState = .failed(err.userMessage)
            } catch {
                importState = .failed(error.localizedDescription)
            }
        }
    }
}
