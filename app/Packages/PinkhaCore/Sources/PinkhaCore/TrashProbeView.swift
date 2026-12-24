#if DEBUG
import SwiftUI
import UniformTypeIdentifiers

/// Drives the trash probe from the screen: one report per visit, rewritten
/// after every case so a crash mid-run still leaves the earlier answers.
@MainActor @Observable
final class TrashProbeModel {
    private(set) var report: TrashProbeReport?
    private(set) var reportURL: URL?
    private(set) var reportError: String?
    private(set) var running: TrashProbeCaseID?

    let startedAt: Date
    let stamp: String

    static let automaticCases: [TrashProbeCaseID] = [.t1, .t1Uncoordinated, .t2, .t5, .t6, .t7]

    init(now: Date = Date()) {
        startedAt = now
        stamp = TrashProbeReport.stamp(for: now)
    }

    var isRunning: Bool { running != nil }

    func runAutomaticCases() async {
        for id in Self.automaticCases {
            await runAutomatic(id)
        }
        running = nil
    }

    func runAirplaneModeCase() async {
        await runAutomatic(.t8)
        running = nil
    }

    func runPicked(_ id: TrashProbeCaseID, folder: URL) async {
        running = id
        await ensureReport()
        let stamp = stamp
        let result = await Task.detached {
            TrashProbe.runPicked(id, pickedFolder: folder, stamp: stamp)
        }.value
        report?.record(result)
        await save()
        running = nil
    }

    func recordPickerFailure(_ id: TrashProbeCaseID, error: any Error) async {
        await ensureReport()
        report?.record(TrashProbeCaseResult(caseId: id, ranAt: Date(), network: "unknown", status: .skipped,
                                            skipReason: "The folder picker failed.",
                                            error: TrashProbeError(error)))
        await save()
    }

    private func runAutomatic(_ id: TrashProbeCaseID) async {
        running = id
        await ensureReport()
        let stamp = stamp
        let (result, folder) = await Task.detached {
            TrashProbe.runAutomatic(id, stamp: stamp)
        }.value
        report?.record(result)
        if let folder { report?.addProbeFolder(folder.path) }
        await save()
    }

    private func ensureReport() async {
        guard report == nil else { return }
        let startedAt = startedAt
        report = await Task.detached {
            TrashProbeReport(startedAt: startedAt,
                             osVersion: ProcessInfo.processInfo.operatingSystemVersionString,
                             deviceModel: TrashProbe.deviceModel(),
                             appBuild: TrashProbe.appBuild(),
                             icloudContainerAvailable: ICloudContainer.url() != nil)
        }.value
    }

    private func save() async {
        guard let report else { return }
        let outcome = await Task.detached { () throws -> URL in
            try TrashProbe.write(report, into: try TrashProbe.reportDirectory())
        }.result
        switch outcome {
        case .success(let url):
            reportURL = url
            reportError = nil
        case .failure(let error):
            reportError = TrashProbeError(error).message
        }
    }

    var reportJSON: String {
        guard let data = try? report?.encoded() else { return "" }
        return String(decoding: data, as: UTF8.self)
    }
}

/// DEBUG-only screen behind Settings › Diagnostics › "Trash probe (debug)".
/// Strings are verbatim on purpose: a debug tool has no place in the string
/// catalog the translators read.
public struct TrashProbeView: View {
    @State private var model = TrashProbeModel()
    @State private var pendingPick: TrashProbeCaseID?

    public init() {}

    public var body: some View {
        Form {
            introduction
            actions
            if let report = model.report {
                results(report)
                reportSection
                manualChecks(report)
            }
        }
        .navigationTitle(Text(verbatim: "Trash probe"))
        .navigationBarTitleDisplayMode(.inline)
        .fileImporter(isPresented: pickerShown, allowedContentTypes: [.folder]) { result in
            guard let id = pendingPick else { return }
            pendingPick = nil
            Task {
                switch result {
                case .success(let folder): await model.runPicked(id, folder: folder)
                case .failure(let error): await model.recordPickerFailure(id, error: error)
                }
            }
        }
    }

    private var pickerShown: Binding<Bool> {
        Binding(get: { pendingPick != nil }, set: { if !$0 { pendingPick = nil } })
    }

    private var introduction: some View {
        Section {
            Text(verbatim: "Answers one question for the vault's purge: what FileManager.trashItem does on this device, case by case (PHASE-2-VAULT-APP.md § 5.3, check D1).")
            Text(verbatim: "It only creates and trashes its own throwaway files, named pinkha-trash-probe-…. It never touches your notes, your Library or a vault's existing files, and it never deletes anything.")
                .foregroundStyle(.secondary)
        }
    }

    private var actions: some View {
        Section {
            probeButton("Run T1, T1u, T2, T5, T6, T7", systemImage: "play.circle") {
                Task { await model.runAutomaticCases() }
            }
            probeButton("T3: pick a folder in iCloud Drive (not Pinkha's)…", systemImage: "folder.badge.questionmark") {
                pendingPick = .t3
            }
            probeButton("T4: pick an Obsidian vault folder…", systemImage: "folder.badge.gearshape") {
                pendingPick = .t4
            }
            probeButton("T8: run with Airplane Mode on", systemImage: "airplane") {
                Task { await model.runAirplaneModeCase() }
            }
            if let running = model.running {
                HStack(spacing: 12) {
                    ProgressView()
                    Text(verbatim: "Running \(running.rawValue)…")
                        .foregroundStyle(.secondary)
                }
            }
        } header: {
            Text(verbatim: "Cases")
        } footer: {
            Text(verbatim: "T6 waits up to 90 s for its file to reach iCloud before evicting it. For T4, pick a test vault, for instance iCloud Drive › Obsidian › <test vault>: the probe adds one file at its top and trashes it. For T8, turn on Airplane Mode first, then back off once the case is done.")
        }
    }

