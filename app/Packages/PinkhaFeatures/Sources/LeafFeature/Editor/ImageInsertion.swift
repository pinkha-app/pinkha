import SwiftUI
import PhotosUI
import UIKit
import UniformTypeIdentifiers
import PinkhaCore

// ── Adding an image to a leaf ─────────────────────────────────────────────────

/// Where a new image comes from. Every path hands back the original bytes
/// with their type; `LeafViewModel.addImage` then re-encodes what Obsidian
/// cannot show (HEIC → JPEG) and removes any location (`VaultImageEncoder`).
public enum ImageSource: CaseIterable, Identifiable {
    case photos, camera, files, paste
    public var id: Self { self }

    var label: LocalizedStringKey {
        switch self {
        case .photos: return "Photo Library"
        case .camera: return "Take Photo"
        case .files:  return "Choose File"
        case .paste:  return "Paste Image"
        }
    }

    var systemImage: String {
        switch self {
        case .photos: return "photo.on.rectangle"
        case .camera: return "camera"
        case .files:  return "folder"
        case .paste:  return "doc.on.clipboard"
        }
    }

    /// Sources usable right now: no camera on the simulator, nothing to
    /// paste without an image on the pasteboard.
    static var available: [ImageSource] {
        allCases.filter { source in
            switch source {
            case .camera: return UIImagePickerController.isSourceTypeAvailable(.camera)
            case .paste:  return UIPasteboard.general.hasImages
            default:      return true
            }
        }
    }
}

/// Image bytes as a source gave them, and the extension they came with.
public struct PickedImage: Sendable {
    public let data: Data
    public let fileExtension: String

    public init(data: Data, fileExtension: String) {
        self.data = data
        self.fileExtension = fileExtension
    }
}

extension View {
    /// Shows the source chooser when `isPresented` turns true, then the
    /// matching picker, and calls `onPicked` with the original bytes.
    func imageInsertion(isPresented: Binding<Bool>,
                        onPicked: @escaping (PickedImage) -> Void,
                        onError: @escaping (String) -> Void) -> some View {
        modifier(ImageInsertionModifier(isPresented: isPresented, onPicked: onPicked, onError: onError))
    }
}

extension View {
    /// The file chooser for a PDF. On a view of its own: of two importers on
    /// one view, only the last opens.
    func pdfInsertion(isPresented: Binding<Bool>, onPicked: @escaping (URL) -> Void,
                      onError: @escaping (String) -> Void) -> some View {
        background {
            Color.clear.fileImporter(isPresented: isPresented, allowedContentTypes: [.pdf]) { result in
                switch result {
                case .success(let url): onPicked(url)
                case .failure(let error): onError(error.localizedDescription)
                }
            }
        }
    }
}

private struct ImageInsertionModifier: ViewModifier {
    @Binding var isPresented: Bool
    let onPicked: (PickedImage) -> Void
    let onError: (String) -> Void

    @State private var showingPhotos = false
    @State private var photoItem: PhotosPickerItem?
    @State private var showingFiles = false
    @State private var showingCamera = false

    func body(content: Content) -> some View {
        content
            .confirmationDialog("Add an image", isPresented: $isPresented, titleVisibility: .visible) {
                ForEach(ImageSource.available) { source in
                    Button {
                        choose(source)
                    } label: {
                        Label(source.label, systemImage: source.systemImage)
                    }
                }
                Button("Cancel", role: .cancel) {}
            }
            .photosPicker(isPresented: $showingPhotos, selection: $photoItem, matching: .images)
            .onChange(of: photoItem) { _, item in
                guard let item else { return }
                photoItem = nil
                Task { await loadFromPhotos(item) }
            }
            .fileImporter(isPresented: $showingFiles, allowedContentTypes: [.image]) { result in
                switch result {
                case .success(let url): loadFromFile(url)
                case .failure(let error): onError(error.localizedDescription)
                }
            }
            .fullScreenCover(isPresented: $showingCamera) {
                CameraPicker { picked in
                    showingCamera = false
                    if let picked { onPicked(picked) }
                }
                .ignoresSafeArea()
            }
    }

    private func choose(_ source: ImageSource) {
        switch source {
        case .photos: showingPhotos = true
        case .files:  showingFiles = true
        case .camera: showingCamera = true
        case .paste:  pasteImage()
        }
    }

    /// The asset's own bytes — `Data` from the picker is the original file,
    /// not a re-encoded rendering.
    private func loadFromPhotos(_ item: PhotosPickerItem) async {
        do {
            guard let data = try await item.loadTransferable(type: Data.self) else { return }
            let type = item.supportedContentTypes.first { $0.conforms(to: .image) }
            onPicked(PickedImage(data: data, fileExtension: ImageStorage.fileExtension(for: type)))
        } catch {
            onError(error.localizedDescription)
        }
    }

    private func loadFromFile(_ url: URL) {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        do {
            let data = try Data(contentsOf: url)
            onPicked(PickedImage(data: data,
                                 fileExtension: ImageStorage.fileExtension(for: UTType(filenameExtension: url.pathExtension))))
        } catch {
            onError(error.localizedDescription)
        }
    }

    /// The pasteboard's own bytes when they are in an image format we know;
    /// a re-encoded PNG only when the source offered a bare UIImage.
    private func pasteImage() {
        let board = UIPasteboard.general
        for type in [UTType.heic, .png, .jpeg, .gif, .tiff, .webP] {
            if let data = board.data(forPasteboardType: type.identifier) {
                onPicked(PickedImage(data: data, fileExtension: ImageStorage.fileExtension(for: type)))
                return
            }
        }
        if let png = board.image?.pngData() {
            onPicked(PickedImage(data: png, fileExtension: "png"))
        }
    }
}

/// The system camera. It returns a decoded picture, not a file, so it is
/// written once as a full-size JPEG at `VaultImageEncoder.jpegQuality` —
/// straight to the format the vault wants, rather than HEIC re-encoded
/// later (two lossy passes). `jpegData` records the orientation; a camera
/// picture carries no location. Encoding runs off the main thread.
private struct CameraPicker: UIViewControllerRepresentable {
    let onDone: (PickedImage?) -> Void

    func makeUIViewController(context: Context) -> UIImagePickerController {
        let picker = UIImagePickerController()
        picker.sourceType = .camera
        picker.delegate = context.coordinator
        return picker
    }

    func updateUIViewController(_ controller: UIImagePickerController, context: Context) {}

    func makeCoordinator() -> Coordinator { Coordinator(onDone: onDone) }

    final class Coordinator: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        let onDone: (PickedImage?) -> Void
        init(onDone: @escaping (PickedImage?) -> Void) { self.onDone = onDone }

        func imagePickerController(_ picker: UIImagePickerController,
                                   didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
            guard let image = info[.originalImage] as? UIImage else { return onDone(nil) }
            let onDone = self.onDone
            Task {
                let jpeg = await Task.detached(priority: .userInitiated) {
                    image.jpegData(compressionQuality: VaultImageEncoder.jpegQuality)
                }.value
                onDone(jpeg.map { PickedImage(data: $0, fileExtension: "jpg") })
            }
        }

        func imagePickerControllerDidCancel(_ picker: UIImagePickerController) { onDone(nil) }
    }
}
