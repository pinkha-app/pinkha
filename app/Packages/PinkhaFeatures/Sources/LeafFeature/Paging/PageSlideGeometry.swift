import SwiftUI
import PinkhaCore

// The "Slide" page turn is the chapter swipe of the ONT reader
// (`ONTBibleApp/…/ReadingFeature/Presentation/ChapterSwipe.swift`), ported
// value for value. Every number below was tuned by eye on a device there, and
// measured frame by frame against YouVersion. Changing one changes the feel
// without any test turning red — so they are named here, once, and the French
// notes that carry their reasons are quoted from ONT.

/// The arithmetic of the slide, kept free of any view so it can be tested.
enum PageSlideGeometry {
    /// The gesture's ceiling — and its threshold, since they are the same
    /// point.
    ///
    /// ONT : « Douze pour cent de la largeur, relevés sur YouVersion : leur
    /// texte s'arrête à 140 px sur 1206 et n'avance plus. […] Confondre le
    /// plafond et le seuil est ce qui rend le geste apprenable. Une limite
    /// qu'on voit enseigne où elle se trouve ; un seuil invisible se devine à
    /// l'usage, ou jamais. »
    static let ceilingFraction: CGFloat = 0.12

    /// How deep the fold bites into the page at the ceiling, in points.
    static let maxBite: CGFloat = 96

    /// What the page and the fold still gain beyond the threshold.
    static let maxOvershoot: CGFloat = 26

    /// How far back under the threshold the finger must go to disarm.
    ///
    /// ONT : « Un doigt posé pile dessus le franchirait et le refranchirait à
    /// chaque micro-mouvement, et chaque passage vibrerait. »
    static let disarmSlack: CGFloat = 5

    /// How far off its place the arriving leaf appears before settling.
    ///
    /// ONT : « Neuf pour cent de la largeur — 108 px sur 1206, relevés sur le
    /// film. C'est court, et c'est le point : elle ne traverse pas l'écran,
    /// elle se pose. »
    static let entryFraction: CGFloat = 0.09

    /// A flick that would have travelled half the width turns the page even
    /// short of the threshold.
    static let flickFraction: CGFloat = 0.5

    /// Points of finger travel past which a returned page is felt.
    static let feltCancellation: CGFloat = 24

    /// Distance at which the label is fully visible.
    static let labelFadeDistance: CGFloat = 44

    /// How far the page recedes before it is armed — computed, not chosen.
    ///
    /// The fold bites `maxBite` into the page; until the text has receded at
    /// least that much minus the page margin (which carries no glyph), plus a
    /// breath, the fold eats letters. The margin is the leaf's own, so the
    /// rule keeps holding when the reader widens it. The twelve per cent stay
    /// a floor for screens too narrow for it.
    static func threshold(width: CGFloat, pageMargin: CGFloat) -> CGFloat {
        max(width * ceilingFraction, maxBite - pageMargin + 14)
    }

    /// What the gesture still gains beyond the threshold, resisted to a
    /// third: about 78 points of finger buy 26 of page.
    ///
    /// ONT : « Le seuil et la butée étaient le même point : une fois armé, le
    /// doigt était déjà contre le mur, et revenir en deçà se jouait au cheveu
    /// près. »
    static func overshoot(distance: CGFloat, threshold: CGFloat) -> CGFloat {
        guard distance > threshold else { return 0 }
        return min((distance - threshold) / 3, maxOvershoot)
    }

    /// The page's horizontal offset for a finger `distance` away from where it
    /// started. `direction` is −1 towards the next leaf, +1 towards the
    /// previous one.
    static func slide(distance: CGFloat, threshold: CGFloat, direction: CGFloat) -> CGFloat {
        direction * (min(distance, threshold) + overshoot(distance: distance, threshold: threshold))
    }

    /// The fold's depth. It gains exactly the same overshoot as the page:
    /// growing both by the same step keeps the margin that stops the fold
    /// from eating letters intact along the whole course.
    static func bite(distance: CGFloat, threshold: CGFloat) -> CGFloat {
        guard threshold > 0 else { return 0 }
        return maxBite * min(distance / threshold, 1) + overshoot(distance: distance, threshold: threshold)
    }

