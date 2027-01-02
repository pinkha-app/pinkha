import SwiftUI
import PinkhaFFI
import PinkhaCore
import PinkhaDesignSystem
import LeafFeature

// ── Book table view ───────────────────────────────────────────────────────
//
// Notion-inspired layout:
//   • First column is always "Name" (Title type) — the row name + doc link.
//   • Clicking the ↗ icon inside the Name cell opens LeafView.
//   • Subsequent columns are user-defined metadata properties.
//
// Used by `BookView` when the active view's type is `.table`. The
// surrounding chrome (header / toolbar / nav-title) belongs to
// `BookView` — this component only renders the grid.

public struct BookTableView: View {
    @Bindable var vm: BookViewModel
    let api: PinkhaApi
    let onDisappear: () -> Void

    @State private var showAddColumn = false
    @State private var infoProperty: PropertyFfi?

    // ── Column widths ─────────────────────────────────────────────────────────

    private func columnWidth(for type: PropertyTypeFfi) -> CGFloat {
        switch type {
        case .title:    return 240
        case .text:     return 160
        case .number:   return 100
        case .checkbox: return 64
        case .date:     return 130
        case .url:      return 180
        default:        return 130
        }
    }

    private var tableWidth: CGFloat {
        vm.properties.reduce(0) { $0 + columnWidth(for: $1.propertyType) } + 48
    }

    // ── Body ──────────────────────────────────────────────────────────────────

    public var body: some View {
        ScrollView([.horizontal, .vertical], showsIndicators: true) {
            // Lazy: a plain VStack materialised every row of the book up
            // front, so opening a large imported database built thousands of
            // row views before the first one could be drawn.
            LazyVStack(alignment: .leading, spacing: 0, pinnedViews: []) {
                headerRow
                Divider()
                ForEach($vm.entries) { $entry in
                    EntryRowView(
                        entry: $entry,
                        properties: vm.properties,
                        pageDocId: vm.leafId(for: entry),
                        api: api,
                        columnWidth: columnWidth,
                        onUpdate: { propId, value in
                            vm.updateCell(entryId: entry.id, propertyId: propId, value: value)
                        },
                        onDelete: { vm.deleteEntry(id: entry.id) },
                        onDisappear: onDisappear
                    )
                    Divider().padding(.leading, 8)
                }
                addRowButton
            }
            .frame(minWidth: tableWidth, alignment: .leading)
        }
        .sheet(isPresented: $showAddColumn) {
            AddColumnSheet { name, type in
                vm.addProperty(name: name, type: type)
                showAddColumn = false
            } onCancel: {
                showAddColumn = false
            }
        }
        .sheet(item: $infoProperty) { prop in
            NavigationStack {
                ColumnInfoView(property: prop, vm: vm)
                    .toolbar {
                        ToolbarItem(placement: .confirmationAction) {
                            Button("Done") { infoProperty = nil }.macGlassButton().tint(.primary)
                        }
                    }
            }
            .presentationDetents([.medium, .large])
        }
    }

    // ── Header row ────────────────────────────────────────────────────────────

    private var headerRow: some View {
        HStack(spacing: 0) {
            ForEach(vm.properties) { prop in
                PropertyHeaderCell(
                    name: prop.name,
                    icon: prop.propertyType.icon,
                    width: columnWidth(for: prop.propertyType),
                    isDeletable: !(prop.propertyType == .title),
                    sortDirection: vm.activeSort?.propertyId == prop.id
                        ? (vm.activeSort!.ascending ? .ascending : .descending)
                        : nil,
                    onRename: { vm.renameProperty(id: prop.id, newName: $0) },
                    onShowInfo: { infoProperty = prop },
                    onDelete: { vm.deleteProperty(id: prop.id) },
                    onTapSort: { vm.cycleSort(propertyId: prop.id) }
                )
            }
            Button { showAddColumn = true } label: {
                Image(systemName: "plus")
                    .font(.pinkha(.caption).weight(.semibold))
                    .foregroundStyle(.secondary)
                    .frame(width: 48, height: 40)
                    .contentShape(Rectangle())
            }
        }
        .frame(height: 40)
        .background(Color.pinkhaGrouped)
    }

