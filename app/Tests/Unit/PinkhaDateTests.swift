import Foundation
import PinkhaCore
import Testing

@Suite("Stored dates")
struct PinkhaDateTests {
    @Test("each stored shape is read, the first time and from memory", arguments: [
        ("2026-12-31T04:35:36.123456+00:00", 1_798_691_736.123),
        ("2026-12-31T05:35:36+01:00", 1_798_691_736),
        ("2026-12-31", 1_798_675_200),
    ])
    func shapes(stored: String, seconds: Double) throws {
        for _ in 1...2 {
            let date = try #require(parsePinkhaDate(stored))
            #expect(abs(date.timeIntervalSince1970 - seconds) < 0.01)
        }
    }

    @Test("what is no date stays none, the second time too")
    func garbage() {
        for _ in 1...2 {
            #expect(parsePinkhaDate("soon") == nil)
            #expect(parsePinkhaDate("") == nil)
        }
    }
}
