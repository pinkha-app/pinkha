import SwiftUI
import PinkhaFFI
import PinkhaCore


/// Inline editor for a single property — picked based on the property
/// type. Mirrors the cell widgets used by BookTableView in spirit,
/// but is self-contained so the sheet doesn't reach across the
/// book internals.
public struct PropertyInputRow: View {
    /// - Parameter computedText: what a kind that is not edited here shows (a
    ///   relation, a rollup).
    public init(property: PropertyFfi, value: Binding<PropertyValueFfi>, computedText: String? = nil) {
        self.property = property; self._value = value; self.computedText = computedText
    }
    public let property: PropertyFfi
    @Binding public var value: PropertyValueFfi
    private let computedText: String?

    public var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            PropertyIcon(property.propertyType)
            VStack(alignment: .leading, spacing: 4) {
                Text(property.name)
                    .font(.pinkha(.subheadline).weight(.medium))
                    .foregroundStyle(Color.pinkhaLabelSecondary)
                editor
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityIdentifier("property-editor-\(property.name)")
            }
        }
    }

    @ViewBuilder
    private var editor: some View {
        switch property.propertyType {
        case .text:
            TextField(text: Binding(
                get: { if case .text(let s) = value { return s }; return "" },
                set: { value = $0.isEmpty ? .empty : .text($0) }
            ), prompt: .emptyCell, axis: .vertical) { Text(verbatim: property.name) }
                .textFieldStyle(.plain)
        case .number:
            NumberField(value: $value)
        case .checkbox:
            Toggle(property.name, isOn: Binding(
                get: { if case .checkbox(let b) = value { return b }; return false },
                set: { value = .checkbox($0) }
            ))
            .labelsHidden()
            .accentSwitch()
        case .url:
            UrlField(value: $value)
        case .date:
            DateField(name: property.name, value: $value)
        case .selection(let options):
            Picker(property.name, selection: Binding(
                get: { if case .selection(let s) = value, let s { return s }; return "" },
                set: { value = $0.isEmpty ? .empty : .selection($0) }
            )) {
                Text("None").tag("")
                ForEach(options.including(value), id: \.self) { opt in Text(verbatim: opt).tag(opt) }
            }
            .labelsHidden()
            .tint(.primary)
            // The menu insets its label; the other values start at the name.
            .padding(.leading, -12)
        case .selectionMultiple(let options):
            MultiSelectInline(options: options.including(value), value: $value)
        default:
            let text = computedText ?? value.displayText
            if text.isEmpty {
                Text("Empty").foregroundStyle(Color.pinkhaLabelSecondary)
            } else {
                Text(verbatim: text)
            }
        }
    }
}

private extension Text? {
    /// The system's placeholder is too faint to read in the dark.
    static var emptyCell: Text? { Text("Empty").foregroundStyle(Color.pinkhaLabelSecondary) }
}

private extension [String] {
    /// The options, and the values the cell holds that are no longer one.
    func including(_ value: PropertyValueFfi) -> [String] {
        let held: [String] = switch value {
        case .selection(let option): option.map { [$0] } ?? []
        case .selectionMultiple(let options): options
        default: []
        }
        return self + held.filter { !contains($0) }
    }
}

private struct NumberField: View {
    @Binding var value: PropertyValueFfi
    @State private var text = ""
    @FocusState private var isFocused: Bool

    private var stored: String {
        if case .number(let number) = value { return PropertyNumber.text(number) }
        return ""
    }

    var body: some View {
        TextField(text: $text, prompt: .emptyCell) { Text("Number") }
            .keyboardType(.numbersAndPunctuation)
            .textFieldStyle(.plain)
            .focused($isFocused)
            .onAppear { text = stored }
            .onChange(of: text) { _, typed in
                if typed.isEmpty {
                    if value != .empty { value = .empty }
                } else if let number = PropertyNumber.parse(typed), value != .number(number) {
                    value = .number(number)
                }
            }
            .onChange(of: stored) { _, stored in if !isFocused { text = stored } }
            .onChange(of: isFocused) { _, isFocused in if !isFocused { text = stored } }
    }
}

private struct UrlField: View {
    @Binding var value: PropertyValueFfi

    private var text: String {
        if case .url(let text) = value { return text }
        return ""
    }

    private var address: URL? {
        guard let url = URL(string: text), ["http", "https"].contains(url.scheme?.lowercased()) else { return nil }
        return url
    }

    var body: some View {
        HStack {
            TextField("https://", text: Binding(get: { text }, set: { value = $0.isEmpty ? .empty : .url($0) }))
                .keyboardType(.URL)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .textFieldStyle(.plain)
            if let address {
                Link(destination: address) { Image(systemName: "arrow.up.right.square") }
                    .buttonStyle(.borderless)
                    .tint(.primary)
                    .accessibilityLabel("Open link")
            }
        }
    }
}

private struct DateField: View {
    let name: String
    @Binding var value: PropertyValueFfi

    private var stored: String {
        if case .date(let stored) = value { return stored }
        return ""
    }

    var body: some View {
        if stored.isEmpty {
            Button {
                Haptic.tap()
                value = .date(PropertyDate(day: .now).stored)
            } label: {
                Text("Empty")
                    .foregroundStyle(Color.pinkhaLabelSecondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.borderless)
            .accessibilityLabel(name)
            .accessibilityValue("Empty")
            .accessibilityHint("Sets today’s date")
        } else {
            HStack {
                if let read = PropertyDate(stored: stored) {
                    DatePicker(name, selection: Binding(
                        get: { read.date },
                        set: { picked in
                            guard picked != read.date else { return }
                            var written = read
                            written.date = picked
                            value = .date(written.stored)
                        }
                    ), displayedComponents: read.hasTime ? [.date, .hourAndMinute] : .date)
                        .labelsHidden()
                } else {
                    Text(verbatim: stored)
                }
                Spacer(minLength: 0)
                Button {
                    Haptic.tap()
                    value = .empty
                } label: {
                    Image(systemName: "xmark.circle.fill").foregroundStyle(Color.pinkhaLabelSecondary)
                }
                .buttonStyle(.borderless)
                .accessibilityLabel("Clear date")
            }
        }
    }
}

/// Pill-style multi-select inline. Tapping a chip toggles it. We
/// stay flat (no presentation sheet) so the user keeps context with
/// the title field above.
private struct MultiSelectInline: View {
    let options: [String]
    @Binding var value: PropertyValueFfi

    var body: some View {
        WrappingRow {
            ForEach(options, id: \.self) { option in
                let isOn = selected.contains(option)
                Button {
                    Haptic.tap()
                    toggle(option)
                } label: {
                    HStack(spacing: 4) {
                        if isOn { Image(systemName: "checkmark").imageScale(.small) }
                        Text(verbatim: option)
                    }
                    .font(.pinkha(.subheadline).weight(isOn ? .semibold : .regular))
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(Color.primary.opacity(isOn ? 0.22 : 0.08), in: Capsule(style: .continuous))
                    .foregroundStyle(.primary)
                }
                .buttonStyle(.borderless)
                .accessibilityAddTraits(isOn ? .isSelected : [])
            }
        }
    }

    private var selected: [String] {
        if case .selectionMultiple(let options) = value { return options }
        return []
    }

    private func toggle(_ option: String) {
        let kept = selected.contains(option) ? selected.filter { $0 != option } : selected + [option]
        value = kept.isEmpty ? .empty : .selectionMultiple(kept)
    }
}