    private var addRowButton: some View {
        Button { vm.addEntry() } label: {
            HStack(spacing: 6) {
                Image(systemName: "plus")
                    .font(.pinkha(.subheadline).weight(.medium))
                Text("New row")
                    .font(.pinkha(.subheadline))
            }
            .foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 14)
            .padding(.vertical, 11)
        }
    }
}

// ── Column header ─────────────────────────────────────────────────────────────

private struct PropertyHeaderCell: View {
    enum SortDirection { case ascending, descending }

    @Environment(AppSettings.self) private var settings
    let name: String
    let icon: String
    let width: CGFloat
    let isDeletable: Bool
    /// `nil` = no sort on this column. Drives the arrow indicator on the
    /// right side of the cell.
    let sortDirection: SortDirection?
    let onRename: (String) -> Void
    let onShowInfo: () -> Void
    let onDelete: () -> Void
    /// Tap on the cell body (outside the context menu / rename popover)
    /// cycles the sort on this column via the VM.
    let onTapSort: () -> Void

    @State private var showRename = false
    @State private var renameDraft = ""

    public var body: some View {
        Button(action: onTapSort) {
            HStack(spacing: 4) {
                Image(systemName: icon)
                    .font(.pinkha(.caption2))
                    .foregroundStyle(.secondary)
                Text(name)
                    .font(.pinkha(.caption).weight(.semibold))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                Spacer(minLength: 0)
                if let dir = sortDirection {
                    Image(systemName: dir == .ascending
                          ? "arrow.up"
                          : "arrow.down")
                        .font(.pinkha(.caption2).weight(.semibold))
                        .foregroundStyle(settings.accentColor)
                }
            }
            .padding(.horizontal, 10)
            .frame(width: width, height: 40, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.pinkhaRowPress)
        .overlay(alignment: .trailing) {
            Rectangle().frame(width: 0.5).foregroundStyle(.separator)
        }
        .contextMenu {
            Button { renameDraft = name; showRename = true } label: {
                Label("Rename", systemImage: "pencil")
            }
            Button(action: onShowInfo) {
                Label("Column info", systemImage: "info.circle")
            }
            if isDeletable {
                Divider()
                Button(role: .destructive, action: onDelete) {
                    Label("Delete column", systemImage: "trash")
                }
                .tint(.red)
            }
        }
        .alert("Rename column", isPresented: $showRename) {
            TextField("Name", text: $renameDraft)
            Button("Rename") {
                let n = renameDraft.trimmingCharacters(in: .whitespaces)
                if !n.isEmpty { onRename(n) }
            }
            Button("Cancel", role: .cancel) {}
        }
    }
}

// ── Entry row ─────────────────────────────────────────────────────────────────

private struct EntryRowView: View {
    @Binding var entry: EntryFfi
    let properties: [PropertyFfi]
    let pageDocId: String?
    let api: PinkhaApi
    let columnWidth: (PropertyTypeFfi) -> CGFloat
    let onUpdate: (String, PropertyValueFfi) -> Void
    let onDelete: () -> Void
    let onDisappear: () -> Void

    @Environment(PinkhaStore.self) private var store

    public var body: some View {
        HStack(spacing: 0) {
            ForEach(properties) { prop in
                let binding = Binding<PropertyValueFfi>(
                    get: { entry.values[prop.id] ?? .empty },
                    set: { newVal in
                        entry.values[prop.id] = newVal
                        onUpdate(prop.id, newVal)
                    }
                )
                if case .title = prop.propertyType {
                    // Name/Title cell: editable name + open-doc navigation
                    TitleCell(
                        value: binding,
                        leafId: pageDocId,
                        api: api,
                        width: columnWidth(.title),
                        onDisappear: onDisappear
                    )
                } else {
                    CellView(
                        value: binding,
                        property: prop,
                        width: columnWidth(prop.propertyType)
                    )
                }
            }
        }
        .frame(minHeight: 44)
        .contentShape(Rectangle())
        .contextMenu {
            // Same Pin/Unpin treatment as `BookListView`'s rows :
            // when the row is backed by a leaf, surfacing it in
            // the home view's PINNED section is one tap away.
            if let leafId = pageDocId,
               let doc = store.allLeaves.first(where: { $0.id == leafId }) {
                Button {
                    withAnimation {
                        let isPinned = (doc.pinnedAt ?? "").isEmpty == false
                        store.setLeafPinned(leafId: leafId, pinned: !isPinned)
                    }
                } label: {
                    if (doc.pinnedAt ?? "").isEmpty {
                        Label("Pin", systemImage: "pin")
                    } else {
                        Label("Unpin", systemImage: "pin.slash")
                    }
                }
                .tint(.primary)
                Divider()
            }
            Button(role: .destructive, action: onDelete) {
                Label("Delete row", systemImage: "trash")
            }
            .tint(.red)
        }
    }
}

// ── Title cell (Name column) ──────────────────────────────────────────────────
// Editable row name on the left + ↗ arrow to open the linked leaf.

private struct TitleCell: View {
    @Binding var value: PropertyValueFfi
    let leafId: String?
    let api: PinkhaApi
    let width: CGFloat
    let onDisappear: () -> Void
    @Environment(\.leafPageOrder) private var pageOrder

