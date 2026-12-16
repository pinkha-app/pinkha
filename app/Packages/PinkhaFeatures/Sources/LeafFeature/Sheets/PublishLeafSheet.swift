import SwiftUI
import UIKit
import PinkhaCore
import PinkhaFFI

/// Publish a leaf as a public web page, update it, or take it down.
///
/// Rust does the work (`PublishCenter` → `Publisher`); the sheet shows
/// where it stands. Neutral by default: no accent, system colours only, so
/// it reads the same in light and dark.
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
            List {
                statusSection
                if case .failed(let message, let offersNewLink) = phase {
                    failureSection(message: message, offersNewLink: offersNewLink)
                }
                actionsSection
            }
            .navigationTitle("Publish to the web")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                        .disabled(isWorking)
                }
            }
            .confirmationDialog(
                "Unpublish this page?",
                isPresented: $confirmingUnpublish,
                titleVisibility: .visible
            ) {
                Button("Unpublish", role: .destructive) { Task { await unpublish() } }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("The link stops working within a few minutes. The leaf stays in your library.")
            }
            .task { center.refresh() }
        }
        .tint(.primary)
        .interactiveDismissDisabled(isWorking)
    }

    // ── Sections ──────────────────────────────────────────────────────────

    @ViewBuilder private var statusSection: some View {
        Section {
            if let publication {
                Label("Published", systemImage: "globe")
                    .foregroundStyle(.primary)
                Text(verbatim: publication.url)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
                    .accessibilityIdentifier("publish-url")
                HStack {
                    Button {
                        UIPasteboard.general.string = publication.url
                        Haptic.success()
                        copied = true
                    } label: {
                        Label(copied ? LocalizedStringKey("Copied") : LocalizedStringKey("Copy link"), systemImage: copied ? "checkmark" : "doc.on.doc")
                    }
                    .buttonStyle(.bordered)
                    Spacer()
                    if let url = URL(string: publication.url) {
                        Button {
                            openURL(url)
                        } label: {
                            Label("Open", systemImage: "safari")
                        }
                        .buttonStyle(.bordered)
                    }
                }
            } else {
                Label("Not published", systemImage: "globe")
                    .foregroundStyle(.secondary)
                Text("The page will be public to anyone with the link.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            switch center.availability {
            case .ready:
                EmptyView()
            case .notConfigured:
                availabilityNote(PublishError.NotConfigured.userMessage)
            case .attestUnavailable:
                availabilityNote(PublishError.AttestUnavailable.userMessage)
            }
        }
    }

    private func availabilityNote(_ text: String) -> some View {
        Label(text, systemImage: "info.circle")
            .font(.callout)
            .foregroundStyle(.secondary)
            .accessibilityIdentifier("publish-unavailable")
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
                Button(publication == nil ? LocalizedStringKey("Publish") : LocalizedStringKey("Update page")) {
                    Task { await publish() }
                }
                .disabled(center.availability != .ready)
                .accessibilityIdentifier("publish-primary")
                if publication != nil {
                    Button("Unpublish", role: .destructive) {
                        confirmingUnpublish = true
                    }
                    .disabled(center.availability == .notConfigured)
                }
            }
        }
    }

    // ── Actions ───────────────────────────────────────────────────────────

    private func publish() async {
        prepare()
        phase = .publishing
        do {
            _ = try await center.publish(api: api, leafId: leafId)
            Haptic.success()
            phase = .idle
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

    private func unpublish() async {
        phase = .unpublishing
        do {
            try await center.unpublish(leafId: leafId)
            Haptic.success()
            phase = .idle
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
