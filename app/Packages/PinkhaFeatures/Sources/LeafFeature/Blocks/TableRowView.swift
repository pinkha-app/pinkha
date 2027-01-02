import SwiftUI
import PinkhaCore
import PinkhaFFI
import PinkhaRichText

// ── Table ─────────────────────────────────────────────────────────────────────

/// A table block. Cells are drawn as plain text; the one being written in is
/// a text view, the same as any block's. Return goes to the next cell and adds
/// a row after the last one. The tools under the table act on the row and the
/// column of the current cell.
struct TableRowView: View {
    let blockId: String
    let table: TableFfi
    let blockColor: String?
    @Binding var autoFocusId: String?
    let cb: BlockCallbacks
    @Environment(\.isEnabled) private var isEnabled
    @Environment(\.readerTheme) private var theme
    @Environment(\.readerFontScale) private var fontScale
    @Environment(\.readerTypography) private var typography
    @Environment(\.drawsWholePage) private var drawsWholePage
    /// The current cell. It stays current when the keyboard goes, so that a
    /// menu opened from it still knows what it acts on.
    @State private var current: TableCell?
    @State private var isWriting = false
    @State private var pageWidth: CGFloat = 0
    @State private var columnWidths = TableColumnWidths()

    private var canWrite: Bool { isEnabled && !cb.isReadOnly }
    private static let cellMargin: CGFloat = 10
    private var textViewMargin: CGFloat {
        RichTextEditor.paragraphInsets(typography: typography, fontScale: fontScale).top
    }
    private var foreground: Color { cb.themeForegroundColor ?? .primary }
    private var showsTools: Bool { canWrite && cb.isActive && current != nil }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            grid
            if showsTools, let current { tools(for: TableNavigation.clamped(current, to: table)) }
        }
        .padding(.vertical, 6)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { pageWidth = $0 }
        .onAppear(perform: takeFocusIfAsked)
        // A link in a drawn cell is SwiftUI's to open: ours stay in the app.
        .environment(\.openURL, OpenURLAction { url in
            if let label = FootnoteLink.label(of: url) {
                cb.onOpenFootnote?(label)
            } else if let name = TagLink.name(of: url) {
                cb.onOpenTag?(name)
            } else if leafLink(url: url.absoluteString) != nil {
                cb.onOpenLeafLink?(url.absoluteString)
            } else {
                return .systemAction
            }
            return .handled
        })
        .onChange(of: autoFocusId) { takeFocusIfAsked() }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text("Table, \(table.rows.count) rows, \(table.columnCount) columns"))
    }

    // MARK: The grid

    private var grid: some View {
        let chosen = typography.resolvedFont(theme: theme, size: UIFont.pinkhaPreferred(forTextStyle: .body).pointSize * fontScale)
        let (font, padding) = drawsWholePage
            ? columnWidths.fontShowingAll(of: table, font: chosen, page: pageWidth) : (chosen, TableColumnWidths.padding)
        let widths = columnWidths.widths(of: table, font: font, page: pageWidth, padding: padding)
        return ScrollViewReader { scroll in
            ScrollView(.horizontal) {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(table.rows.indices, id: \.self) { row in
                        HStack(alignment: .top, spacing: 0) {
                            ForEach(0..<table.columnCount, id: \.self) { column in
                                cell(TableCell(row: row, column: column), font: font, padding: padding)
                                    .frame(width: widths[column])
                                    .frame(maxHeight: .infinity, alignment: .top)
                                    .overlay(alignment: .trailing) {
                                        if column + 1 < table.columnCount { line.frame(width: 1) }
                                    }
                                    .id(TableCell(row: row, column: column))
                            }
                        }
                        .fixedSize(horizontal: false, vertical: true)
                        .background(row == 0 ? Color.secondary.opacity(0.16) : .clear)
                        .overlay(alignment: .bottom) {
                            if row + 1 < table.rows.count { line.frame(height: 1) }
                        }
                    }
                }
                .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).stroke(lineColor, lineWidth: 1))
                .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
            }
            .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
            .onChange(of: current) { _, cell in
                guard let cell else { return }
                withAnimation(.easeOut(duration: 0.2)) { scroll.scrollTo(cell) }
            }
        }
    }

    private var lineColor: Color { Color.secondary.opacity(0.55) }
    private var line: some View { Rectangle().fill(lineColor) }

    @ViewBuilder
    private func cell(_ place: TableCell, font: UIFont, padding: CGFloat) -> some View {
        let isHeader = place.row == 0
        let face = isHeader ? fontWithTraits(font, bold: true, italic: false) : font
        let isCurrent = canWrite && cb.isActive && current == place
        Group {
            if drawsWholePage {
                StillTextEditor(editor(place, font: face))
                    .padding(.vertical, max(0, Self.cellMargin - textViewMargin))
            } else if isCurrent && isWriting {
                // The text view brings its own margin: the text must not move
                // when its cell becomes the one written in.
                editor(place, font: face)
                    .accessibilityLabel(Text("Cell"))
                    .accessibilityHint(position(of: place))
                    .padding(.vertical, max(0, Self.cellMargin - textViewMargin))
            } else {
                // Not a disabled button on a locked leaf: it would be dimmed,
                // and a locked leaf is the one being read.
                Group {
                    if canWrite {
                        Button { start(at: place) } label: { shown(place, font: face) }.buttonStyle(.plain)
                    } else {
                        shown(place, font: face).accessibilityElement(children: .combine)
                    }
                }
                .accessibilityLabel(label(of: place))
                .accessibilityValue(position(of: place))
                .accessibilityIdentifier("cell-\(place.row)-\(place.column)")
            }
        }
        .padding(.horizontal, padding)
        .overlay { if isCurrent { Rectangle().stroke(foreground, lineWidth: 2) } }
    }

    private func shown(_ place: TableCell, font: UIFont) -> some View {
        displayedText(table[place.row, place.column], font: font,
                      foreground: blockColor.map { Color(uiColor: uiColorFromName($0)) } ?? foreground)
            .multilineTextAlignment(textAlignment(place.column))
            .frame(maxWidth: .infinity, minHeight: font.lineHeight, alignment: frameAlignment(place.column))
            .padding(.vertical, Self.cellMargin)
            .contentShape(Rectangle())
    }

    private func editor(_ place: TableCell, font: UIFont) -> RichTextEditor {
        RichTextEditor(
            spans: .constant(table[place.row, place.column]),
            isFocused: Binding(get: { isWriting && current == place },
                               set: { if !$0, current == place { isWriting = false } }),
            baseFont: font,
            onSaveSpans: { save($0, at: place) },
            onReturn: { goToNext(after: place) },
            alignment: uiAlignment(place.column),
            onOpenFootnote: cb.onOpenFootnote,
            onTypeFootnoteMark: cb.onTypeFootnoteMark,
            onEditFormula: cb.onEditFormula,
            onOpenTag: cb.onOpenTag,
            onTagLookup: cb.onTagLookup,
            onSettleTyping: { spans in
                save(spans, at: place)
                cb.onEndUndoStep?()
            },
            takesKeyboardOnEntry: true,
            onNavigatePrevious: {
                if let previous = TableNavigation.previous(before: place, in: table) { current = previous }
                else { cb.onNavigatePrevious?() }
            },
            onNavigateNext: {
                if let next = TableNavigation.next(after: place, in: table) { current = next }
                else { cb.onNavigateNext?() }
            },
            onUndo: cb.onUndo, onRedo: cb.onRedo,
            canUndoProvider: cb.canUndoProvider, canRedoProvider: cb.canRedoProvider,
            blockColor: blockColor,
            accentColor: UIColor(cb.accentColor),
            onSetBlockColor: cb.onSetBlockColor,
            onSetBlockBackgroundColor: cb.onSetBlockBackgroundColor,
            textDirection: cb.effectiveTextDirection,
            themeForegroundColor: cb.themeForegroundColor.map(UIColor.init),
            keyboardAppearance: cb.keyboardAppearance,
            onMentionLookup: cb.onMentionLookup,
            onOpenLeafLink: cb.onOpenLeafLink)
    }

    // MARK: Writing

    private func start(at place: TableCell) {
        cb.onFocus?()
        current = place
        isWriting = true
    }

    private func takeFocusIfAsked() {
        guard canWrite, autoFocusId == blockId else { return }
        autoFocusId = nil
        start(at: TableNavigation.entry(in: table))
    }

    private func save(_ spans: [InlineTextFfi], at place: TableCell) {
        guard table.rows.indices.contains(place.row), place.column < table.columnCount else { return }
        var changed = table
        changed[place.row, place.column] = spans
        cb.onSaveTable?(changed)
    }

    private func goToNext(after place: TableCell) {
        if let next = TableNavigation.next(after: place, in: table) {
            current = next
        } else {
            apply(.insertRow(at: UInt32(table.rows.count)), then: TableCell(row: place.row + 1, column: 0))
        }
    }

    private func apply(_ edit: TableEditFfi, then place: TableCell) {
        guard let changed = try? table.edited(edit) else {
            Haptic.warning()
            return
        }
        cb.onConvertContent?(.table(changed))
        current = TableNavigation.clamped(place, to: changed)
        isWriting = true
    }

    // MARK: Rows and columns

    private func tools(for place: TableCell) -> some View {
        HStack(spacing: 10) {
            Menu { rowActions(place) } label: { toolLabel("Row", symbol: "rectangle.split.1x2") }
                .accessibilityIdentifier("table-row-menu")
            Menu { columnActions(place) } label: { toolLabel("Column", symbol: "rectangle.split.2x1") }
                .accessibilityIdentifier("table-column-menu")
        }
        .tint(foreground)
        .foregroundStyle(foreground)
    }

    private func toolLabel(_ title: LocalizedStringKey, symbol: String) -> some View {
        Label(title, systemImage: symbol)
            .font(.pinkha(.body).weight(.semibold))
            .padding(.horizontal, 14)
            .frame(minHeight: 44)
            .background(Color.secondary.opacity(0.16), in: Capsule())
            .contentShape(Capsule())
    }

    @ViewBuilder
    private func rowActions(_ place: TableCell) -> some View {
        let row = UInt32(place.row)
        Button("Add a row above", systemImage: "arrow.up.to.line") {
            apply(.insertRow(at: row), then: TableCell(row: place.row, column: 0))
        }
        Button("Add a row below", systemImage: "arrow.down.to.line") {
            apply(.insertRow(at: row + 1), then: TableCell(row: place.row + 1, column: 0))
        }
        Divider()
        Button("Move up", systemImage: "arrow.up") {
            apply(.moveRow(from: row, to: row - 1), then: TableCell(row: place.row - 1, column: place.column))
        }
        .disabled(place.row == 0)
        Button("Move down", systemImage: "arrow.down") {
            apply(.moveRow(from: row, to: row + 1), then: TableCell(row: place.row + 1, column: place.column))
        }
        .disabled(place.row + 1 == table.rows.count)
        Divider()
        Button("Delete row", systemImage: "trash", role: .destructive) { apply(.deleteRow(at: row), then: place) }
            .disabled(table.rows.count == 1)
    }

    @ViewBuilder
    private func columnActions(_ place: TableCell) -> some View {
        let column = UInt32(place.column)
        Button("Add a column before", systemImage: "arrow.left.to.line") {
            apply(.insertColumn(at: column), then: place)
        }
        Button("Add a column after", systemImage: "arrow.right.to.line") {
            apply(.insertColumn(at: column + 1), then: TableCell(row: place.row, column: place.column + 1))
        }
        Divider()
        Button("Move left", systemImage: "arrow.left") {
            apply(.moveColumn(from: column, to: column - 1), then: TableCell(row: place.row, column: place.column - 1))
        }
        .disabled(place.column == 0)
        Button("Move right", systemImage: "arrow.right") {
            apply(.moveColumn(from: column, to: column + 1), then: TableCell(row: place.row, column: place.column + 1))
        }
        .disabled(place.column + 1 == table.columnCount)
        Picker("Alignment", selection: Binding(
            get: { table.alignments[place.column] },
            set: { apply(.alignColumn(column: column, alignment: $0.ffi), then: place) })) {
            Label("Default", systemImage: "text.justify").tag(TableFfi.Alignment.natural)
            Label("Left", systemImage: "text.alignleft").tag(TableFfi.Alignment.left)
            Label("Center", systemImage: "text.aligncenter").tag(TableFfi.Alignment.center)
            Label("Right", systemImage: "text.alignright").tag(TableFfi.Alignment.right)
        }
        .pickerStyle(.menu)
        Divider()
        Button("Delete column", systemImage: "trash", role: .destructive) { apply(.deleteColumn(at: column), then: place) }
            .disabled(table.columnCount == 1)
    }

    // MARK: Alignment and VoiceOver

    private func textAlignment(_ column: Int) -> TextAlignment {
        switch table.alignments[column] {
        case .natural, .left: return .leading
        case .center:         return .center
        case .right:          return .trailing
        }
    }

    private func frameAlignment(_ column: Int) -> SwiftUI.Alignment {
        switch table.alignments[column] {
        case .natural, .left: return .topLeading
        case .center:         return .top
        case .right:          return .topTrailing
        }
    }

    private func uiAlignment(_ column: Int) -> NSTextAlignment? {
        switch table.alignments[column] {
        case .natural: return nil
        case .left:    return .left
        case .center:  return .center
        case .right:   return .right
        }
    }

    private func label(of place: TableCell) -> Text {
        let text = spokenText(table[place.row, place.column])
        return text.isEmpty ? Text("Empty cell") : Text(verbatim: text)
    }

    /// "Row 2, column 3, Height": where the cell is, and what its column is
    /// called.
    private func position(of place: TableCell) -> Text {
        let header = spokenText(table[0, place.column])
        return place.row == 0 || header.isEmpty
            ? Text("Row \(place.row + 1), column \(place.column + 1)")
            : Text("Row \(place.row + 1), column \(place.column + 1), \(header)")
    }
}
