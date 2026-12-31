import Testing
import Foundation
import PinkhaFFI
@testable import PinkhaCore

// The pure parts of how pictures follow a vault (#659): where the device
// keeps a picture named by a path of the vault, and how long the app keeps
// asking iCloud for files it is downloading.

@Suite("Vault assets — device names and retries")
struct VaultAssetsTests {
    @Test func aBareNameIsKeptAsItIs() throws {
        let url = try #require(ImageStorage.url(for: "4f2a.png"))
        #expect(url.lastPathComponent == "4f2a.png")
    }

    @Test func aPathOfTheVaultIsKeptFlatInsideTheFolderOfPictures() throws {
        let trips = try #require(ImageStorage.url(for: "Trips/photo.png"))
        let garden = try #require(ImageStorage.url(for: "Garden/photo.png"))
        let folder = try ImageStorage.directory().standardizedFileURL
        #expect(trips.deletingLastPathComponent().standardizedFileURL == folder)
        #expect(trips.lastPathComponent.hasSuffix("-photo.png"))
        #expect(trips != garden, "two folders never share a file")
        #expect(ImageStorage.url(for: "Trips/photo.png") == trips, "the name is stable")
    }

    @Test func aPathTryingToLeaveTheVaultStaysInTheFolder() throws {
        let url = try #require(ImageStorage.url(for: "../../db.sqlite"))
        #expect(url.deletingLastPathComponent().standardizedFileURL
                == (try ImageStorage.directory().standardizedFileURL))
    }

    @Test func retriesSpaceOutAndStopWithinMinutes() {
        let delays = VaultAssets.retryDelays
        #expect(zip(delays, delays.dropFirst()).allSatisfy { $0 < $1 })
        let total = delays.reduce(Duration.zero, +)
        #expect(total >= .seconds(5 * 60) && total <= .seconds(15 * 60))
    }
}
