import SwiftUI
import PinkhaCore
import PinkhaFFI

/// The two conflicts a vault leaf can meet (PHASE-2-VAULT-APP § 4), on the
/// editor. Neutral styling, system colours: both follow dark mode.
///
/// - The editor-versus-disk race (§ 4.3): a save refused because the file
///   changed elsewhere. An alert: « Keep both » (the default, also what
///   dismissing means) or « Use the other version ».
/// - iCloud's conflict versions (§ 4.2): a discreet pill at the bottom —
///   never a modal at launch, as Apple's guide asks — opening the sheet.
struct LeafConflictModifier: ViewModifier {
    @Bindable var vm: LeafViewModel
    let store: PinkhaStore
    @State private var showingVersions = false

    func body(content: Content) -> some View {
        content
            .overlay(alignment: .bottom) {
                if store.conflictedLeafIds.contains(vm.leafId) {
                    Button {
                        showingVersions = true
                    } label: {
                        Label("This leaf has other versions", systemImage: "square.on.square.dashed")
                            .font(.pinkha(.subheadline).weight(.medium))
                            .padding(.horizontal, 16)
                            .padding(.vertical, 10)
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(.primary)
                    .glassEffect(.regular.interactive(), in: Capsule(style: .continuous))
                    .padding(.bottom, 72)
                    .accessibilityHint(Text("Choose which version to keep"))
                }
            }
            .task(id: vm.leafId) {
                // A walk reuses iCloud's last answer for an unchanged file;
                // opening the leaf asks again (PHASE-2-VAULT-APP § 3.7).
                store.recheckVaultLeaf(vm.leafId)
            }
            .sheet(isPresented: $showingVersions) {
                VaultConflictSheet(leafId: vm.leafId) {
                    vm.reloadDiscardingEdits()
                }
                .environment(store)
            }
            .alert(
                "This leaf changed elsewhere",
                isPresented: Binding(
                    get: { vm.conflict != nil },
                    // Dismissed without a choice: keep both, nothing lost (§ 9, risk 8).
                    set: { if !$0, vm.conflict != nil { keepBoth() } })
            ) {
                Button("Keep both", role: .cancel) { keepBoth() }
                Button("Use the other version", role: .destructive) { vm.useVersionOnDisk() }
            } message: {
                Text("It was changed in another app or on another device while you were editing, so nothing was saved. « Keep both » saves your version as a new leaf beside it.")
            }
    }

    private func keepBoth() {
        guard vm.conflict != nil else { return }
        vm.keepBothAfterConflict(suffix: String(localized: "my version"))
        store.load()
    }
}
