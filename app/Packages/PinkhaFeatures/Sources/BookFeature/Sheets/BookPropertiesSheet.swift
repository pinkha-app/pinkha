import SwiftUI
import PinkhaFFI
import PinkhaCore
import PinkhaDesignSystem

/// Sheet to manage properties (columns) : add, rename, delete, choose
/// which one drives the active view's group-by. Mirror of the Notion
/// "Properties" panel.
public struct BookPropertiesSheet: View {
    @Bindable var vm: BookViewModel
    @Environment(\.dismiss) private var dismiss
    @State private var showAddColumn = false

    public var body: some View {
        NavigationStack {
            PinkhaList {
                Section {
                    ForEach(vm.properties) { prop in
                        PropertyRow(prop: prop, vm: vm)
                    }
                    .onDelete { idx in
                        for i in idx {
                            let prop = vm.properties[i]
                            if case .title = prop.propertyType { continue }
                            vm.deleteProperty(id: prop.id)
                        }
                    }
                    .onMove { vm.moveProperties(from: $0, to: $1) }
                    .moveDisabled(vm.locked)
                } header: {
                    Text("Columns")
                } footer: {
                    Text("Tap a column to rename it. Hold and drag it to change the order, in the book and in its leaves. The Title can’t be deleted.")
                }

                LeafDisplaySection(vm: vm)

                if !dateProperties.isEmpty {
                    Section {
                        Picker("Source column", selection: publishedAtSourceBinding) {
                            Text("None").tag(String?.none)
                            ForEach(dateProperties) { prop in
                                Text(prop.name).tag(Optional(prop.id))
                            }
                        }
                    } header: {
                        Text("Publish date")
                    } footer: {
                        Text("Rows take their publish date from this date column — sorting by Published follows it, and editing a date re-dates the row. None: publish dates follow the creation date.")
                    }
                }

                Section {
                    Picker("Group by", selection: groupByBinding) {
                        Text("None").tag(String?.none)
                        ForEach(groupableProperties) { prop in
                            Text(prop.name).tag(Optional(prop.id))
                        }
                    }
                } header: {
                    Text("Grouping")
                } footer: {
                    Text("List, Board and Gallery views are split by this property.")
                }

                BookChainSection(vm: vm)
            }
            .tint(.primary)
            .scrollDismissesKeyboard(.interactively)
            .onAppear(perform: vm.loadBookLinks)
            .navigationTitle("Properties")
            .navigationSubtitle(vm.shownTitle)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { dismiss() }.macGlassButton().tint(.primary)
                }
                ToolbarItem(placement: .primaryAction) {
                    Button { showAddColumn = true } label: {
                        Image(systemName: "plus")
                    }
                    .tint(.primary)
                }
            }
            .sheet(isPresented: $showAddColumn) {
                AddColumnSheet { name, type in
                    vm.addProperty(name: name, type: type)
                    showAddColumn = false
                } onCancel: { showAddColumn = false }
            }
        }
        .pinkhaSoftScrollEdges()
    }

    private var dateProperties: [PropertyFfi] {
        vm.properties.filter { prop in
            if case .date = prop.propertyType { return true }
            return false
        }
    }

    private var publishedAtSourceBinding: Binding<String?> {
        Binding(
            get: { vm.publishedAtSource },
            set: { vm.setPublishedAtSource(propertyId: $0) }
        )
    }

    private var groupableProperties: [PropertyFfi] {
        vm.properties.filter { prop in
            switch prop.propertyType {
            case .selection, .selectionMultiple, .checkbox, .text:
                return true
            default:
                return false
            }
        }
    }

    private var groupByBinding: Binding<String?> {
        Binding(
            get: { vm.groupByPropertyId },
            set: { vm.setGroupBy(propertyId: $0) }
        )
    }
}

/// Which columns the leaves of the book show under their title.
private struct LeafDisplaySection: View {
    @Bindable var vm: BookViewModel

    private var columns: [PropertyFfi] { vm.properties.filter { $0.propertyType != .title } }

    var body: some View {
        Section {
            Toggle("Show properties in leaves", isOn: Binding(
                get: { !vm.hidesPropertiesInLeaves },
                set: { vm.setHidesPropertiesInLeaves(!$0) }))
                .accessibilityIdentifier("show-properties-in-leaves")
                .accentSwitch()
            if !vm.hidesPropertiesInLeaves {
                ForEach(columns) { column in
                    Picker(selection: Binding(
                        get: { column.inLeaf },
                        set: { vm.setProperty(id: column.id, inLeaf: $0) })) {
                        Text("Always").tag(ShownInLeafFfi.always)
                        Text("When filled").tag(ShownInLeafFfi.whenFilled)
                        Text("Never").tag(ShownInLeafFfi.never)
                    } label: {
                        HStack(spacing: 10) {
                            PropertyIcon(column.propertyType)
                            Text(verbatim: column.name).font(.pinkha(.body))
                        }
                    }
                    .tint(.primary)
                    .accessibilityIdentifier("in-leaf-\(column.name)")
                }
            }
        } header: {
            Text("In leaves")
        } footer: {
            Text("What a leaf of this book shows under its title. The other properties stay one tap away, behind “more”.")
        }
        .disabled(vm.locked)
    }
}

private struct PropertyRow: View {
    let prop: PropertyFfi
    @Bindable var vm: BookViewModel
    @State private var showRename = false
    @State private var renameDraft = ""

    public var body: some View {
        HStack(spacing: 10) {
            PropertyIcon(prop.propertyType)
            Text(prop.name)
                .font(.pinkha(.body))
            Spacer(minLength: 4)
            if case .title = prop.propertyType {
                Text("Title")
                    .font(.pinkha(.caption))
                    .foregroundStyle(.tertiary)
            }
            // A link of its own, beside the name: a tap on the row renames.
            NavigationLink {
                ColumnInfoView(property: prop, vm: vm)
            } label: {
                Image(systemName: "info.circle")
                    .foregroundStyle(.secondary)
            }
            .buttonStyle(.pinkhaPress)
            .fixedSize()
            .accessibilityLabel("Column info")
            Image(systemName: "line.3.horizontal")
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
        }
        .contentShape(Rectangle())
        .onTapGesture {
            renameDraft = prop.name
            showRename = true
        }
        .alert("Rename column", isPresented: $showRename) {
            TextField("Name", text: $renameDraft)
            Button("Rename") {
                let n = renameDraft.trimmingCharacters(in: .whitespaces)
                if !n.isEmpty { vm.renameProperty(id: prop.id, newName: n) }
            }
            Button("Cancel", role: .cancel) {}
        }
    }
}