    @State private var draft = ""
    @FocusState private var focused: Bool

    public var body: some View {
        HStack(spacing: 0) {
            TextField("Untitled", text: $draft)
                .font(.pinkha(.body).weight(.medium))
                .focused($focused)
                .padding(.leading, 10)
                .padding(.trailing, 4)
                .frame(minHeight: 44)
                .onAppear { draft = value.displayText }
                .onChange(of: value) { _, v in if !focused { draft = v.displayText } }
                .onChange(of: focused) { _, isFocused in
                    guard !isFocused else { return }
                    let spans = draft.isEmpty ? [] : [InlineTextFfi(content: draft, styles: [])]
                    let newVal = PropertyValueFfi.title(spans)
                    if newVal != value { value = newVal }
                }

            if let leafId {
                NavigationLink(destination: OpenedLeaf(
                    leafId: leafId,
                    api: api,
                    bookOrder: pageOrder,
                    onDisappear: onDisappear
                )) {
                    Image(systemName: "arrow.up.right.square")
                        .font(.pinkha(.callout))
                        .foregroundStyle(.secondary)
                        .frame(width: 36, height: 44)
                }
                .buttonStyle(.pinkhaPress)
                // An image alone tells VoiceOver nothing.
                .accessibilityLabel("Open leaf")
                .accessibilityIdentifier("book-row-open")
            } else {
                Spacer().frame(width: 36)
            }
        }
        .frame(width: width)
        .overlay(alignment: .trailing) {
            Rectangle().frame(width: 0.5).foregroundStyle(.separator)
        }
    }
}

// ── Generic cell ──────────────────────────────────────────────────────────────

private struct CellView: View {
    @Binding var value: PropertyValueFfi
    let property: PropertyFfi
    let width: CGFloat

    public var body: some View {
        Group {
            switch property.propertyType {
            case .checkbox:
                CheckboxCell(value: $value).frame(width: width)
            case .text:
                TextCell(value: $value).frame(width: width)
            case .number:
                NumberCell(value: $value).frame(width: width)
            case .url:
                UrlCell(value: $value).frame(width: width)
            case .selection(let options):
                SelectionCell(value: $value, property: property, options: options).frame(width: width)
            case .selectionMultiple(let options):
                MultiSelectCell(value: $value, property: property, options: options).frame(width: width)
            case .date:
                DateCell(value: $value).frame(width: width)
            default:
                ReadOnlyCell(text: value.displayText).frame(width: width)
            }
        }
        .overlay(alignment: .trailing) {
            Rectangle().frame(width: 0.5).foregroundStyle(.separator)
        }
    }
}

// ── Cell types ────────────────────────────────────────────────────────────────

private struct CheckboxCell: View {
    @Binding var value: PropertyValueFfi
    var isOn: Bool { if case .checkbox(let b) = value { return b }; return false }

    public var body: some View {
        Toggle("", isOn: Binding(get: { isOn }, set: { value = .checkbox($0) }))
            .labelsHidden()
            .accentSwitch()
            .padding(.horizontal, 10)
            .frame(minHeight: 44)
    }
}

private struct TextCell: View {
    @Binding var value: PropertyValueFfi
    @State private var draft = ""
    @FocusState private var focused: Bool

