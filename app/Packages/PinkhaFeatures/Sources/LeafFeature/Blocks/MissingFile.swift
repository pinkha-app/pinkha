import PinkhaCore
import SwiftUI

/// What a row whose file is not on the device does about it (#659). In a
/// vault, the row fetches its file when it is shown — the pass at opening
/// brings only covers and pictures under `VaultAssets.largestBroughtUnseen`,
/// never a video or a large PDF unseen. On a limited network (Low Data Mode,
/// hotspot), it waits for a tap. While iCloud downloads, it asks again,
/// spaced out, inside its own task: leaving the screen stops it.
enum MissingFileState: Equatable {
    /// Not looked into yet, or a classic library: « not found ».
    case notFound
    case waiting
    case tapToDownload
}

extension View {
    /// Runs while `isMissing`: fetches `file` and moves `state`. When the
    /// file arrives, `VaultAssets.arrivals.generation` moves and the row
    /// loads it.
    func fetchesMissingFile(_ file: String, isMissing: Bool, requested: Bool,
                            state: Binding<MissingFileState>) -> some View {
        task(id: MissingFileKey(file: file, isMissing: isMissing, requested: requested)) {
            guard isMissing else { return }
            if !requested, await VaultAssets.networkIsLimited() {
                state.wrappedValue = VaultAssets.isOpen ? .tapToDownload : .notFound
                return
            }
            guard VaultAssets.isOpen else { return }
            state.wrappedValue = .waiting
            switch await VaultAssets.bring(file) {
            case .fetched, .stillDownloading: break
            case .missing, .notAVault: state.wrappedValue = .notFound
            }
        }
    }
}

private struct MissingFileKey: Equatable {
    let file: String
    let isMissing: Bool
    let requested: Bool
}

/// The line a missing file's row shows in place of it.
struct MissingFileLabel: View {
    let state: MissingFileState
    let notFound: LocalizedStringKey
    let notFoundIcon: String
    let download: () -> Void

    var body: some View {
        switch state {
        case .waiting:
            Label("In iCloud, not downloaded yet", systemImage: "icloud.and.arrow.down")
                .accessibilityIdentifier("file-waiting")
        case .tapToDownload:
            Button(action: download) {
                Label("Download from iCloud", systemImage: "icloud.and.arrow.down")
            }
            .accessibilityIdentifier("file-download")
        case .notFound:
            Label(notFound, systemImage: notFoundIcon)
        }
    }
}
