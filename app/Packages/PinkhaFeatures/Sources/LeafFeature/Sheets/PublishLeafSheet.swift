import SwiftUI
import UIKit
import PinkhaCore
import PinkhaFFI

/// Publish a leaf as a public web page, update it, or take it down.
///
/// Rust does the work (`PublishCenter` → `Publisher`); the sheet shows
/// where it stands. Neutral by default: no accent, system colours only, so
/// it reads the same in light and dark.
///
/// Compact on purpose: at the `.medium` detent, every action — Unpublish
/// included — is on screen without scrolling. The status is one row (URL,
/// Copy, Open), the explanations are a footer.
public struct PublishLeafSheet: View {
    let center: PublishCenter
    let api: PinkhaApi
    let leafId: String
    /// Flushes pending edits, so the page carries what is on screen.
    let prepare: () -> Void

    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var phase: Phase = .idle
    @State private var confirmingUnpublish = false
    @State private var copied = false
    /// « Publier aussi les sous-pages » — unchecked by default (Gloire).
    @State private var withSubpages = false
    @State private var subpageCount: UInt32 = 0
    @State private var publishedWithCount: UInt32 = 0

    enum Phase: Equatable {
        case idle
        case publishing
        case unpublishing
        case failed(message: String, offersNewLink: Bool)
    }

    public init(center: PublishCenter, api: PinkhaApi, leafId: String, prepare: @escaping () -> Void) {
        self.center = center
        self.api = api
        self.leafId = leafId
        self.prepare = prepare
    }

    private var publication: PublicationFfi? { center.publication(for: leafId) }
    private var isWorking: Bool { phase == .publishing || phase == .unpublishing }

    public var body: some View {
        NavigationStack {
            PinkhaList {
                statusSection
                if case .failed(let message, let offersNewLink) = phase {
                    failureSection(message: message, offersNewLink: offersNewLink)
                }
                actionsSection
            }
            .tint(.primary)
            .listSectionSpacing(.compact)
            .navigationTitle("Publish to the web")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }.tint(.primary).macGlassButton()
                        .disabled(isWorking)
                }
            }
            .confirmationDialog(
                "Unpublish this page?",
                isPresented: $confirmingUnpublish,
                titleVisibility: .visible
            ) {
                if publishedWithCount > 0 {
                    Button("Unpublish with its sub-pages (\(Int(publishedWithCount)))", role: .destructive) {
                        Task { await unpublish(withSubpages: true) }
                    }
                    Button("Unpublish this page only", role: .destructive) {
                        Task { await unpublish(withSubpages: false) }
                    }
                } else {
                    Button("Unpublish", role: .destructive) {
                        Task { await unpublish(withSubpages: false) }
                    }
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("The link stops working within a few minutes. The leaf stays in your library.")
            }
            .task { refreshCounts() }
        }
        .tint(.primary)
        .interactiveDismissDisabled(isWorking)
        .pinkhaSoftScrollEdges()
    }

    // ── Sections ──────────────────────────────────────────────────────────

    @ViewBuilder private var statusSection: some View {
        Section {
            if let publication {
                HStack(spacing: 12) {
                    Image(systemName: "globe")
                        .foregroundStyle(.secondary)
                        .accessibilityHidden(true)
                    Text(verbatim: publication.url)
                        .font(.pinkha(.callout))
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .textSelection(.enabled)
                        .accessibilityLabel(Text("Published at \(publication.url)"))
                        .accessibilityIdentifier("publish-url")
                    Spacer(minLength: 4)
                    Button {
                        UIPasteboard.general.string = publication.url
                        Haptic.success()
                        copied = true
                    } label: {
                        Image(systemName: copied ? "checkmark" : "doc.on.doc")
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel(copied ? Text("Copied") : Text("Copy link"))
                    .accessibilityIdentifier("publish-copy")
                    if let url = URL(string: publication.url) {
                        Button {
                            openURL(url)
                        } label: {
                            Image(systemName: "safari")
                        }
                        .buttonStyle(.borderless)
                        .accessibilityLabel(Text("Open"))
                        .accessibilityIdentifier("publish-open")
                    }
                }
            } else {
                Label("Not published", systemImage: "globe")
                    .foregroundStyle(.secondary)
            }
        }
    }

    private func failureSection(message: String, offersNewLink: Bool) -> some View {
        Section {
            Label(message, systemImage: "exclamationmark.triangle")
                .foregroundStyle(.primary)
                .accessibilityIdentifier("publish-error")
            if offersNewLink {
                Button("Publish under a new link") {
                    Task { await publishUnderNewLink() }
                }
                .disabled(isWorking || center.availability != .ready)
            }
        }
    }

    @ViewBuilder private var actionsSection: some View {
        Section {
            if phase == .publishing {
                ProgressView(publication == nil ? LocalizedStringKey("Publishing…") : LocalizedStringKey("Updating…"))
            } else if phase == .unpublishing {
                ProgressView("Unpublishing…")
            } else {
                if subpageCount > 0 {
                    Toggle(isOn: $withSubpages) {
                        Text("Publish sub-pages too (\(Int(subpageCount)))")
                    }
                    .disabled(center.availability != .ready)
                    .accessibilityIdentifier("publish-subpages")
                    .accentSwitch()
                }
                Button(publication == nil ? LocalizedStringKey("Publish") : LocalizedStringKey("Update page")) {
                    Task { await publish() }
                }
                .disabled(center.availability != .ready)
                .accessibilityIdentifier("publish-primary")
                if publication != nil {
                    Button("Unpublish", role: .destructive) {
                        refreshCounts()
                        confirmingUnpublish = true
                    }
                    .disabled(center.availability == .notConfigured)
                    .accessibilityIdentifier("publish-unpublish")
                }
            }
        } footer: {
            VStack(alignment: .leading, spacing: 4) {
                if publication == nil {
                    Text("The page will be public to anyone with the link.")
                }
                switch center.availability {
                case .ready:
                    EmptyView()
                case .notConfigured:
                    Text(PublishError.NotConfigured.userMessage)
                        .accessibilityIdentifier("publish-unavailable")
                case .attestUnavailable:
                    Text(PublishError.AttestUnavailable.userMessage)
                        .accessibilityIdentifier("publish-unavailable")
                }
            }
        }
    }

    // ── Actions ───────────────────────────────────────────────────────────

    private func refreshCounts() {
        center.refresh()
        subpageCount = center.subpageCount(api: api, leafId: leafId)
        publishedWithCount = center.publishedWithCount(leafId: leafId)
    }

    private func publish() async {
        prepare()
        phase = .publishing
        do {
            _ = try await center.publish(api: api, leafId: leafId, withSubpages: withSubpages)
            Haptic.success()
            phase = .idle
            refreshCounts()
        } catch {
            fail(error)
        }
    }

    private func publishUnderNewLink() async {
        do {
            try center.forget(leafId: leafId)
        } catch {
            fail(error)
            return
        }
        await publish()
    }

    private func unpublish(withSubpages: Bool) async {
        phase = .unpublishing
        do {
            try await center.unpublish(api: api, leafId: leafId, withSubpages: withSubpages)
            Haptic.success()
            phase = .idle
            refreshCounts()
        } catch {
            fail(error)
        }
    }

    private func fail(_ error: any Error) {
        Haptic.warning()
        if let publishError = error as? PublishError {
            phase = .failed(message: publishError.userMessage, offersNewLink: publishError.offersNewLink)
        } else {
            phase = .failed(message: String(localized: "Publishing failed. Try again later."), offersNewLink: false)
        }
    }
}