    public var body: some View {
        TextField("", text: $draft)
            .focused($focused)
            .padding(.horizontal, 10)
            .frame(minHeight: 44, alignment: .leading)
            .onAppear { draft = value.displayText }
            .onChange(of: value) { _, v in if !focused { draft = v.displayText } }
            .onChange(of: focused) { _, f in
                guard !f else { return }
                let newVal = PropertyValueFfi.text(draft)
                if newVal != value { value = newVal }
            }
    }
}

private struct NumberCell: View {
    @Binding var value: PropertyValueFfi
    @State private var draft = ""
    @FocusState private var focused: Bool
    private var num: Double? { if case .number(let n) = value { return n }; return nil }

    public var body: some View {
        TextField("", text: $draft)
            .keyboardType(.decimalPad)
            .multilineTextAlignment(.trailing)
            .focused($focused)
            .padding(.horizontal, 10)
            .frame(minHeight: 44, alignment: .leading)
            .onAppear { draft = num.map { $0.formatted() } ?? "" }
            .onChange(of: value) { _, _ in if !focused { draft = num.map { $0.formatted() } ?? "" } }
            .onChange(of: focused) { _, f in
                guard !f else { return }
                if draft.isEmpty { if value != .empty { value = .empty } }
                else if let n = Double(draft) { let v = PropertyValueFfi.number(n); if v != value { value = v } }
            }
    }
}

private struct ReadOnlyCell: View {
    let text: String
    public var body: some View {
        Text(text.isEmpty ? "—" : text)
            .foregroundStyle(text.isEmpty ? .tertiary : .primary)
            .lineLimit(1)
            .padding(.horizontal, 10)
            .frame(minHeight: 44, alignment: .leading)
    }
}

// ── Selection / multi-select cells ────────────────────────────────────────────

private struct SelectionCell: View {
    @Binding var value: PropertyValueFfi
    let property: PropertyFfi
    let options: [String]
    @State private var showPicker = false

    private var selected: String? {
        guard case .selection(let s) = value else { return nil }
        return s
    }

    public var body: some View {
        Button { showPicker = true } label: {
            HStack(spacing: 0) {
                if let s = selected { OptionPill(s, color: property.color(of: s), size: .small).lineLimit(1) } else { Color.clear }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 10)
            .frame(minHeight: 44, alignment: .leading)
            // Hit zone = whole cell rectangle, not just the chip.
            // Without this only the chip pixels (or nothing, when
            // there's no selection yet) trigger the picker.
            .contentShape(Rectangle())
        }
        .buttonStyle(.pinkhaRowPress)
        .sheet(isPresented: $showPicker) {
            SelectionPickerSheet(property: property, options: options, selected: selected) { pick in
                value = .selection(pick)
                showPicker = false
            }
            .presentationDetents([.medium, .large])
        }
    }
}

private struct MultiSelectCell: View {
    @Binding var value: PropertyValueFfi
    let property: PropertyFfi
    let options: [String]
    @State private var showPicker = false

    private var selected: [String] {
        guard case .selectionMultiple(let s) = value else { return [] }
        return s
    }

    public var body: some View {
        Button { showPicker = true } label: {
            if selected.isEmpty {
                Color.clear
                    .frame(maxWidth: .infinity, minHeight: 44)
                    .padding(.horizontal, 10)
            } else {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 4) {
                        ForEach(selected, id: \.self) { OptionPill($0, color: property.color(of: $0), size: .small).lineLimit(1) }
                    }
                    .padding(.horizontal, 10)
                }
                .frame(minHeight: 44)
            }
        }
        .buttonStyle(.pinkhaRowPress)
        .sheet(isPresented: $showPicker) {
            MultiSelectPickerSheet(property: property, options: options, selected: selected) { picks in
                value = .selectionMultiple(picks)
                showPicker = false
            }
            .presentationDetents([.medium, .large])
        }
    }
}

private struct DateCell: View {
    @Binding var value: PropertyValueFfi
    @State private var showPicker = false

    private var stored: String {
        guard case .date(let stored) = value else { return "" }
        return stored
    }

    public var body: some View {
        let date = PropertyDate(stored: stored)
        Button { showPicker = true } label: {
            Text(verbatim: date?.text() ?? stored)
                .foregroundStyle(.primary)
                .padding(.horizontal, 10)
                .frame(minHeight: 44, alignment: .leading)
        }
        .buttonStyle(.pinkhaRowPress)
        .sheet(isPresented: $showPicker) {
            DatePickerSheet(current: date) { picked in
                if picked != date { value = picked.map { .date($0.stored) } ?? .empty }
                showPicker = false
            }
            .presentationDetents([.medium])
        }
    }
}

