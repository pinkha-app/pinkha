import SwiftUI
import PinkhaFFI

// The migration's screens (PINKHA-CLOUD § 4): a section of Settings ›
// Library in files while the app is on the classic library, and a sheet
// that shows the run, then its report. Neutral by default (`.tint(.primary)`),
// system colours only: they follow dark mode.

/// The « Convert my library to files » section. The confirmation, the
/// folder picker and the sheet are the settings screen's: they need its
/// presentation state.
struct VaultMigrationSection: View {
    let model: VaultMigrationModel
    let onChooseFolder: () -> Void
    let onShowReport: () -> Void

    var body: some View {
        Section {
            LabeledContent("Destination") {
                if model.destination == nil, model.phase == .checking {
                    ProgressView()
                } else {
                    Text(verbatim: model.destination?.displayName ?? "—")
                }
            }
            if model.report != nil {
                Button("Show the report", action: onShowReport)
            } else {
                Button {
                    model.askToMigrate()
                } label: {
                    HStack {
                        Text(actionTitle)
                        Spacer()
                        if model.isRunning { ProgressView() }
                    }
                }
                .disabled(!model.canMigrate)
                .accessibilityIdentifier("vault-migration-convert")
            }
            Button("Choose a folder…", action: onChooseFolder)
                .disabled(model.isRunning || model.report != nil)
        } header: {
            Text("Convert")
        } footer: {
            footer
        }
    }

    private var actionTitle: LocalizedStringKey {
        if case .available(continuing: true) = model.phase {
            return "Continue converting my library"
        }
        return "Convert my library to files"
    }

    @ViewBuilder
    private var footer: some View {
        switch model.phase {
        case .checking:
            Text("Looking at the destination…")
        case .unavailable(.noClassicLibrary):
            Text("The classic library is not open, so there is nothing to convert.")
        case .unavailable(.notEmpty):
            Text("This folder already holds files. Choose an empty folder, or an Obsidian vault with nothing but its settings.")
        case .unavailable(.alreadyMigrated):
            Text("Your library has already been converted into this folder.")
        case .unavailable(.unreachable(let message)):
            Text(verbatim: message)
        case .available(continuing: false):
            Text("Pinkha writes every leaf, book and shelf as a Markdown file in this folder. Your current library is not modified.")
        case .available(continuing: true):
            Text("An earlier conversion into this folder stopped before the end. Converting again continues it.")
        case .running:
            Text("Converting…")
        case .finished(let report):
            if report.clean {
                Text("Every item reads back identical.")
            } else {
                Text("Some items did not read back identical. Your classic library is kept.")
            }
        case .failed(let message):
            Text(verbatim: message)
        }
    }
}

/// The run, then its report. Cannot be dismissed while the migration runs.
struct VaultMigrationSheet: View {
    let model: VaultMigrationModel
    /// The report was clean and the user chose to switch.
    let onSwitch: (LibraryBackend) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Group {
                switch model.phase {
                case .running(let progress):
                    VaultMigrationProgressView(progress: progress)
                case .finished(let report):
                    VaultMigrationReportList(report: report, onSwitch: model.switchTarget.map { target in
                        { onSwitch(target) }
                    })
                case .failed(let message):
                    ContentUnavailableView {
                        Label("The conversion stopped", systemImage: "exclamationmark.triangle")
                    } description: {
                        VStack(spacing: 12) {
                            Text(verbatim: message)
                            Text("Your classic library is untouched. Converting again continues where it stopped.")
                        }
                    }
                default:
                    ProgressView()
                }
            }
            .pinkhaPaper()
            .navigationTitle("Convert to files")
            .inlineNavigationTitle()
            .toolbar {
                if !model.isRunning {
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Done") { dismiss() }.tint(.primary).macGlassButton()
                    }
                }
            }
        }
        .tint(.primary)
        .interactiveDismissDisabled(model.isRunning)
        .pinkhaSoftScrollEdges()
    }
}

private struct VaultMigrationProgressView: View {
    let progress: VaultMigrationProgress

