import Testing
import UIKit
@testable import LeafFeature

@Suite("Recents cards — the width their page is drawn at")
struct CardPageWidthTests {
    @Test func onThePhoneThePictureIsTheListAsItWasRead() {
        for width: CGFloat in [375, 402, 440] {
            #expect(PagePicture.width(onScreen: width, idiom: .phone) == width)
        }
    }

    @Test func awayFromThePhoneThePageIsAnIPhonesWhateverTheWindow() {
        for idiom: UIUserInterfaceIdiom in [.pad, .mac] {
            for width: CGFloat in [320, 834, 1380, 1600] {
                #expect(PagePicture.width(onScreen: width, idiom: idiom) == PagePicture.cardPageWidth)
            }
        }
    }

    @Test func onlyAPhoneOnItsSideTakesNoPicture() {
        let upright = CGSize(width: 402, height: 874), sideways = CGSize(width: 874, height: 402)
        #expect(!PagePicture.isTooWide(upright, idiom: .phone))
        #expect(PagePicture.isTooWide(sideways, idiom: .phone))
        for idiom: UIUserInterfaceIdiom in [.pad, .mac] {
            #expect(!PagePicture.isTooWide(sideways, idiom: idiom))
        }
    }

    @Test func theCardPageIsAboutAnIPhonesWidth() {
        #expect((375...440).contains(PagePicture.cardPageWidth))
    }
}
