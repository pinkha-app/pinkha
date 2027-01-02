import SwiftUI
import PinkhaCore
import PinkhaFFI
import PinkhaRichText

// ── Callouts with a type and a title ──────────────────────────────────────────

/// How each of Obsidian's types looks. The names that lead to one are in Rust
/// (`callout_shown_as`); its colours are those of a published page.
enum CalloutLook: String, CaseIterable, Identifiable {
    case note, abstract, info, todo, tip, success, question, warning, failure, danger, bug, example, quote

    var id: String { rawValue }

    init(kind: String) { self = CalloutLook(rawValue: calloutShownAs(kind: kind)) ?? .note }

    var label: LocalizedStringKey {
        switch self {
        case .note:     return "Note"
        case .abstract: return "Summary"
        case .info:     return "Info"
        case .todo:     return "To do"
        case .tip:      return "Tip"
        case .success:  return "Success"
        case .question: return "Question"
        case .warning:  return "Warning"
        case .failure:  return "Failure"
        case .danger:   return "Danger"
        case .bug:      return "Bug"
        case .example:  return "Example"
        case .quote:    return "Quote"
        }
    }

    var symbol: String {
        switch self {
        case .note:     return "pencil"
        case .abstract: return "list.clipboard"
        case .info:     return "info.circle.fill"
        case .todo:     return "checkmark.circle"
        case .tip:      return "lightbulb.fill"
        case .success:  return "checkmark"
        case .question: return "questionmark.circle.fill"
        case .warning:  return "exclamationmark.triangle.fill"
        case .failure:  return "xmark"
        case .danger:   return "bolt.fill"
        case .bug:      return "ladybug.fill"
        case .example:  return "list.bullet"
        case .quote:    return "quote.opening"
        }
    }

    var color: Color {
        switch self {
        case .note, .info, .todo:      return .blue
        case .abstract, .tip:          return .cyan
        case .success:                 return .green
        case .question, .warning:      return .orange
        case .failure, .danger, .bug:  return .red
        case .example:                 return .purple
        case .quote:                   return .secondary
        }
    }
}

/// The head of a callout: its type, its title and, when it folds, what opens
/// it. The blocks it holds are the rows below, along its bar.
struct CalloutBoxRowView: View {
    @Binding var block: EditableBlock
    @Binding var autoFocusId: String?
    @Binding var autoFocusOffset: Int?
    let kind: String
    let fold: CalloutFoldFfi
    let cb: BlockCallbacks
    @Environment(\.readerTheme) private var theme
    @Environment(\.readerFontScale) private var fontScale
    @Environment(\.readerTypography) private var typography

    var body: some View {
        let look = CalloutLook(kind: kind)
        let size = UIFont.pinkhaPreferred(forTextStyle: .body).pointSize * fontScale
        var bold = typography
        let _ = bold.bold = true
        HStack(alignment: .top, spacing: 10) {
            Menu { menu(look) } label: {
                Image(systemName: look.symbol)
                    .font(.system(size: size, weight: .bold))
                    .foregroundStyle(look.color)
                    .frame(minWidth: 32, minHeight: 32)
                    .contentShape(Rectangle())
            }
            .disabled(cb.isReadOnly)
            .accessibilityLabel(Text(look.label))
            BlockTextEditor(
                block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset,
                placeholder: Self.defaultTitle(kind),
                baseFont: bold.resolvedFont(theme: theme, size: size),
                extraAttrs: typography.attributedAttributes(baseFontSize: size),
                convertible: false,
                cb: cb)
            if fold != .fixed {
                Button { cb.onToggleFold?() } label: {
                    Image(systemName: "chevron.right")
                        .font(.system(size: size * 0.9, weight: .bold))
                        .rotationEffect(.degrees(cb.isFolded ? 0 : 90))
                        .frame(minWidth: 44, minHeight: 36)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.pinkhaPress)
                .accessibilityLabel(cb.isFolded ? Text("Show what it holds") : Text("Hide what it holds"))
            }
        }
        .padding(.leading, 12)
        .padding(.vertical, 6)
        .background(alignment: .leading) {
            UnevenRoundedRectangle(topLeadingRadius: 2, bottomLeadingRadius: 2,
                                   bottomTrailingRadius: 10, topTrailingRadius: 10, style: .continuous)
                .fill(look.color.opacity(0.18))
        }
        .overlay(alignment: .leading) { look.color.frame(width: 3) }
        .padding(.top, 8)
    }

    /// What Obsidian shows for a callout without a title: its name.
    static func defaultTitle(_ kind: String) -> String {
        let name = kind.split(separator: "|").first.map(String.init) ?? kind
        return name.prefix(1).uppercased() + name.dropFirst().lowercased()
    }

    @ViewBuilder
    private func menu(_ look: CalloutLook) -> some View {
        Picker("Type", selection: Binding(
            get: { look }, set: { change(kind: $0.rawValue, fold: fold) })) {
            ForEach(CalloutLook.allCases) { Label($0.label, systemImage: $0.symbol).tag($0) }
        }
        Picker("Folding", selection: Binding(get: { fold }, set: { change(kind: kind, fold: $0) })) {
            Text("Always shown").tag(CalloutFoldFfi.fixed)
            Text("Can be folded, open").tag(CalloutFoldFfi.open)
            Text("Can be folded, closed").tag(CalloutFoldFfi.closed)
        }
        .pickerStyle(.menu)
    }

    private func change(kind: String, fold: CalloutFoldFfi) {
        cb.onConvertContent?(.callout(kind: kind, title: block.spans, fold: fold))
    }
}
