import Foundation
import PinkhaDesignSystem
import PinkhaFFI
import Testing

@Suite("Option colours")
struct OptionColorTests {
    @Test func aColumnReadsItsColoursAndOneWithoutAnyHasNone() throws {
        let json = #"{"id":"a","name":"Topics","type_":{"SelectionMultiple":["Time","Trust"]},"option_colors":{"Time":"purple"}}"#
        let column = try JSONDecoder().decode(PropertyFfi.self, from: Data(json.utf8))
        #expect(column.color(of: "Time") == .purple)
        #expect(column.color(of: "Trust") == .none)
        let plain = #"{"id":"a","name":"Topics","type_":"Text"}"#
        #expect(try JSONDecoder().decode(PropertyFfi.self, from: Data(plain.utf8)).optionColors.isEmpty)
    }

    @Test func aColourUnknownToThisBuildIsNone() {
        #expect(OptionColor(name: "mauve") == .none)
        #expect(OptionColor(name: nil) == .none)
        #expect(OptionColor.none.name == nil)
        #expect(OptionColor.allCases.compactMap(\.name).count == 8)
    }
}
