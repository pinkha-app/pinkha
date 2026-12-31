import AVFoundation
import PinkhaFFI
import UIKit

/// `--ui-test-video`: a leaf with a video, a video whose file is gone, and
/// words around them.
enum UITestVideoSeed {
    static var isRequested: Bool { ProcessInfo.processInfo.arguments.contains("--ui-test-video") }

    enum Failure: Error { case notWritten }

    /// A few seconds of colour that changes, with a place when one is given.
    static func write(named name: String, size: CGSize = CGSize(width: 640, height: 360), seconds: Int = 4,
                      location: String? = nil) async throws -> URL {
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("video-\(UUID().uuidString)", isDirectory: true).appendingPathComponent(name)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        let writer = try AVAssetWriter(outputURL: url, fileType: .mov)
        if let location {
            let place = AVMutableMetadataItem()
            place.identifier = .quickTimeMetadataLocationISO6709
            place.dataType = kCMMetadataDataType_QuickTimeMetadataLocation_ISO6709 as String
            place.value = location as NSString
            writer.metadata = [place]
        }
        let input = AVAssetWriterInput(mediaType: .video, outputSettings: [
            AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: size.width, AVVideoHeightKey: size.height,
        ])
        let frames = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
            kCVPixelBufferWidthKey as String: size.width, kCVPixelBufferHeightKey as String: size.height,
        ])
        writer.add(input)
        guard writer.startWriting() else { throw writer.error ?? Failure.notWritten }
        writer.startSession(atSourceTime: .zero)
        for number in 0..<(seconds * 10) {
            while !input.isReadyForMoreMediaData { try await Task.sleep(for: .milliseconds(5)) }
            guard let pool = frames.pixelBufferPool, let frame = frame(number, size: size, from: pool) else {
                throw Failure.notWritten
            }
            frames.append(frame, withPresentationTime: CMTime(value: CMTimeValue(number), timescale: 10))
        }
        input.markAsFinished()
        await writer.finishWriting()
        guard writer.status == .completed else { throw writer.error ?? Failure.notWritten }
        return url
    }

    private static func frame(_ number: Int, size: CGSize, from pool: CVPixelBufferPool) -> CVPixelBuffer? {
        var made: CVPixelBuffer?
        CVPixelBufferPoolCreatePixelBuffer(nil, pool, &made)
        guard let buffer = made else { return nil }
        CVPixelBufferLockBaseAddress(buffer, [])
        defer { CVPixelBufferUnlockBaseAddress(buffer, []) }
        guard let context = CGContext(
            data: CVPixelBufferGetBaseAddress(buffer), width: Int(size.width), height: Int(size.height),
            bitsPerComponent: 8, bytesPerRow: CVPixelBufferGetBytesPerRow(buffer), space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)
        else { return nil }
        context.setFillColor(UIColor.systemIndigo.cgColor)
        context.fill(CGRect(origin: .zero, size: size))
        context.setFillColor(UIColor.systemYellow.cgColor)
        context.fillEllipse(in: CGRect(x: CGFloat(number * 10), y: size.height / 3, width: 120, height: 120))
        return buffer
    }
}

extension LeafViewModel {
    func seedVideos() async {
        guard blocks.isEmpty else { return }
        do {
            addBlock(type: .text, initialSpans: [InlineTextFfi(content: "The river, from the bridge.", styles: [])])
            let video = try await UITestVideoSeed.write(named: "River walk.mov")
            await addVideo(video, afterId: nil)
            try? FileManager.default.removeItem(at: video.deletingLastPathComponent())
            _ = try insertNewBlock(.video(file: "Lost one-0a1b2c3d.mp4", width: .full), afterId: nil)
            addBlock(type: .text, initialSpans: [InlineTextFfi(content: "The last words.", styles: [])])
        } catch { report(error) }
        undoMgr.removeAllActions()
    }
}