// ── Picker sheets ─────────────────────────────────────────────────────────────

private struct SelectionPickerSheet: View {
    let property: PropertyFfi
    let options: [String]
    let selected: String?
    let onSelect: (String?) -> Void

    public var body: some View {
        NavigationStack {
            PinkhaList {
                if selected != nil {
                    Button(role: .destructive) { onSelect(nil) } label: {
                        Label("Clear", systemImage: "xmark.circle")
                    }
                    .tint(.red)
                }
                ForEach(options, id: \.self) { opt in
                    Button {
                        onSelect(opt)
                    } label: {
                        HStack {
                            OptionPill(opt, color: property.color(of: opt), size: .small).lineLimit(1)
                            Spacer()
                            if opt == selected {
                                Image(systemName: "checkmark").foregroundStyle(.tint)
                            }
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.pinkhaRowPress)
                }
            }
            .navigationTitle("Select")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { onSelect(selected) }.tint(.primary).macGlassButton()
                }
            }
        }
        .pinkhaSoftScrollEdges()
    }
}

private struct MultiSelectPickerSheet: View {
    let property: PropertyFfi
    let options: [String]
    let onDone: ([String]) -> Void
    @State private var current: Set<String>

    init(property: PropertyFfi, options: [String], selected: [String], onDone: @escaping ([String]) -> Void) {
        self.property = property
        self.options = options
        self.onDone = onDone
        self._current = State(initialValue: Set(selected))
    }

    public var body: some View {
        NavigationStack {
            PinkhaList {
                ForEach(options, id: \.self) { opt in
                    Button {
                        if current.contains(opt) { current.remove(opt) } else { current.insert(opt) }
                    } label: {
                        HStack {
                            OptionPill(opt, color: property.color(of: opt), size: .small).lineLimit(1)
                            Spacer()
                            if current.contains(opt) {
                                Image(systemName: "checkmark").foregroundStyle(.tint)
                            }
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.pinkhaRowPress)
                }
            }
            .navigationTitle("Select")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { onDone(Array(current)) }.tint(.primary).macGlassButton()
                }
            }
        }
        .pinkhaSoftScrollEdges()
    }
}

private struct DatePickerSheet: View {
    let onDone: (PropertyDate?) -> Void
    @State private var selected: PropertyDate
    @Environment(\.dismiss) private var dismiss
    private let hasInitial: Bool

    init(current: PropertyDate?, onDone: @escaping (PropertyDate?) -> Void) {
        self.onDone = onDone
        self.hasInitial = current != nil
        self._selected = State(initialValue: current ?? PropertyDate(day: .now))
    }

    public var body: some View {
        NavigationStack {
            PinkhaForm {
                DatePicker("Date", selection: $selected.date,
                           displayedComponents: selected.hasTime ? [.date, .hourAndMinute] : .date)
                    .datePickerStyle(.graphical)
                    .accentCalendar()
                if hasInitial {
                    Button(role: .destructive) { onDone(nil) } label: {
                        Label("Clear date", systemImage: "xmark.circle")
                    }
                    .tint(.red)
                }
            }
            .scrollDismissesKeyboard(.interactively)
            .navigationTitle("Pick a date")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }.tint(.primary).macGlassButton()
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { onDone(selected) }.tint(.primary).macGlassButton()
                }
            }
        }
        .pinkhaSoftScrollEdges()
    }
}

// ── URL cell ──────────────────────────────────────────────────────────────────

private struct UrlCell: View {
    @Binding var value: PropertyValueFfi
    @State private var draft = ""
    @FocusState private var focused: Bool
    @Environment(\.openURL) private var openURL

    private var urlString: String {
        if case .url(let s) = value { return s }
        return ""
    }

