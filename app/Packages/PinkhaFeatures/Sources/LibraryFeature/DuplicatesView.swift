import SwiftUI
import PinkhaCore
import PinkhaFFI

// ── Duplicates (PRO-236) ─────────────────────────────────────────────────────
//
// Before PRO-235, every Notion re-import created its pages and books again.
// Rust finds the copies by title AND content (`find_duplicates`); this view
// shows them, lets the user pick the copy to keep in each group, and sends
// the others to the Compost — never a purge, and only after a confirmation.

/// What the user decided, group by group. Pure: tested on its own.
public struct DuplicatePlan: Equatable {
    /// Group key → id of the copy to keep. A group missing here is left alone.
    public var keep: [String: String] = [:]

    public init() {}

    /// A group's stable key: its first member's id as Rust ranked it.
    public static func key(of group: DuplicateGroupFfi) -> String {
        group.members.first?.id ?? group.title
    }

    /// By default every exact group is included, keeping the copy Rust
    /// ranked first. Near groups are left out: only the user can tell
    /// whether the blocks that differ matter.
    public static func defaults(for groups: [DuplicateGroupFfi]) -> DuplicatePlan {
        var plan = DuplicatePlan()
        for group in groups {
            if let first = group.members.first { plan.keep[key(of: group)] = first.id }
        }
        return plan
    }

    /// The ids leaving for the Compost in one group; empty if it is skipped.
    public func discards(in group: DuplicateGroupFfi) -> [String] {
        guard let kept = keep[Self.key(of: group)] else { return [] }
        return group.members.map(\.id).filter { $0 != kept }
    }

    /// How many copies the whole plan composts.
    public func count(in groups: [DuplicateGroupFfi]) -> Int {
        groups.reduce(0) { $0 + discards(in: $1).count }
    }
}

public struct DuplicatesView: View {
    public init() {}

    @Environment(PinkhaStore.self) private var store: PinkhaStore?
    @Environment(\.dismiss) private var dismiss

    @State private var report: DuplicateReportFfi?
    @State private var plan = DuplicatePlan()
    @State private var loadError: String?
    @State private var confirming = false
    @State private var working = false
    @State private var composted: Int?

    private var allGroups: [DuplicateGroupFfi] {
        (report?.books ?? []) + (report?.leaves ?? []) + (report?.nearLeaves ?? [])
    }

