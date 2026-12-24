import SwiftUI
import ImageIO
import PinkhaCore
import PinkhaDesignSystem

/// Picks the cover of a leaf or of a book: a photo, a file, one of the last
/// pictures used, or a built-in cover.
///
/// A page and not a menu: a cover is chosen by looking at it, and a menu
/// draws its pictures at the size of an icon. Two to a row, whatever the
/// text size, so that each can be recognised by someone who sees poorly.
public struct CoverPickerSheet: View {
    private let cover: String?
    private let onPhotos: () -> Void
    private let onFiles: () -> Void
    private let onPick: (String?) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var recents: [String] = []
    /// The photo and file pickers belong to the header under this sheet, and
    /// only one of them can be presented at a time: they open once it is gone.
    @State private var afterClosing: (() -> Void)?

    public init(cover: String?, onPhotos: @escaping () -> Void, onFiles: @escaping () -> Void,
                onPick: @escaping (String?) -> Void) {
        self.cover = cover
        self.onPhotos = onPhotos
        self.onFiles = onFiles
        self.onPick = onPick
    }

    private let columns = [GridItem(.flexible(), spacing: 14), GridItem(.flexible(), spacing: 14)]

    public var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 28) {
                    LazyVGrid(columns: columns) {
                        source("Photos", systemImage: "photo.on.rectangle", then: onPhotos)
                        source("Files", systemImage: "folder", then: onFiles)
                    }
                    if !recents.isEmpty {
                        section("Recents") {
                            ForEach(Array(recents.enumerated()), id: \.element) { index, name in
                                tile(name, spoken: "Recent cover \(index + 1)") { LocalCoverThumbnail(name: name) }
                            }
                        }
                    }
                    section("Included") {
                        ForEach(CoverPreset.all) { preset in
                            tile(preset.id, name: preset.label, spoken: preset.label) { CoverGradient(preset) }
                        }
                    }
                }
                .padding(20)
            }
            .navigationTitle("Cover")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button { dismiss() } label: { Image(systemName: "xmark") }
                        .tint(.primary)
                        .accessibilityLabel("Cancel")
                }
            }
            .safeAreaInset(edge: .bottom) {
                if cover != nil { RemoveButton(title: "Remove cover") { pick(nil) } }
            }
        }
        .presentationDetents([.large])
        .pinkhaSoftScrollEdges()
        .task { recents = await Self.recentCovers() }
        .onDisappear { afterClosing?() }
    }

    private func pick(_ choice: String?) {
        Haptic.tap()
        if let choice { RecentCovers.remember(choice) }
        onPick(choice)
        dismiss()
    }

    private static func recentCovers() async -> [String] {
        await Task.detached(priority: .userInitiated) {
            guard let directory = try? CoverImageStorage.directory() else { return [] }
            return RecentCovers.list(limit: 8, in: directory)
        }.value
    }

    private func source(_ title: LocalizedStringKey, systemImage: String,
                        then open: @escaping () -> Void) -> some View {
        Button {
            Haptic.tap()
            afterClosing = open
            dismiss()
        } label: {
            Label(title, systemImage: systemImage)
                .font(.pinkha(.headline))
                .frame(maxWidth: .infinity, minHeight: 60)
                .background(Color.pinkhaFillTertiary, in: .rect(cornerRadius: 16, style: .continuous))
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }

    private func section(_ title: LocalizedStringKey, @ViewBuilder tiles: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(title).font(.pinkha(.title3).weight(.semibold))
            LazyVGrid(columns: columns, spacing: 16, content: tiles)
        }
    }

    private func tile(_ id: String, name: LocalizedStringKey? = nil, spoken: LocalizedStringKey,
                      @ViewBuilder picture: () -> some View) -> some View {
        let isWorn = id == cover
        return Button { pick(id) } label: {
            VStack(alignment: .leading, spacing: 8) {
                Color.clear
                    .aspectRatio(3 / 2, contentMode: .fit)
                    .overlay { picture() }
                    .clipShape(.rect(cornerRadius: 16, style: .continuous))
                    .overlay {
                        RoundedRectangle(cornerRadius: 16, style: .continuous)
                            .strokeBorder(isWorn ? Color.primary : .clear, lineWidth: 4)
                    }
                if let name { Text(name).font(.pinkha(.body).weight(.medium)) }
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(spoken))
        .accessibilityAddTraits(isWorn ? .isSelected : [])
    }
}

/// The removal of a cover or an icon, always in sight at the foot of a sheet.
/// Opaque: glass let the pictures under it run through its words.
struct RemoveButton: View {
    let title: LocalizedStringKey
    let action: () -> Void

    var body: some View {
        Button(role: .destructive, action: action) {
            Label(title, systemImage: "trash")
                .font(.pinkha(.headline))
                .foregroundStyle(.red)
                .frame(maxWidth: .infinity, minHeight: 56)
                .background(Color(uiColor: .secondarySystemBackground), in: .capsule)
                .contentShape(.capsule)
        }
        .buttonStyle(.plain)
        .padding(.horizontal, 20)
        .padding(.bottom, 8)
    }
}

/// A picture of the covers folder, decoded at the size it is shown.
private struct LocalCoverThumbnail: View {
    let name: String
    @State private var picture: UIImage?

    var body: some View {
        Color.pinkhaFillTertiary
            .overlay {
                if let picture { Image(uiImage: picture).resizable().scaledToFill() }
            }
            .task(id: name) { picture = await Self.decode(name) }
    }

    private static func decode(_ name: String) async -> UIImage? {
        await Task.detached(priority: .userInitiated) {
            guard let file = try? CoverImageStorage.directory().appendingPathComponent(name),
                  let source = CGImageSourceCreateWithURL(file as CFURL, nil) else { return nil }
            let options: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: 900,
            ]
            return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary).map(UIImage.init(cgImage:))
        }.value
    }
}