    var body: some View {
        VStack(spacing: 20) {
            Spacer()
            Text(stepTitle)
                .font(.pinkha(.headline))
                .multilineTextAlignment(.center)
            Group {
                if let fraction = progress.fraction {
                    ProgressView(value: fraction)
                } else {
                    ProgressView()
                }
            }
            .frame(maxWidth: 320)
            if progress.total > 0 {
                Text("\(Int(progress.done)) of \(Int(progress.total))")
                    .font(.pinkha(.subheadline).monospacedDigit())
                    .foregroundStyle(.secondary)
            }
            Spacer()
            Text("Keep Pinkha open until the end. Your current library is not modified.")
                .font(.pinkha(.footnote))
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.groupedPage)
        .accessibilityElement(children: .combine)
    }

    private var stepTitle: LocalizedStringKey {
        switch progress.step {
        case nil: "Getting ready…"
        case .snapshot: "Taking a snapshot of your library"
        case .shelves: "Writing the shelves"
        case .books: "Writing the books"
        case .leaves: "Writing the leaves"
        case .bodies: "Writing the contents of the leaves"
        case .rows: "Writing the rows of the books"
        case .compost: "Writing the Compost"
        case .assets: "Copying the pictures"
        case .verify: "Checking every item"
        }
    }
}

private struct VaultMigrationReportList: View {
    let report: MigrationReportFfi
    /// Nil unless the report is clean: no switch is offered otherwise.
    let onSwitch: (() -> Void)?
    @State private var copied = false

    var body: some View {
        PinkhaList {
            verdictSection
            countsSection
            assetsSection
            if !report.clean { differencesSection }
            if !report.skipped.isEmpty { skippedSection }
            if !report.normalisations.isEmpty { normalisationsSection }
            Section {
                Button {
                    Platform.copy(report.text)
                    copied = true
                    Haptic.success()
                } label: {
                    Label(copied ? LocalizedStringKey("Report copied") : LocalizedStringKey("Copy report"),
                          systemImage: copied ? "checkmark" : "doc.on.doc")
                }
            } footer: {
                Text("The report holds counts, identifiers and codes only, never the text of your leaves.")
            }
        }
    }

    private var verdictSection: some View {
        Section {
            if report.clean {
                Label("Every item reads back identical", systemImage: "checkmark.seal")
                    .font(.pinkha(.headline))
                Text("Your classic library stays as it is. You can switch now, or keep it and switch later.")
                    .foregroundStyle(.secondary)
                if let onSwitch {
                    Button {
                        Haptic.tap()
                        onSwitch()
                    } label: {
                        Text("Switch to the library in files")
                            .fontWeight(.semibold)
                    }
                    .accessibilityIdentifier("vault-migration-switch")
                }
            } else {
                Label("Some items did not read back identical", systemImage: "exclamationmark.triangle")
                    .font(.pinkha(.headline))
                Text("Your classic library is kept, and stays the one Pinkha opens. The differences are listed below; copy the report to send it.")
                    .foregroundStyle(.secondary)
            }
            if report.resumed {
                Text("This run continued an earlier one.")
                    .font(.pinkha(.footnote))
                    .foregroundStyle(.secondary)
            }
            if !report.snapshotPath.isEmpty {
                LabeledContent("Snapshot taken first") {
                    Text(verbatim: URL(fileURLWithPath: report.snapshotPath).lastPathComponent)
                        .font(.pinkha(.footnote).monospaced())
                }
            }
        }
    }

    private var countsSection: some View {
        Section {
            HStack {
                Spacer()
                Text("Library").frame(width: 72, alignment: .trailing)
                Text("Files").frame(width: 72, alignment: .trailing)
            }
            .font(.pinkha(.caption).weight(.semibold))
            .foregroundStyle(.secondary)
            .accessibilityHidden(true)
            CountRow(label: "Leaves", source: report.source.liveLeaves, vault: report.vault.liveLeaves)
            CountRow(label: "Composted leaves", source: report.source.compostedLeaves, vault: report.vault.compostedLeaves)
            CountRow(label: "Books", source: report.source.liveBooks, vault: report.vault.liveBooks)
            CountRow(label: "Composted books", source: report.source.compostedBooks, vault: report.vault.compostedBooks)
            CountRow(label: "Book rows", source: report.source.rows, vault: report.vault.rows)
            CountRow(label: "Shelves", source: report.source.liveShelves, vault: report.vault.liveShelves)
            CountRow(label: "Composted shelves", source: report.source.compostedShelves, vault: report.vault.compostedShelves)
        } header: {
            Text("Items")
        }
    }

