import PinkhaCore
import PinkhaDesignSystem
import PinkhaFFI
import SwiftUI

/// Gives the options of the books the colour they have at Notion (#717).
/// Not an import: no leaf is read or written, so it works on a library in
/// files as well.
public struct NotionColorsView: View {
    private enum Progress {
        case idle, running
        case done(NotionColorsFfi)
        case failed(String)
    }

    let api: PinkhaApi?
    @State private var token = Keychain.load(KeychainKey.notionToken) ?? ""
    @State private var oauth = NotionOAuth2()
    @State private var progress = Progress.idle
    @Environment(\.dismiss) private var dismiss

    public init(api: PinkhaApi?) {
        self.api = api
    }

    private var isRunning: Bool {
        if case .running = progress { return true }
        return false
    }

    public var body: some View {
        NavigationStack {
            PinkhaForm {
                Section {
                    Button(action: bringColors) {
                        HStack {
                            Label("Bring the colors", systemImage: "paintpalette")
                            Spacer()
                            if isRunning { ProgressView() }
                        }
                    }
                    .tint(.primary)
                    .disabled(token.isEmpty || isRunning)
                    .accessibilityIdentifier("notion-colors-bring")
                } footer: {
                    Text("Only the colors of your pills change. Your leaves are not touched, and a color you chose in Pinkha stays.")
                }
                result
                connection
            }
            // On the form, as in Settings: on a button, the icon of its label
            // keeps the accent.
            .tint(.primary)
            .navigationTitle("Notion colors")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }.macGlassButton().tint(.primary)
                }
            }
            .onChange(of: oauth.token) { _, newToken in
                guard let newToken else { return }
                token = newToken
                Keychain.save(newToken, for: KeychainKey.notionToken)
            }
        }
        .interactiveDismissDisabled(isRunning)
        .pinkhaSoftScrollEdges()
    }

    @ViewBuilder
    private var result: some View {
        switch progress {
        case .idle, .running:
            EmptyView()
        case .failed(let message):
            Section { Text(message).foregroundStyle(.red) }
        case .done(let found):
            Section {
                Label("Pills colored: \(Int(found.options))", systemImage: "checkmark.circle")
                    .accessibilityIdentifier("notion-colors-done")
            }
            if !found.unmatched.isEmpty {
                Section {
                    ForEach(found.unmatched, id: \.self) { Text(verbatim: $0) }
                } header: {
                    Text("Not found in Notion")
                } footer: {
                    Text("Give Pinkha access to these books in Notion. If their name changed, use the same name on both sides.")
                }
            }
        }
    }

    @ViewBuilder
    private var connection: some View {
        if !NotionOAuth2.clientId.isEmpty {
            Section {
                Button {
                    // Detached: a re-render would cancel a plain Task.
                    Task.detached { await oauth.authorize() }
                } label: {
                    Label("Connect with Notion", systemImage: "arrow.triangle.2.circlepath")
                }
                .tint(.primary)
                .disabled(oauth.isLoading || isRunning)
            } footer: {
                if let error = oauth.error {
                    Text(error).foregroundStyle(.red)
                } else if token.isEmpty {
                    Text("Connect first, and choose the books Pinkha may read.")
                } else {
                    Text("Connect again if a book is missing.")
                }
            }
        }
    }

    private func bringColors() {
        guard let api else { return }
        progress = .running
        let token = token
        Task {
            let outcome = await Task.detached(priority: .userInitiated) {
                Result { try api.importNotionOptionColors(token: token) }
            }.value
            switch outcome {
            case .success(let found): progress = .done(found)
            case .failure(let error):
                progress = .failed((error as? PinkhaError)?.userMessage ?? error.localizedDescription)
            }
        }
    }
}