    /// At either end of the book the page resists instead of stopping dead —
    /// a quarter of the finger, capped at the threshold.
    static func endResistance(dx: CGFloat, threshold: CGFloat) -> CGFloat {
        min(max(dx / 4, -threshold), threshold)
    }

    /// Where the gesture stands, from zero to the ceiling.
    static func progress(slide: CGFloat, threshold: CGFloat) -> CGFloat {
        threshold > 0 ? min(abs(slide) / threshold, 1) : 0
    }

    /// The shadow's density in the lifted strip: it grows with the gesture,
    /// then jumps when the ceiling is reached — the eye and the finger learn
    /// the same thing at the same instant.
    static func density(armed: Bool, progress: CGFloat) -> Double {
        armed ? 1 : 0.28 + 0.44 * Double(progress)
    }

    /// Armed at the threshold, disarmed a little under it.
    static func isArmed(distance: CGFloat, threshold: CGFloat, wasArmed: Bool) -> Bool {
        wasArmed ? distance >= threshold - disarmSlack : distance >= threshold
    }

    /// Whether letting go turns the page: the ceiling reached, or a flick
    /// that had not had time to get there.
    static func turns(dx: CGFloat, predictedDx: CGFloat, threshold: CGFloat, width: CGFloat) -> Bool {
        abs(dx) >= threshold || abs(predictedDx) > width * flickFraction
    }
}

/// The belly of the fold, measured on the author's sketch in ONT.
///
/// ONT : « Le creux n'occupe pas toute la hauteur — 55 % seulement. Le bord
/// reste droit en haut et en bas : la page ne cède qu'où le doigt tire. Son
/// centre est à 42 % de la hauteur, donc au-dessus du milieu. Une symétrie
/// parfaite se lit comme une découpe ; ce décalage la dément. »
enum PageBelly {
    static let height: CGFloat = 0.55
    static let center: CGFloat = 0.42
    /// Control points pushed far along the curve give the belly its plateau.
    static let plateau: CGFloat = 0.62
    /// How far the outlines run above and below the frame. The leaf scrolls
    /// under the navigation bar, beyond its own frame; an outline stopped at
    /// the frame would cut that overflow even at rest.
    static let overflow: CGFloat = 4000

    static func bounds(_ totalHeight: CGFloat) -> (start: CGFloat, middle: CGFloat, end: CGFloat) {
        let half = totalHeight * height / 2
        let middle = totalHeight * center
        return (middle - half, middle, middle + half)
    }

    /// Traces the bitten edge, top to bottom.
    static func trace(
        _ path: inout Path,
        edge: CGFloat,
        toward: CGFloat,
        bite: CGFloat,
        totalHeight: CGFloat
    ) {
        let (start, middle, end) = bounds(totalHeight)
        let tip = CGPoint(x: edge + toward * bite, y: middle)

        path.addLine(to: CGPoint(x: edge, y: start))
        path.addCurve(
            to: tip,
            control1: CGPoint(x: edge, y: start + (middle - start) * plateau),
            control2: CGPoint(x: tip.x, y: middle - (middle - start) * plateau)
        )
        path.addCurve(
            to: CGPoint(x: edge, y: end),
            control1: CGPoint(x: tip.x, y: middle + (end - middle) * plateau),
            control2: CGPoint(x: edge, y: end - (end - middle) * plateau)
        )
    }
}

/// Everything the page has uncovered, up to the edge of the screen.
///
/// ONT : « Ce qu'on découvre en soulevant un feuillet, ce n'est pas du rien,
/// c'est le dessous — et le dessous est dans l'ombre partout, simplement
/// moins à mesure qu'on s'éloigne du pli. »
struct PageUncovered: Shape {
    /// The page edge's abscissa, outside the bite.
    var pageEdge: CGFloat
    var bite: CGFloat
    var onRight: Bool

    var animatableData: AnimatablePair<CGFloat, CGFloat> {
        get { .init(pageEdge, bite) }
        set { pageEdge = newValue.first; bite = newValue.second }
    }