    private var assetsSection: some View {
        Section {
            LabeledContent("Copied") { count(report.assets.copied) }
            LabeledContent("Already in the folder") { count(report.assets.alreadyThere) }
            LabeledContent("Missing from this device") { count(report.assets.missing) }
            LabeledContent("Different file under the same name") { count(report.assets.different) }
            if report.assets.heic > 0 { heicWarning }
        } header: {
            Text("Pictures")
        }
    }

    /// HEIC photos copied unchanged: the vault is still identical, but
    /// Obsidian will not display them. Said, never silent. File names are
    /// `<uuid>.heic`, so listing them shows no content.
    private var heicWarning: some View {
        VStack(alignment: .leading, spacing: 6) {
            LabeledContent {
                count(report.assets.heic)
            } label: {
                Label("HEIC photos Obsidian cannot display", systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.orange)
            }
            Text("Copied as they are. New photos are stored as JPEG.")
                .font(.pinkha(.footnote))
                .foregroundStyle(.secondary)
            ForEach(report.assets.heicFiles, id: \.self) { name in
                Text(verbatim: name)
                    .font(.pinkha(.caption).monospaced())
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("vault-migration-heic-warning")
    }

    private var differencesSection: some View {
        Section {
            if report.mismatchCategories.isEmpty {
                Text("No item differs; some were skipped.")
                    .foregroundStyle(.secondary)
            }
            ForEach(Array(report.mismatchCategories.enumerated()), id: \.offset) { _, category in
                LabeledContent {
                    count(category.count)
                } label: {
                    Text(verbatim: "\(category.kind) · \(category.category)")
                }
            }
        } header: {
            Text("Differences")
        } footer: {
            Text("Grouped by kind of item and what differs.")
        }
    }

    private var skippedSection: some View {
        Section {
            ForEach(Array(report.skipped.enumerated()), id: \.offset) { _, item in
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: "\(item.kind) · \(item.reason)")
                    Text(verbatim: item.id)
                        .font(.pinkha(.caption).monospaced())
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                }
            }
        } header: {
            Text("Skipped")
        }
    }

    private var normalisationsSection: some View {
        Section {
            DisclosureGroup {
                ForEach(Array(report.normalisations.enumerated()), id: \.offset) { _, normalisation in
                    LabeledContent {
                        count(normalisation.count)
                    } label: {
                        HStack(spacing: 8) {
                            Text(verbatim: normalisation.code)
                                .font(.pinkha(.body).monospaced())
                            if normalisation.equivalence {
                                Text("while comparing")
                                    .font(.pinkha(.caption))
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                }
            } label: {
                Text("Normalisations (\(report.normalisations.count))")
            }
        } footer: {
            Text("Small differences of form the files cannot hold the way the library did, such as spacing, counted by kind.")
        }
    }

    private func count(_ value: UInt32) -> some View {
        Text(Int(value), format: .number).monospacedDigit()
    }
}

private struct CountRow: View {
    let label: LocalizedStringKey
    let source: UInt32
    let vault: UInt32

    var body: some View {
        HStack {
            Text(label)
            if source != vault {
                Image(systemName: "exclamationmark.triangle")
                    .foregroundStyle(.secondary)
                    .accessibilityLabel(Text("Differs"))
            }
            Spacer()
            Text(Int(source), format: .number).frame(width: 72, alignment: .trailing)
            Text(Int(vault), format: .number).frame(width: 72, alignment: .trailing)
        }
        .monospacedDigit()
        .accessibilityElement(children: .combine)
    }
}
