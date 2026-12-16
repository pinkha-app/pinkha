import Testing
import Foundation
@testable import PinkhaCore

@Suite("iCloud backup — covers and block images, one rule")
struct ImageBackupTests {

    @Test func bothFoldersAreMirrored() {
        #expect(CoverBackup.Folder.allCases.map(\.rawValue) == ["Covers", "Images"])
    }

    @Test func originalFormatsAreRecognised() {
        for name in ["a.heic", "b.HEIF", "c.gif", "d.tiff", "e.png", "f.jpeg"] {
            #expect(CoverBackup.canonicalName(name) == name, "\(name)")
        }
        #expect(CoverBackup.canonicalName(".g.heic.icloud") == "g.heic", "an iCloud placeholder")
        #expect(CoverBackup.canonicalName("notes.txt") == nil)
    }

    @Test func outcomesAddUpAcrossFolders() {
        let a = CoverBackup.Outcome(copied: 2, alreadyThere: 5, failed: 0)
        let b = CoverBackup.Outcome(copied: 1, alreadyThere: 0, failed: 1)
        #expect(CoverBackup.combine([a, b]) == CoverBackup.Outcome(copied: 3, alreadyThere: 5, failed: 1))
        #expect(CoverBackup.combine([a, nil]) == a, "a folder that could not be reached adds nothing")
        #expect(CoverBackup.combine([nil, nil]) == nil, "no iCloud at all")
    }

    @Test func mirroringCopiesBlockImagesLikeCovers() throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("mirror-\(UUID().uuidString)")
        let local = root.appendingPathComponent("Images")
        let cloud = root.appendingPathComponent("Cloud")
        try fm.createDirectory(at: local, withIntermediateDirectories: true)
        try fm.createDirectory(at: cloud, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: root) }
        try Data("HEIC".utf8).write(to: local.appendingPathComponent("photo.heic"))

        let out = CoverBackup.mirror(from: local, to: cloud)
        #expect(out.copied == 1)
        #expect(fm.fileExists(atPath: cloud.appendingPathComponent("photo.heic").path))

        try fm.removeItem(at: local.appendingPathComponent("photo.heic"))
        let back = CoverBackup.restoreMissing(from: cloud, to: local)
        #expect(back.copied == 1)
        #expect(try Data(contentsOf: local.appendingPathComponent("photo.heic")) == Data("HEIC".utf8))
    }
}