    public var body: some View {
        NavigationStack {
            content
                .pinkhaPaper()
                .navigationTitle("Duplicates")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Close") { dismiss() }.tint(.primary).macGlassButton()
                    }
                }
                .safeAreaInset(edge: .bottom) { compostButton }
                .confirmationDialog(
                    "Send ^[\(plan.count(in: allGroups)) copy](inflect: true) to the Compost?",
                    isPresented: $confirming,
                    titleVisibility: .visible
                ) {
                    Button("Send to Compost", role: .destructive) { apply() }
                    Button("Cancel", role: .cancel) {}
                } message: {
                    Text("The copy you kept in each group stays where it is. The others can be restored from the Compost.")
                }
                .task { await load() }
        }
        .pinkhaSoftScrollEdges()
    }

    @ViewBuilder
    private var content: some View {
        if let loadError {
            ContentUnavailableView(
                "Couldn't look for duplicates", systemImage: "exclamationmark.triangle",
                description: Text(loadError))
        } else if report == nil {
            ProgressView("Comparing titles and content…")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if allGroups.isEmpty {
            ContentUnavailableView(
                "No duplicates", systemImage: "checkmark.circle",
                description: Text(composted.map {
                    String(localized: "^[\($0) copy](inflect: true) sent to the Compost.")
                } ?? String(localized: "No two leaves or books share both a title and their content.")))
        } else {
            PinkhaList {
                Section {
                    Text("Copies are leaves or books with the same title **and** the same content. In each group, pick the one to keep; the others go to the Compost.")
                        .font(.pinkha(.footnote))
                        .foregroundStyle(.secondary)
                }
                if let books = report?.books, !books.isEmpty {
                    Section("Books") { ForEach(books, id: \.self) { groupView($0) } }
                }
                if let leaves = report?.leaves, !leaves.isEmpty {
                    Section("Leaves") { ForEach(leaves, id: \.self) { groupView($0) } }
                }
                if let near = report?.nearLeaves, !near.isEmpty {
                    Section {
                        ForEach(near, id: \.self) { groupView($0) }
                    } header: {
                        Text("Nearly the same")
                    } footer: {
                        Text("Same title, but a few blocks differ — a word changed, a link added. Left out unless you include them: open each one to compare.")
                    }
                }
            }
            .tint(.primary)
        }
    }

    @ViewBuilder
    private func groupView(_ group: DuplicateGroupFfi) -> some View {
        let key = DuplicatePlan.key(of: group)
        let included = plan.keep[key] != nil
        DisclosureGroup {
            ForEach(group.members, id: \.id) { member in
                Button {
                    plan.keep[key] = member.id
                } label: {
                    memberRow(member, kept: plan.keep[key] == member.id)
                }
                .buttonStyle(.pinkhaRowPress)
                .disabled(!included)
            }
            Toggle("Include this group", isOn: Binding(
                get: { included },
                set: { plan.keep[key] = $0 ? group.members.first?.id : nil }
            ))
            .accentSwitch()
        } label: {
            VStack(alignment: .leading, spacing: 2) {
                Text(group.title.isEmpty ? String(localized: "Untitled") : group.title)
                    .font(.pinkha(.body).weight(.medium))
                Text("^[\(group.members.count) copy](inflect: true)")
                    .font(.pinkha(.caption))
                    .foregroundStyle(.secondary)
            }
            .opacity(included ? 1 : 0.5)
        }
    }

    private func memberRow(_ member: DuplicateMemberFfi, kept: Bool) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Image(systemName: kept ? "checkmark.circle.fill" : "circle")
                .foregroundStyle(kept ? Color.accentColor : Color.secondary)
                .accessibilityLabel(kept ? Text("Kept") : Text("Sent to Compost"))
            VStack(alignment: .leading, spacing: 4) {
                Text(kept ? "Keep" : "Compost")
                    .font(.pinkha(.subheadline).weight(.semibold))
                if member.differingBlocks > 0 {
                    Text("^[\(Int(member.differingBlocks)) block](inflect: true) differ from the first copy")
                        .font(.pinkha(.caption))
                        .foregroundStyle(.orange)
                }
                Text("Edited \(Self.date(member.updatedAt))")
                    .font(.pinkha(.caption))
                    .foregroundStyle(.secondary)
                badges(member)
            }
            Spacer(minLength: 0)
        }
        .contentShape(Rectangle())
        .padding(.vertical, 2)
    }

    @ViewBuilder
    private func badges(_ member: DuplicateMemberFfi) -> some View {
        let labels: [LocalizedStringKey] = [
            member.shelfId != nil ? "On a shelf" : nil,
            member.pinned ? "Pinned" : nil,
            member.isSubPage ? "Sub-page" : nil,
            member.hasNotionOrigin ? "Notion origin" : nil,
        ].compactMap { $0 }
        if !labels.isEmpty {
            HStack(spacing: 6) {
                ForEach(labels.indices, id: \.self) { i in
                    Text(labels[i])
                        .font(.pinkha(.caption2))
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(Color.secondary.opacity(0.15), in: Capsule())
                }
            }
        }
    }

    @ViewBuilder
    private var compostButton: some View {
        let count = plan.count(in: allGroups)
        if count > 0 {
            Button {
                confirming = true
            } label: {
                Text("Send ^[\(count) copy](inflect: true) to the Compost")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.large)
            .disabled(working)
            .padding()
        }
    }

    private static func date(_ rfc3339: String) -> String {
        let parsed = ISO8601DateFormatter.fullRfc.date(from: rfc3339)
            ?? ISO8601DateFormatter().date(from: rfc3339)
        guard let parsed else { return rfc3339 }
        return parsed.formatted(date: .abbreviated, time: .shortened)
    }

    // ── Rust calls ───────────────────────────────────────────────────────────

    private func load() async {
        guard let api = store?.api else { return }
        do {
            // Comparing every leaf's content is real work: off the main thread.
            let found = try await Task.detached(priority: .userInitiated) {
                try api.findDuplicates()
            }.value
            report = found
            // Near groups are left out of the defaults on purpose.
            plan = DuplicatePlan.defaults(for: found.books + found.leaves)
            loadError = nil
        } catch let error as PinkhaError {
            loadError = error.userMessage
        } catch {
            loadError = error.localizedDescription
        }
    }

    private func apply() {
        guard let api = store?.api, let report else { return }
        working = true
        var done = 0
        do {
            for group in report.books {
                let discard = plan.discards(in: group)
                guard let keep = plan.keep[DuplicatePlan.key(of: group)], !discard.isEmpty else { continue }
                done += Int(try api.resolveDuplicateBooks(keepId: keep, discardIds: discard).affected)
            }
            for group in report.leaves {
                let discard = plan.discards(in: group)
                guard let keep = plan.keep[DuplicatePlan.key(of: group)], !discard.isEmpty else { continue }
                done += Int(try api.resolveDuplicateLeaves(keepId: keep, discardIds: discard).affected)
            }
            for group in report.nearLeaves {
                let discard = plan.discards(in: group)
                guard let keep = plan.keep[DuplicatePlan.key(of: group)], !discard.isEmpty else { continue }
                done += Int(try api.resolveNearDuplicateLeaves(keepId: keep, discardIds: discard).affected)
            }
        } catch let error as PinkhaError {
            loadError = error.userMessage
        } catch {
            loadError = error.localizedDescription
        }
        composted = done
        working = false
        store?.load()
        Task { await load() }
    }
}
