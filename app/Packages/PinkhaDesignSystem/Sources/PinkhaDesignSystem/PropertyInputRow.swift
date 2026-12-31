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
    /// - Parameter optionActions: lets the options of a selection be edited.
    public init(property: PropertyFfi, value: Binding<PropertyValueFfi>, computedText: String? = nil,
                optionActions: OptionActions? = nil) {
        self.property = property; self._value = value; self.computedText = computedText
        self.optionActions = optionActions
    }
    public let property: PropertyFfi
    @Binding public var value: PropertyValueFfi
    private let computedText: String?
    private let optionActions: OptionActions?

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
        case .selection(let options), .selectionMultiple(let options):
            OptionPicker(property: property, options: options.including(value), value: $value, actions: optionActions)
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
                        .accentCalendar()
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

/// Every option of the column as a pill: a tap ticks it, and a long press
/// edits it where the screen allows it.
private struct OptionPicker: View {
    let property: PropertyFfi
    let options: [String]
    @Binding var value: PropertyValueFfi
    let actions: OptionActions?
    @State private var draft: OptionDraft?

    var body: some View {
        WrappingRow {
            ForEach(options, id: \.self) { option in
                let isOn = selected.contains(option)
                // Gestures, not a button with a context menu: a list row
                // shows one menu for all of its content, the first pill's.
                OptionPill(option, color: property.color(of: option), isTicked: isOn)
                    .opacity(isOn || selected.isEmpty ? 1 : 0.75)
                    .contentShape(Capsule())
                    .onTapGesture {
                        Haptic.tap()
                        toggle(option)
                    }
                    .onLongPressGesture(minimumDuration: 0.4) { edit(option) }
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(Text(verbatim: option))
                    .accessibilityAddTraits(isOn ? [.isButton, .isSelected] : .isButton)
                    .accessibilityAction { toggle(option) }
                    .accessibilityActions {
                        if actions != nil { Button("Edit option") { edit(option) } }
                    }
            }
            if actions != nil {
                Button { draft = OptionDraft(option: nil) } label: {
                    Image(systemName: "plus")
                        .font(.pinkha(.subheadline).weight(.medium))
                        .foregroundStyle(Color(uiColor: .label))
                        .padding(.horizontal, 12)
                        .padding(.vertical, 7)
                        .overlay(Capsule(style: .continuous).strokeBorder(Color.primary.opacity(0.35)))
                        .contentShape(Capsule())
                }
                .buttonStyle(.borderless)
                .accessibilityLabel("New option")
                .accessibilityIdentifier("new-option-\(property.name)")
            }
        }
        .sheet(item: $draft) { draft in
            if let actions { OptionEditorSheet(draft, others: options, actions: actions) }
        }
    }

    private func edit(_ option: String) {
        guard actions != nil else { return }
        Haptic.soft()
        draft = OptionDraft(option: option, color: property.color(of: option))
    }

    private var selected: [String] {
        switch value {
        case .selection(let option?): [option]
        case .selectionMultiple(let options): options
        default: []
        }
    }

    private func toggle(_ option: String) {
        let isOn = selected.contains(option)
        if case .selection = property.propertyType {
            value = isOn ? .empty : .selection(option)
        } else {
            let kept = isOn ? selected.filter { $0 != option } : selected + [option]
            value = kept.isEmpty ? .empty : .selectionMultiple(kept)
        }
    }
}
