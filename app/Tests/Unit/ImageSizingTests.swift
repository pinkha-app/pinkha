import Testing
import UIKit
import PinkhaFFI
@testable import LeafFeature

@Suite("Image sizing — proportions, the screen limit, and the drag")
struct ImageSizingTests {
    private let column: CGFloat = 362
    private let screenshot = ImageSizing(picture: CGSize(width: 1206, height: 2622), screenHeight: 874)
    private let photo = ImageSizing(picture: CGSize(width: 4032, height: 3024), screenHeight: 874)

    @Test(arguments: [ImageWidthFfi.small, .medium, .full, ImageWidthFfi(pixels: 300)])
    func aPictureKeepsItsProportions(width: ImageWidthFfi) {
        for sizing in [screenshot, photo] {
            let size = sizing.size(of: width, inColumn: column)
            let expected = sizing.picture.height / sizing.picture.width
            #expect(abs(size.height / size.width - expected) < 0.001)
        }
    }

    @Test func aTallScreenshotNeverOutgrowsTheScreen() {
        // At the full column it would be 787 pt tall, on a screen of 874
        // that also holds two bars.
        #expect(screenshot.size(of: .full, inColumn: column).height <= 874 * ImageSizing.screenShare + 0.001)
        #expect(photo.size(of: .full, inColumn: column).width == column, "a photo still fills the column")
    }

    @Test func draggingLandsOnTheStepsAndFreelyBetweenThem() {
        #expect(photo.width(from: .full, draggedBy: -column / 3 + 6, inColumn: column) == .medium)
        #expect(photo.width(from: .full, draggedBy: -column * 2 / 3 - 6, inColumn: column) == .small)
        #expect(photo.width(from: .medium, draggedBy: 500, inColumn: column) == .full)
        let free = photo.width(from: .full, draggedBy: -column / 2, inColumn: column)
        #expect(free == ImageWidthFfi(pixels: 360))
        #expect(abs(photo.size(of: free, inColumn: column).width - column / 2) < 1)
    }

    @Test func theDragFollowsTheFingerFromTheLimitedWidth() {
        // The screenshot shows at 72 % of the column, not 100 %: dragging
        // must start from what is on screen, with no dead travel.
        let shown = screenshot.size(of: .full, inColumn: column).width
        let dragged = screenshot.width(from: .full, draggedBy: -80, inColumn: column)
        #expect(abs(screenshot.size(of: dragged, inColumn: column).width - (shown - 80)) < 1)
        #expect(screenshot.width(from: .small, draggedBy: 1000, inColumn: column) == .full)
    }

    @Test func aPictureCannotBeDraggedOutOfReach() {
        let smallest = photo.width(from: .small, draggedBy: -1000, inColumn: column)
        #expect(abs(photo.size(of: smallest, inColumn: column).width - ImageSizing.narrowest) < 1)
    }

    @Test @MainActor func theCoverMenuIconsExist() {
        for name in [CoverSourceButtons.photosIcon, CoverSourceButtons.filesIcon] {
            #expect(UIImage(systemName: name) != nil, "\(name) is not an SF Symbol")
        }
    }
}
