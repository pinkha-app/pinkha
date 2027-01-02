import SwiftUI
import PinkhaCore
import PinkhaFFI
import PinkhaRichText

// ── Formula ───────────────────────────────────────────────────────────────────

/// A formula on lines of its own: typeset large, scrolling sideways when it is
/// wider than the page. A tap opens its source.
struct FormulaRowView: View {
    let blockId: String
    let tex: String
    let blockColor: String?
    @Binding var autoFocusId: String?
    let cb: BlockCallbacks
    @Environment(\.isEnabled) private var isEnabled
    @Environment(\.readerFontScale) private var fontScale
    @Environment(\.drawsWholePage) private var drawsWholePage
    @State private var pageWidth: CGFloat = 0

    private var canWrite: Bool { isEnabled && !cb.isReadOnly }
    private var foreground: Color {
        blockColor.map { Color(uiColor: uiColorFromName($0)) } ?? cb.themeForegroundColor ?? .primary
    }

    var body: some View {
        ScrollView(.horizontal) {
            Group {
                if canWrite {
                    Button(action: edit) { formula }.buttonStyle(.plain)
                } else {
                    formula.accessibilityElement(children: .ignore)
                }
            }
            .accessibilityLabel(tex.isEmpty ? Text("Empty formula") : Text(verbatim: Formula.spoken(tex)))
            .accessibilityIdentifier("formula")
            .frame(minWidth: pageWidth)
        }
        .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { pageWidth = $0 }
        .padding(.vertical, 6)
        .onAppear(perform: editIfNew)
        .onChange(of: autoFocusId) { editIfNew() }
    }

    private var formula: some View {
        FormulaView(tex: tex, fontScale: fontScale, widest: drawsWholePage && pageWidth > 0 ? pageWidth : nil)
            .foregroundStyle(foreground)
            .frame(minHeight: 44)
            .contentShape(Rectangle())
    }

    private func edit() {
        cb.onFocus?()
        cb.onEditFormula?(FormulaEdit(tex: tex, isBlock: true) { typed in
            let edited = formulaFromTyped(source: typed)
            if edited != tex { cb.onConvertContent?(.math(tex: edited)) }
        })
    }

    /// A formula just added has nothing to show: its sheet opens at once.
    private func editIfNew() {
        guard canWrite, autoFocusId == blockId else { return }
        autoFocusId = nil
        if tex.isEmpty { edit() }
    }
}

/// A formula, or its source when it cannot be drawn.
struct FormulaView: View {
    let tex: String
    var fontScale: Double = 1
    /// Smaller rather than wider than this.
    var widest: CGFloat?

    var body: some View {
        let body = UIFont.pinkhaPreferred(forTextStyle: .body).pointSize * fontScale
        if tex.isEmpty {
            Label("Formula…", systemImage: "function").font(.system(size: body))
        } else if let drawing = Formula.drawing(of: tex, size: body * 1.4, isBlock: true) {
            let size = drawing.image.size
            let scale = min(1, (widest ?? size.width) / max(size.width, 1))
            Image(uiImage: drawing.image).resizable().frame(width: size.width * scale, height: size.height * scale)
        } else {
            Text(verbatim: "$$\(tex)$$").font(.system(size: body, design: .monospaced))
        }
    }
}
