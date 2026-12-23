import Foundation
import Testing
import UIKit
@testable import PinkhaCore

@Suite("Recent covers")
struct RecentCoversTests {
    private let directory: URL
    private let defaults: UserDefaults

    init() throws {
        directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defaults = try #require(UserDefaults(suiteName: UUID().uuidString))
    }

    private func picture(_ name: String, day: Int, colour: UIColor, width: CGFloat = 800) throws {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let size = CGSize(width: width, height: 500)
        let png = UIGraphicsImageRenderer(size: size, format: format).pngData { context in
            colour.setFill()
            context.fill(CGRect(origin: .zero, size: size))
        }
        let file = directory.appendingPathComponent(name)
        try png.write(to: file)
        try FileManager.default.setAttributes([.modificationDate: self.day(day)], ofItemAtPath: file.path)
    }

    private func day(_ n: Int) -> Date { Date(timeIntervalSince1970: Double(n) * 86_400) }

    private func list(limit: Int = 6) -> [String] {
        RecentCovers.list(limit: limit, in: directory, defaults: defaults)
    }

    @Test("the last picture added comes first")
    func newestFirst() throws {
        try picture("old.png", day: 1, colour: .red)
        try picture("new.png", day: 3, colour: .blue)
        try picture("middle.png", day: 2, colour: .green)
        #expect(list() == ["new.png", "middle.png", "old.png"])
        #expect(list(limit: 2) == ["new.png", "middle.png"])
    }

    @Test("a cover chosen again moves to the front")
    func chosenAgain() throws {
        try picture("old.png", day: 1, colour: .red)
        try picture("new.png", day: 3, colour: .blue)
        RecentCovers.remember("old.png", at: day(4), defaults: defaults)
        #expect(list() == ["old.png", "new.png"])
    }

    @Test("the same picture under several names is listed once")
    func onePerPicture() throws {
        try picture("import-1.png", day: 1, colour: .red)
        try picture("import-2.png", day: 2, colour: .red)
        try picture("other.png", day: 1, colour: .blue)
        #expect(list() == ["import-2.png", "other.png"])
    }

    @Test("page icons, logs and built-in covers stay out")
    func onlyCovers() throws {
        try picture("icon.png", day: 5, colour: .red, width: 128)
        try Data("log".utf8).write(to: directory.appendingPathComponent("notion-debug.log"))
        try picture("cover.png", day: 1, colour: .blue)
        RecentCovers.remember("cover.clay", at: day(9), defaults: defaults)
        #expect(list() == ["cover.png"])
    }

    @Test("a missing folder gives an empty list")
    func missingFolder() {
        let nowhere = directory.appendingPathComponent("nowhere")
        #expect(RecentCovers.list(limit: 6, in: nowhere, defaults: defaults).isEmpty)
    }
}
