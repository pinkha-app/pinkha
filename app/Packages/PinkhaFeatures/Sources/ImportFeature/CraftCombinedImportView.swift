import SwiftUI
import UniformTypeIdentifiers
import PinkhaFFI
import PinkhaCore

// ── Import from Craft (Combined) sheet ────────────────────────────────────────
//
// The user selects both:
//   • Craft's .realm book (block structure)
//   • The shelf exported via "Export All → TextBundle" (titles + markdown)
//
// Pages with a matching textbundle use its markdown content and filename title.
// Pages without a textbundle counterpart fall back to realm block content.

public struct CraftCombinedImportView: View {
    public init(api: PinkhaApi?, onDone: @escaping () -> Void) {
        self.api = api
        self.onDone = onDone
    }
    public let api: PinkhaApi?
    public let onDone: () -> Void

    @State private var realmPath: String?
    @State private var realmAutoDetected = false
    @State private var tbPath: String?
    @State private var showingRealmPicker = false
    @State private var showingShelfPicker = false
    @State private var importState: ImportState = .idle
    @Environment(\.dismiss) private var dismiss
    @Environment(AppSettings.self) private var settings

    enum ImportState {
        case idle
        case running
        case done(ImportResultFfi)
        case failed(String)
    }

    public var body: some View {
        NavigationStack {
            content
                .navigationTitle("Import from Craft")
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
                    isPresented: $showingRealmPicker,
                    allowedContentTypes: [UTType(filenameExtension: "realm") ?? .data],
                    allowsMultipleSelection: false
                ) { result in
                    if case .success(let urls) = result, let url = urls.first {
                        _ = url.startAccessingSecurityScopedResource()
                        realmPath = url.path
                        realmAutoDetected = false
                    }
                }
                .fileImporter(
                    isPresented: $showingShelfPicker,
                    allowedContentTypes: [.folder],
                    allowsMultipleSelection: false
                ) { result in
                    if case .success(let urls) = result, let url = urls.first {
                        _ = url.startAccessingSecurityScopedResource()
                        tbPath = url.path
                    }
                }
                .task { detectCraftBook() }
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
        Form {
            // Realm file picker
            Section {
                Button { showingRealmPicker = true } label: {
                    HStack {
                        Image(systemName: "cylinder")
                            .foregroundStyle(.tint)
                        VStack(alignment: .leading, spacing: 2) {
                            if let path = realmPath {
                                Text(URL(fileURLWithPath: path).lastPathComponent)
                                    .foregroundStyle(.primary)
                                if realmAutoDetected {
                                    Text("Auto-detected · tap to change")
                                        .font(.pinkha(.caption2))
                                        .foregroundStyle(.secondary)
                                }
                            } else {
                                Text("Choose Craft book…")
                                    .foregroundStyle(.secondary)
                            }
                        }
                        Spacer()
                        if realmPath != nil {
                            Image(systemName: realmAutoDetected ? "sparkles" : "checkmark")
                                .foregroundStyle(realmAutoDetected ? settings.accentColor : Color.green)
                                .font(.pinkha(.footnote).weight(.semibold))
                        }
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            } header: {
                Text("Craft Book (.realm)")
            } footer: {
                Text("Craft's book is in ~/Library/Containers/com.lukilabs.lukiapp/…/LukiMain_*.realm")
                    .font(.pinkha(.caption2))
            }

            // TextBundle shelf picker
            Section {
                Button { showingShelfPicker = true } label: {
                    HStack {
                        Image(systemName: "folder")
                            .foregroundStyle(.tint)
                        VStack(alignment: .leading, spacing: 2) {
                            if let path = tbPath {
                                Text(URL(fileURLWithPath: path).lastPathComponent)
                                    .foregroundStyle(.primary)
                            } else {
                                Text("Choose export shelf…")
                                    .foregroundStyle(.secondary)
                            }
                        }
                        Spacer()
                        if tbPath != nil {
                            Image(systemName: "checkmark")
                                .foregroundStyle(.green)
                                .font(.pinkha(.footnote).weight(.semibold))
                        }
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            } header: {
                Text("TextBundle Export Shelf")
            } footer: {
                Text("In Craft: ··· → Export → Export All → TextBundle. Select the exported shelf here.")
                    .font(.pinkha(.caption2))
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

    private var canImport: Bool { realmPath != nil && tbPath != nil && api != nil }

    // ── Success ───────────────────────────────────────────────────────────────

    private var successView: some View {
        VStack(spacing: 24) {
            Spacer()
            Image(systemName: "checkmark.circle.fill")
                .font(.system(size: 64))
                .foregroundStyle(.green)
            if case .done(let r) = importState {
                VStack(spacing: 12) {
                    let noun = r.leaves == 1 ? "leaf" : "leaves"
                    Text("\(r.leaves) \(noun) imported")
                        .font(.pinkha(.title3).weight(.semibold))

                    VStack(spacing: 6) {
                        if r.matchedTextbundle > 0 {
                            BreakdownRow(
                                icon: "doc.text",
                                color: .green,
                                label: "TextBundle",
                                count: Int(r.matchedTextbundle)
                            )
                        }
                        if r.realmFallback > 0 {
                            BreakdownRow(
                                icon: "cylinder",
                                color: .orange,
                                label: "Realm uniquement",
                                count: Int(r.realmFallback)
                            )
                        }
                        if r.textbundleOnly > 0 {
                            BreakdownRow(
                                icon: "folder",
                                color: .blue,
                                label: "TextBundle uniquement",
                                count: Int(r.textbundleOnly)
                            )
                        }
                    }
                    .padding(.top, 4)
                }
            }
            Spacer()
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    // ── Auto-detect realm ─────────────────────────────────────────────────────

    private func detectCraftBook() {
        guard realmPath == nil else { return }
        #if targetEnvironment(macCatalyst)
        let fm = FileManager.default
        let home = URL(fileURLWithPath: NSHomeDirectory())
        let container = home
            .appendingPathComponent("Library/Containers/com.lukilabs.lukiapp")
            .appendingPathComponent("Data/Library/Application Support/com.lukilabs.lukiapp")

        guard let entries = try? fm.contentsOfDirectory(
            at: container,
            includingPropertiesForKeys: [.contentModificationDateKey],
            options: .skipsHiddenFiles
        ) else { return }

        let latest = entries
            .filter { $0.pathExtension == "realm" }
            .max {
                let a = (try? $0.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate ?? .distantPast
                let b = (try? $1.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate ?? .distantPast
                return a < b
            }

        if let url = latest {
            realmPath = url.path
            realmAutoDetected = true
        }
        #endif
    }

    // ── Import ────────────────────────────────────────────────────────────────

    private var isDone: Bool { if case .done = importState { return true }; return false }

    private func runImport() {
        guard let api, let realm = realmPath, let tb = tbPath else { return }
        importState = .running
        Task {
            do {
                let result = try await api.importFromCraftCombined(realmPath: realm, textbundleRoot: tb)
                importState = .done(result)
            } catch let err as PinkhaError {
                importState = .failed(err.userMessage)
            } catch {
                importState = .failed(error.localizedDescription)
            }
        }
    }
}

// ── BreakdownRow ──────────────────────────────────────────────────────────────

private struct BreakdownRow: View {
    let icon: String
    let color: Color
    let label: String
    let count: Int

    public var body: some View {
        HStack(spacing: 8) {
            Image(systemName: icon)
                .foregroundStyle(color)
                .frame(width: 20)
            Text(label)
                .foregroundStyle(.secondary)
            Spacer()
            Text("\(count)")
                .monospacedDigit()
                .fontWeight(.medium)
        }
        .font(.pinkha(.subheadline))
        .padding(.horizontal, 32)
    }
}
