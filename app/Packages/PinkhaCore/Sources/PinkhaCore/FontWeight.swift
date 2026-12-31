import CoreText
#if canImport(UIKit)
import UIKit
#else
import AppKit
#endif

public extension PlatformFont {
    /// This font's family at the face closest to `weight`.
    ///
    /// Adding a weight trait to the descriptor of a NAMED font (Georgia,
    /// Charter, Newsreader…) changes nothing: the descriptor carries the
    /// face's name, and the name wins. Bold was therefore silently ignored
    /// for every family but the system font — measured weight 0 with Bold on
    /// (`ReaderOptionsGeometryTests`). A family's faces are separate fonts;
    /// pick the upright one whose weight is nearest.
    ///
    /// The system font has no enumerable family, and honours the trait: it
    /// keeps the descriptor path.
    func withWeight(_ weight: PlatformFont.Weight) -> PlatformFont {
        let faces = PlatformFont.faceNames(ofFamily: family)
            .compactMap { PlatformFont(name: $0, size: pointSize) }
            .filter { !$0.isItalicFace }
        guard !faces.isEmpty else {
            #if canImport(UIKit)
            let traits: [UIFontDescriptor.TraitKey: Any] = [.weight: weight.rawValue]
            let descriptor = fontDescriptor.addingAttributes([.traits: traits])
            return UIFont(descriptor: descriptor, size: pointSize)
            #else
            let traits: [NSFontDescriptor.TraitKey: Any] = [.weight: weight.rawValue]
            let descriptor = fontDescriptor.addingAttributes([.traits: traits])
            return NSFont(descriptor: descriptor, size: pointSize) ?? self
            #endif
        }
        return faces.min {
            abs($0.weightTrait - weight.rawValue) < abs($1.weightTrait - weight.rawValue)
        } ?? self
    }

    /// The face's weight on CoreText's −1 … 1 scale (regular 0, bold 0.4),
    /// the same scale as `UIFont.Weight.rawValue`.
    var weightTrait: CGFloat {
        let traits = CTFontCopyTraits(self as CTFont) as NSDictionary
        return (traits[kCTFontWeightTrait] as? NSNumber).map { CGFloat($0.doubleValue) } ?? 0
    }
}