    private func probeButton(_ title: String, systemImage: String,
                             action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label { Text(verbatim: title) } icon: { Image(systemName: systemImage) }
        }
        .tint(.primary)
        .disabled(model.isRunning)
    }

    private func results(_ report: TrashProbeReport) -> some View {
        Section {
            if !report.icloudContainerAvailable {
                Text(verbatim: "The iCloud container is unavailable: the container cases are skipped.")
                    .foregroundStyle(.orange)
            }
            ForEach(report.cases) { result in
                TrashProbeCaseRow(result: result)
            }
        } header: {
            Text(verbatim: "Results")
        }
    }

    private var reportSection: some View {
        Section {
            if let url = model.reportURL {
                Text(verbatim: url.path)
                    .font(.pinkha(.footnote).monospaced())
                    .textSelection(.enabled)
                ShareLink(item: url) {
                    Label { Text(verbatim: "Share the JSON report") } icon: { Image(systemName: "square.and.arrow.up") }
                }
                .tint(.primary)
            }
            if let error = model.reportError {
                Text(verbatim: "The report could not be written: \(error)")
                    .foregroundStyle(.red)
            }
            Button {
                UIPasteboard.general.string = model.reportJSON
            } label: {
                Label { Text(verbatim: "Copy the JSON") } icon: { Image(systemName: "doc.on.doc") }
            }
            .tint(.primary)
        } header: {
            Text(verbatim: "Report")
        } footer: {
            Text(verbatim: "Files › iCloud Drive › Pinkha › Diagnostics (or On My iPhone › Pinkha › Diagnostics without iCloud).")
        }
    }

    private func manualChecks(_ report: TrashProbeReport) -> some View {
        Section {
            ForEach(Array(report.manualChecks.enumerated()), id: \.offset) { _, check in
                Text(verbatim: check)
            }
            ForEach(report.probeFolders, id: \.self) { folder in
                Text(verbatim: folder)
                    .font(.pinkha(.footnote).monospaced())
                    .textSelection(.enabled)
            }
        } header: {
            Text(verbatim: "Manual checks")
        } footer: {
            Text(verbatim: "Each case below also lists its own checks.")
        }
    }
}

/// One case, folded: status in words and in an icon (never colour alone),
/// details on demand.
private struct TrashProbeCaseRow: View {
    let result: TrashProbeCaseResult

    var body: some View {
        DisclosureGroup {
            VStack(alignment: .leading, spacing: 6) {
                fact("expected", result.expectation)
                if let reason = result.skipReason { fact("skipped because", reason) }
                if let before = result.before {
                    fact("item", before.path)
                    fact("sha256 before", before.sha256 ?? "—")
                    fact("ubiquitous / status", "\(describe(before.isUbiquitous)) / \(before.downloadingStatus ?? "—")")
                }
                if let error = result.error {
                    fact("error", "\(error.domain) \(error.code): \(error.message)")
                    ForEach(Array(error.underlying.enumerated()), id: \.offset) { _, inner in
                        fact("underlying", "\(inner.domain) \(inner.code): \(inner.message)")
                    }
                }
                if result.status != .skipped {
                    fact("resulting URL", result.resultingPath ?? "nil")
                    fact("in a .Trash folder", describe(result.result?.isInSystemTrashFolder))
                    fact("result exists", describe(result.result?.exists))
                    fact("source still exists", describe(result.sourceExistsAfter))
                    fact("content preserved", describe(result.contentPreserved))
                }
                if let ms = result.durationMs { fact("duration", String(format: "%.1f ms", ms)) }
                fact("network", result.network)
                ForEach(Array(result.notes.enumerated()), id: \.offset) { _, note in
                    fact("note", note)
                }
                ForEach(Array(result.manualChecks.enumerated()), id: \.offset) { index, check in
                    fact("check \(index + 1)", check)
                }
            }
            .font(.pinkha(.footnote))
            .textSelection(.enabled)
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                Image(systemName: icon)
                    .foregroundStyle(tint)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: "\(result.caseId.rawValue) · \(result.status.rawValue)")
                        .font(.pinkha(.body).weight(.semibold))
                    Text(verbatim: result.title)
                        .font(.pinkha(.footnote))
                        .foregroundStyle(.secondary)
                }
            }
        }
        .tint(.primary)
    }

    private func fact(_ label: String, _ value: String) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(verbatim: label).foregroundStyle(.secondary)
            Text(verbatim: value).font(.pinkha(.footnote).monospaced())
        }
    }

    private func describe(_ value: Bool?) -> String {
        value.map { $0 ? "yes" : "no" } ?? "—"
    }

    private var icon: String {
        switch result.status {
        case .trashed: "checkmark.circle.fill"
        case .failed: "xmark.octagon.fill"
        case .skipped: "minus.circle"
        }
    }

    private var tint: Color {
        switch result.status {
        case .trashed: .green
        case .failed: .red
        case .skipped: .secondary
        }
    }
}
#endif