    func path(in rect: CGRect) -> Path {
        var path = Path()
        let stop = onRight ? rect.maxX : rect.minX
        let top = rect.minY - PageBelly.overflow
        let bottom = rect.maxY + PageBelly.overflow

        path.move(to: CGPoint(x: pageEdge, y: top))
        PageBelly.trace(&path, edge: pageEdge, toward: onRight ? -1 : 1, bite: bite, totalHeight: rect.height)
        path.addLine(to: CGPoint(x: pageEdge, y: bottom))
        path.addLine(to: CGPoint(x: stop, y: bottom))
        path.addLine(to: CGPoint(x: stop, y: top))
        path.closeSubpath()
        return path
    }
}

/// The next leaf's title, in the strip the page uncovers.
///
/// Where ONT shows the next chapter's number. ONT : « il ne dit pas seulement
/// qu'il y a une suite, il dit laquelle. On sait avant de lâcher si on va là
/// où on voulait. » A title is longer than a number, so it is set small and
/// wraps inside the fold rather than overflowing it.
///
/// When the turn leaves the book, the book it enters is named above the leaf:
/// letting go then changes more than the page.
struct PageTurnLabel: View {
    let stop: LeafPageStop
    let ink: Color
    /// How dark the lifted strip is, from zero to one. The label lives inside
    /// it and the strip ends almost black, so the label's tint follows: the
    /// leaf's ink on a light strip, the shadow's opposite on a dark one.
    let density: Double
    @Environment(\.colorScheme) private var colorScheme

    var body: some View {
        let tint = PageTurnShade.mix(
            ink, toward: PageTurnShade.onShadow, fraction: density, scheme: colorScheme)
        VStack(spacing: 6) {
            if let book = stop.enteredBook {
                VStack(spacing: 3) {
                    Image(systemName: "book.closed.fill")
                    Text(shown(book.title))
                        .lineLimit(3)
                }
                .font(.pinkha(.caption).weight(.bold))
            }
            Text(shown(stop.title))
                .font(.pinkha(.caption).weight(.medium))
                .lineLimit(3)
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: PageSlideGeometry.maxBite - 28)
        .fixedSize(horizontal: false, vertical: true)
        .foregroundStyle(tint.opacity(0.85))
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(tint.opacity(0.14))
        )
        .accessibilityHidden(true)
    }

    private func shown(_ title: String) -> String {
        title.isEmpty ? String(localized: "Untitled") : title
    }
}

/// The shadow under a lifted page.
///
/// The only fixed colours of the page turn, on purpose. A shadow is the
/// absence of light: it darkens a paper page and a black page alike, which is
/// why it does not follow the theme. Everything that *is* the page — its
/// paper, its ink — comes from the leaf (`LeafPageSurface`).
enum PageTurnShade {
    static let shadow = Color.black
    static let onShadow = Color.white

    /// Denser against the fold, as a cast shadow always is — but the whole
    /// uncovered lens stays in shade, never back to bare paper.
    static let stops: [Gradient.Stop] = [
        .init(color: shadow.opacity(0.80), location: 0),
        .init(color: shadow.opacity(0.70), location: 0.45),
        .init(color: shadow.opacity(0.62), location: 1),
    ]

    /// Linear interpolation per component. A dynamic ink is resolved in the
    /// appearance on screen first — mixing it unresolved would mix the light
    /// variant in dark mode.
    static func mix(_ from: Color, toward to: Color, fraction: Double, scheme: ColorScheme) -> Color {
        let f = min(max(fraction, 0), 1)
        let traits = UITraitCollection(userInterfaceStyle: scheme == .dark ? .dark : .light)
        func components(_ color: Color) -> (CGFloat, CGFloat, CGFloat) {
            let resolved = UIColor(color).resolvedColor(with: traits)
            var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
            if resolved.getRed(&r, green: &g, blue: &b, alpha: &a) { return (r, g, b) }
            var w: CGFloat = 0
            resolved.getWhite(&w, alpha: &a)
            return (w, w, w)
        }
        let a = components(from)
        let b = components(to)
        let t = CGFloat(f)
        return Color(
            red: Double(a.0 + (b.0 - a.0) * t),
            green: Double(a.1 + (b.1 - a.1) * t),
            blue: Double(a.2 + (b.2 - a.2) * t)
        )
    }
}
