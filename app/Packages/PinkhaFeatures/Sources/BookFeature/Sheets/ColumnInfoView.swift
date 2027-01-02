import SwiftUI
import PinkhaFFI
import PinkhaCore
import PinkhaDesignSystem

/// What one column of a book holds: its kind, how many rows fill it, and —
/// by kind — its total, its span of dates or its count per option. Rust
/// computes all of it (`column_summary`); this view only lays it out.
struct ColumnInfoView: View {
    let property: PropertyFfi
    @Bindable var vm: BookViewModel
    @State private var summary: ColumnSummaryFfi?
    @State private var draft: OptionDraft?

    var body: some View {
        PinkhaList {
            Section {
                // Not a `Label`: inside `LabeledContent` the list measured
                // it as a row several times its height at default text sizes.
                LabeledContent("Kind") {
                    HStack(spacing: 6) {
                        Image(systemName: property.propertyType.icon)
                        Text(property.propertyType.kindName)
                    }
                }
            }
            if let summary {
                Section {
                    LabeledContent("Rows", value: Int(summary.rows), format: .number)
                    if let filled = summary.filled {
                        LabeledContent("Filled", value: Int(filled), format: .number)
                        LabeledContent("Empty", value: Int(summary.rows) - min(Int(filled), Int(summary.rows)),
                                       format: .number)
                    }
                    if let checked = summary.checked {
                        LabeledContent("Checked", value: Int(checked), format: .number)
                    }
                }
                numbers(summary)
                dates(summary)
                options(summary)
            }
        }
        .tint(.primary)
        .navigationTitle(property.name)
        .navigationBarTitleDisplayMode(.inline)
        .sheet(item: $draft) { draft in
            OptionEditorSheet(draft, others: summary?.options.map(\.name) ?? [],
                              actions: vm.optionActions(for: property.id))
        }
        .onChange(of: property) { summary = vm.columnSummary(propertyId: property.id) }
        .task(id: vm.entries.count) { summary = vm.columnSummary(propertyId: property.id) }
    }

    @ViewBuilder
    private func numbers(_ summary: ColumnSummaryFfi) -> some View {
        if let sum = summary.sum, let average = summary.average,
           let minimum = summary.minimum, let maximum = summary.maximum {
            Section("Values") {
                LabeledContent("Sum", value: sum, format: .number)
                LabeledContent("Average", value: average, format: .number.precision(.fractionLength(0...2)))
                LabeledContent("Smallest", value: minimum, format: .number)
                LabeledContent("Largest", value: maximum, format: .number)
            }
        }
    }

    @ViewBuilder
    private func dates(_ summary: ColumnSummaryFfi) -> some View {
        if let earliest = summary.earliest, let latest = summary.latest {
            Section("Dates") {
                LabeledContent("Earliest", value: Self.readable(earliest))
                LabeledContent("Latest", value: Self.readable(latest))
            }
        }
    }

    private var isSelection: Bool {
        switch property.propertyType {
        case .selection, .selectionMultiple: true
        default: false
        }
    }

    @ViewBuilder
    private func options(_ summary: ColumnSummaryFfi) -> some View {
        if isSelection {
            Section {
                ForEach(summary.options, id: \.name) { option in
                    let color = property.color(of: option.name)
                    Button { draft = OptionDraft(option: option.name, color: color) } label: {
                        LabeledContent {
                            Text(Int(option.count), format: .number)
                        } label: {
                            OptionPill(option.name, color: color)
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.pinkhaRowPress)
                }
                Button("New option", systemImage: "plus") { draft = OptionDraft(option: nil) }
                    .tint(.primary)
            } header: {
                Text("Options")
            } footer: {
                Text("Tap an option to rename it, change its color or delete it.")
            }
            .disabled(vm.locked)
        }
    }

    /// A stored date, as the reader writes dates; the stored text itself
    /// when it is not one Pinkha can read.
    private static func readable(_ iso: String) -> String {
        guard let date = parsePinkhaDate(iso) else { return iso }
        return date.formatted(date: .abbreviated, time: iso.count > 10 ? .shortened : .omitted)
    }
}

extension PropertyTypeFfi {
    /// The kind's name, as the « New column » sheet calls it.
    var kindName: LocalizedStringKey {
        switch self {
        case .title:             "Title"
        case .text:              "Text"
        case .number:            "Number"
        case .date:              "Date"
        case .checkbox:          "Checkbox"
        case .url:               "URL"
        case .selection:         "Selection"
        case .selectionMultiple: "Multi-select"
        case .relation:          "Relation"
        case .rollup:            "Rollup"
        }
    }
}
