import PinkhaRichText
import SwiftUI
import PinkhaCore
import PinkhaFFI

// ── Adding a block ────────────────────────────────────────────────────────────

/// Which chooser is open for a new block, and where the block goes.
struct BlockInsertion {
    enum Chooser { case leaf, image, pdf, video, verse }

    var chooser: Chooser?
    /// The block the new one goes under; `nil` is the end of the leaf. Kept
    /// from the tap on: a chooser takes its time, and the reader may have
    /// touched another block since.
    var afterId: String?
    /// The kinds were opened by the button under the last block.
    var isAtEnd = false
}

extension LeafView {
    /// Every "add a block" entry point lands here. An image, a PDF or a verse
    /// is chosen first: no empty block of them is added.
    ///
    /// `atEnd` is the button under the last block. The block last written in
    /// says nothing of its place: a picture or a PDF never takes the caret.
    func insertBlock(_ type: NewBlockType, atEnd: Bool = false) {
        let place = atEnd ? nil : vm.activeBlockId
        if type == .footnote {
            vm.addFootnote(in: place)
            return
        }
        guard type.comesFromAPicker else {
            vm.addBlock(type: type, afterId: place)
            return
        }
        insertion.afterId = place
        // From the block picker sheet: let it finish dismissing before the
        // next sheet presents, or UIKit drops the second presentation.
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(350))
            switch type {
            case .leaf:  insertion.chooser = .leaf
            case .image: insertion.chooser = .image
            case .pdf:   insertion.chooser = .pdf
            case .video: insertion.chooser = .video
            default:     insertion.chooser = .verse
            }
        }
    }
}

/// The choosers of a new block. Out of `LeafView.body`, whose chain is as long
/// as the type checker accepts.
struct BlockInsertionChoosers: ViewModifier {
    let vm: LeafViewModel
    @Binding var insertion: BlockInsertion
    @Binding var isChoosingKind: Bool
    let onKind: (NewBlockType) -> Void
    let onLeafCreated: () -> Void

    private func shows(_ chooser: BlockInsertion.Chooser) -> Binding<Bool> {
        Binding(get: { insertion.chooser == chooser },
                set: { if !$0, insertion.chooser == chooser { insertion.chooser = nil } })
    }

    private func paste(_ file: PastedFile) {
        let afterId = insertion.afterId
        Task { await vm.pasteFile(file, afterId: afterId) }
    }

    private func report(_ message: String) { vm.errorMessage = message }

    func body(content: Content) -> some View {
        content
            .imageInsertion(isPresented: shows(.image), onPicked: { picked in
                let afterId = insertion.afterId
                Task { await vm.addImage(picked, afterId: afterId) }
            }, onPasted: paste, onError: report)
            .pdfInsertion(isPresented: shows(.pdf), onPicked: { source in
                let afterId = insertion.afterId
                Task { await vm.addPDF(source, afterId: afterId) }
            }, onPasted: paste, onError: report)
            .videoInsertion(isPresented: shows(.video), add: { [afterId = insertion.afterId] source in
                await vm.addVideo(source, afterId: afterId)
            }, onPasted: paste, onError: report)
            .sheet(isPresented: $isChoosingKind, onDismiss: { insertion.isAtEnd = false }) {
                BlockPickerSheet(onSelect: onKind)
            }
            .sheet(isPresented: shows(.leaf)) {
                LeafInsertionSheet(leafId: vm.leafId, api: vm.api, onCreate: { title in
                    if vm.addNewChildLeaf(title: title, afterId: insertion.afterId) { onLeafCreated() }
                }, onPick: { id in
                    vm.addLeafReference(to: id, afterId: insertion.afterId)
                })
                .presentationDetents([.medium, .large])
            }
            .sheet(isPresented: shows(.verse)) {
                VerseInsertionSheet(api: vm.api) { content in
                    vm.addVerse(content, afterId: insertion.afterId)
                }
                // Tall: the text being chosen is what the sheet is for.
                .presentationDetents([.large])
            }
    }
}
