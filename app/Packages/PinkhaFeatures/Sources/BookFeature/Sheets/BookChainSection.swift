import SwiftUI
import PinkhaFFI
import PinkhaCore

/// The two entries that chain a book to others: turning past its last leaf
/// opens the next one, turning back from its first the previous one (#545).
struct BookChainSection: View {
    let vm: BookViewModel

    var body: some View {
        Section {
            entry("Next book", at: .next)
            entry("Previous book", at: .previous)
        } header: {
            Text("Reading order")
        } footer: {
            Text("Turning past the last leaf opens the next book. Turning back from the first leaf opens the previous one. Setting it here also sets it in the other book.")
        }
    }

    private func entry(_ label: LocalizedStringKey, at end: BookEnd) -> some View {
        NavigationLink {
            LinkedBookPicker(vm: vm, end: end, title: label)
        } label: {
            LabeledContent {
                if let book = vm.linkedBook(at: end) {
                    // The answer, not a hint: at full contrast.
                    Text(book.shownTitle).foregroundStyle(.primary)
                } else {
                    Text("No book")
                }
            } label: {
                Text(label)
            }
        }
    }
}

/// Every other book, and none.
///
/// A list of its own rather than a `Picker`: a choice may have to be
/// confirmed, or be refused, before anything changes. A `Picker` whose
/// selection does not change stays on its pushed list, and an alert of the
/// screen underneath does not show over it (seen under XCUITest). Here the
/// question comes up over the list, and « Cancel » leaves the reader on it.
private struct LinkedBookPicker: View {
    @Bindable var vm: BookViewModel
    let end: BookEnd
    let title: LocalizedStringKey
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        PinkhaList {
            Section {
                row(Text("No book"), id: nil)
                ForEach(vm.linkableBooks, id: \.id) { book in
                    row(Text(book.shownTitle), id: book.id)
                }
            } header: {
                linkedFrom
            }
        }
        .tint(.primary)
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .onChange(of: vm.linkedBookId(at: end)) { dismiss() }
        .alert(
            "Replace this link?",
            isPresented: isPresent($vm.linkReplacement),
            presenting: vm.linkReplacement
        ) { replacement in
            Button("Replace") { vm.confirm(replacement) }
            Button("Cancel", role: .cancel) {}
        } message: { replacement in
            Text(announcement(of: replacement))
        }
        .alert(
            "This link would make a loop",
            isPresented: isPresent($vm.linkLoop),
            presenting: vm.linkLoop
        ) { _ in
            Button("OK", role: .cancel) {}
        } message: { loop in
            Text("“\(loop.leading)” already leads to “\(loop.reached)”: reading on would come back to where it started.")
        }
        .errorAlert(message: $vm.errorMessage)
    }

    /// The book being linked, which this list leaves out: without its name
    /// the reader has to walk back to remember where they are. It reads as
    /// one sentence with the row they pick.
    private var linkedFrom: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(vm.shownTitle)
                .font(.pinkha(.title2).weight(.bold))
            Text(end == .next ? "is followed by" : "comes after")
                .font(.pinkha(.body))
        }
        .foregroundStyle(.primary)
        .textCase(nil)
        .padding(.bottom, 8)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
        .accessibilityIdentifier("linked-from")
    }

    private func row(_ name: Text, id: String?) -> some View {
        let isChosen = vm.linkedBookId(at: end) == id
        return Button {
            Haptic.tap()
            vm.chooseLinkedBook(id, at: end)
        } label: {
            HStack {
                name
                Spacer(minLength: 8)
                if isChosen {
                    Image(systemName: "checkmark").fontWeight(.semibold)
                }
            }
            .contentShape(Rectangle())
        }
        .tint(.primary)
        .accessibilityAddTraits(isChosen ? .isSelected : [])
    }

    private func announcement(of replacement: BookLinkReplacement) -> String {
        replacement.replaced
            .map { String(localized: "“\($0.first.shownTitle)” is followed by “\($0.second.shownTitle)” now. That link will be removed.") }
            .joined(separator: "\n\n")
    }

    private func isPresent<Value>(_ value: Binding<Value?>) -> Binding<Bool> {
        Binding(
            get: { value.wrappedValue != nil },
            set: { if !$0 { value.wrappedValue = nil } })
    }
}