    public var body: some View {
        HStack(spacing: 0) {
            TextField("https://", text: $draft)
                .keyboardType(.URL)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .focused($focused)
                .padding(.leading, 10)
                .padding(.trailing, 4)
                .frame(minHeight: 44, alignment: .leading)
                .onAppear { draft = urlString }
                .onChange(of: value) { _, _ in if !focused { draft = urlString } }
                .onChange(of: focused) { _, f in
                    guard !f else { return }
                    let newVal: PropertyValueFfi = draft.isEmpty ? .empty : .url(draft)
                    if newVal != value { value = newVal }
                }

            if !urlString.isEmpty, let url = URL(string: urlString) {
                Button { openURL(url) } label: {
                    Image(systemName: "arrow.up.right.square")
                        .font(.pinkha(.callout))
                        .foregroundStyle(.secondary)
                        .frame(width: 36, height: 44)
                }
                .buttonStyle(.pinkhaPress)
            } else {
                Spacer().frame(width: 36)
            }
        }
    }
}

// ── Add-column sheet ──────────────────────────────────────────────────────────

public struct AddColumnSheet: View {
    let onAdd: (String, PropertyTypeFfi) -> Void
    let onCancel: () -> Void

    @State private var name = ""
    @State private var columnType: ColumnType = .text
    @State private var options: [String] = []
    @State private var newOption = ""

    enum ColumnType: String, CaseIterable, Identifiable {
        case text = "Text"
        case number = "Number"
        case checkbox = "Checkbox"
        case date = "Date"
        case url = "URL"
        case select = "Select"
        case multiSelect = "Multi-select"

        var id: String { rawValue }

        var icon: String {
            switch self {
            case .text:        return "text.alignleft"
            case .number:      return "number"
            case .checkbox:    return "checkmark.square"
            case .date:        return "calendar"
            case .url:         return "link"
            case .select:      return "list.bullet"
            case .multiSelect: return "list.bullet.indent"
            }
        }

        var needsOptions: Bool { self == .select || self == .multiSelect }

        func propertyType(options: [String]) -> PropertyTypeFfi {
            switch self {
            case .text:        return .text
            case .number:      return .number
            case .checkbox:    return .checkbox
            case .date:        return .date
            case .url:         return .url
            case .select:      return .selection(options)
            case .multiSelect: return .selectionMultiple(options)
            }
        }
    }

    public var body: some View {
        NavigationStack {
            PinkhaForm {
                Section {
                    TextField("Column name", text: $name)
                        .submitLabel(.done)
                }
                Section("Type") {
                    Picker("Type", selection: $columnType) {
                        ForEach(ColumnType.allCases) { t in
                            Label(t.rawValue, systemImage: t.icon).tag(t)
                        }
                    }
                    .pickerStyle(.navigationLink)
                }
                if columnType.needsOptions {
                    Section {
                        ForEach(options, id: \.self) { opt in
                            HStack {
                                OptionPill(opt, color: .none, size: .small).lineLimit(1)
                                Spacer()
                            }
                        }
                        .onDelete { options.remove(atOffsets: $0) }
                        HStack {
                            TextField("Add option…", text: $newOption)
                                .submitLabel(.done)
                                .onSubmit { Haptic.tap(); addOption() }
                            if !newOption.trimmingCharacters(in: .whitespaces).isEmpty {
                                Button(action: addOption) {
                                    Image(systemName: "plus.circle.fill")
                                        .foregroundStyle(.tint)
                                }
                                .buttonStyle(.pinkhaPress)
                            }
                        }
                    } header: {
                        Text("Options")
                    }
                }
            }
            .scrollDismissesKeyboard(.interactively)
            .navigationTitle("New column")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button { onCancel() } label: { Image(systemName: "xmark") }.macGlassButton()
                        .tint(.primary)
                        .accessibilityLabel("Cancel")
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button { commit() } label: { Image(systemName: "checkmark") }.tint(.primary).macGlassButton()
                        .accessibilityLabel("Add")
                        .disabled(name.trimmingCharacters(in: .whitespaces).isEmpty)
                }
            }
        }
        .presentationDetents([.medium, .large])
        .pinkhaSoftScrollEdges()
    }

    private func addOption() {
        let opt = newOption.trimmingCharacters(in: .whitespaces)
        guard !opt.isEmpty, !options.contains(opt) else { return }
        options.append(opt)
        newOption = ""
    }

    private func commit() {
        let n = name.trimmingCharacters(in: .whitespaces)
        guard !n.isEmpty else { return }
        onAdd(n, columnType.propertyType(options: options))
    }
}
