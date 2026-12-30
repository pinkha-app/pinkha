import AVFoundation
import CoreTransferable
import PhotosUI
import PinkhaCore
import PinkhaRichText
import SwiftUI
import UniformTypeIdentifiers

/// A video of the photo library. The system lends the file for the time of
/// this call.
private struct PhotoVideo: Transferable {
    let file: BorrowedFile

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(importedContentType: .movie) { PhotoVideo(file: try BorrowedFile(copying: $0.file)) }
    }
}

extension View {
    /// The choice between Photos, Files and the pasteboard, then `add`, which
    /// is over when the video is in the leaf.
    func videoInsertion(isPresented: Binding<Bool>, add: @escaping (URL) async -> Void,
                        onPasted: @escaping (PastedFile) -> Void,
                        onError: @escaping (String) -> Void) -> some View {
        modifier(VideoInsertionModifier(isPresented: isPresented, add: add, onPasted: onPasted, onError: onError))
    }
}

private struct VideoInsertionModifier: ViewModifier {
    @Binding var isPresented: Bool
    let add: (URL) async -> Void
    let onPasted: (PastedFile) -> Void
    let onError: (String) -> Void

    @State private var showingPhotos = false
    @State private var photo: PhotosPickerItem?
    @State private var showingFiles = false
    /// A long video takes a while to come, from iCloud above all.
    @State private var isAdding = false

    func body(content: Content) -> some View {
        content
            // On a view of its own: of two importers or pickers on one view,
            // only the last opens.
            .background {
                Color.clear
                    .fileImporter(isPresented: $showingFiles, allowedContentTypes: VideoStorage.types) { result in
                        switch result {
                        case .success(let url): take(url)
                        case .failure(let error): onError(error.localizedDescription)
                        }
                    }
                    .photosPicker(isPresented: $showingPhotos, selection: $photo, matching: .videos,
                                  preferredItemEncoding: .current)
                    .confirmationDialog("Add a video", isPresented: $isPresented, titleVisibility: .visible) {
                        Button("Photo Library", systemImage: "photo.on.rectangle") { showingPhotos = true }
                        Button("Choose File", systemImage: "folder") { showingFiles = true }
                        if BlocksPasteboard.file(of: .movie) != nil {
                            Button("Paste Video", systemImage: "doc.on.clipboard") {
                                if let item = BlocksPasteboard.file(of: .movie) { onPasted((item, .movie)) }
                            }
                        }
                        Button("Cancel", role: .cancel) {}
                    }
            }
            .onChange(of: photo) { _, item in
                guard let item else { return }
                photo = nil
                take(item)
            }
            .overlay(alignment: .bottom) { if isAdding { progress } }
    }

    private var progress: some View {
        HStack(spacing: 12) {
            ProgressView()
            Text("Adding the video…").font(.pinkha(.body).weight(.semibold))
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 14)
        .background(.thickMaterial, in: .capsule)
        .padding(.bottom, 80)
        .accessibilityElement(children: .combine)
    }

    private func take(_ url: URL) {
        Task {
            isAdding = true
            defer { isAdding = false }
            let scoped = url.startAccessingSecurityScopedResource()
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            await add(url)
        }
    }

    private func take(_ item: PhotosPickerItem) {
        Task {
            isAdding = true
            defer { isAdding = false }
            do {
                guard let video = try await item.loadTransferable(type: PhotoVideo.self) else { return }
                defer { video.file.discard() }
                await add(video.file.url)
            } catch {
                onError(error.localizedDescription)
            }
        }
    }
}
