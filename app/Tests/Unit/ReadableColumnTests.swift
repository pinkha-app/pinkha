import Testing
import CoreGraphics
@testable import PinkhaDesignSystem

@Suite("Readable column on wide windows")
struct ReadableColumnTests {
    @Test("a narrow window keeps the rows' own insets")
    func compactHasNoMargin() {
        #expect(ReadableColumn.margin(forWidth: 1400, lineWidth: 600, isRegular: false) == 0)
    }

    @Test("a window narrower than the column adds nothing")
    func narrowRegularHasNoMargin() {
        #expect(ReadableColumn.margin(forWidth: 500, lineWidth: 600, isRegular: true) == 0)
    }

    @Test("a wide window centres the column")
    func wideWindowCentresTheColumn() {
        let margin = ReadableColumn.margin(forWidth: 1400, lineWidth: 600, isRegular: true)
        #expect(margin == 400)
        #expect(1400 - 2 * margin == 600)
    }

    @Test("the column follows the body font: larger text, wider column")
    func columnFollowsTheBodyFont() {
        let mac = ReadableColumn.lineWidth(bodyPointSize: 13)
        let iPad = ReadableColumn.lineWidth(bodyPointSize: 17)
        #expect(mac < iPad)
        #expect(abs(iPad / mac - 17.0 / 13.0) < 1e-9)
    }
}
