import LeafFeature
import PinkhaCore
import PinkhaDesignSystem
import PinkhaFFI
import SwiftUI

/// A leaf kept open, as a card: its page where its reader left it, and its
/// title under it.
struct RecentCardView: View {
    let card: RecentCardFfi
    /// `nil` outside of selection.
    let isSelected: Bool?
    let open: () -> Void
    let close: () -> Void
    /// What VoiceOver offers on it.
    let actions: [CardAction]
    /// The card is off the grid, under the finger that swipes it.
    let lift: (Bool) -> Void
    /// Where the title comes from, while it goes back under a card that was
    /// just dropped.
    var titleLanding: CGSize?
    var isActive = false
    var showsActive = true
    /// The frame is still on its way to this card, drawn by the page.
    var isOutlineArriving = false
    /// The card as the drag and the menu lift it: the page alone.
    var isLiftImage = false
    var isHeld = false
    var isTitleHidden = false
    var reopenings = 0

    @Environment(AppSettings.self) private var settings
    @Environment(CardPictures.self) private var pictures: CardPictures?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.dynamicTypeSize) private var textSize
    /// A little under `.subheadline`: a card is known by its page first.
    @ScaledMetric(relativeTo: .subheadline) private var scaledTitleSize: CGFloat = 14
    private var spacing = PinkhaSpacing()
    @ScaledMetric(relativeTo: .caption) private var markDiameter: CGFloat = 28

    @State private var swipe: CGFloat = 0
    @State private var width: CGFloat = 0
    @State private var isPastThreshold = false
    @State private var isLifted = false
    @State private var titleHeight: CGFloat = 0

    /// Far enough for any card to leave any screen.
    static let flight: CGFloat = 900
    /// A page, width over height.
    static let pageRatio: CGFloat = 0.72
    static let liftedShapes: ContentShapeKinds = [.dragPreview, .contextMenuPreview]

    /// A slow drag closes past the card's own width, a fling well before.
    private static let closingFraction: CGFloat = 1.1
    private static let flingSpeed: CGFloat = 700

    init(
        card: RecentCardFfi, isSelected: Bool?, open: @escaping () -> Void = {}, close: @escaping () -> Void = {},
        actions: [CardAction] = [], lift: @escaping (Bool) -> Void = { _ in }, titleLanding: CGSize? = nil,
        isActive: Bool = false, showsActive: Bool = true, isOutlineArriving: Bool = false,
        isLiftImage: Bool = false, isHeld: Bool = false, isTitleHidden: Bool = false, reopenings: Int = 0
    ) {
        self.card = card
        self.isSelected = isSelected
        self.open = open
        self.close = close
        self.actions = actions
        self.lift = lift
        self.titleLanding = titleLanding
        self.isActive = isActive
        self.showsActive = showsActive
        self.isOutlineArriving = isOutlineArriving
        self.isLiftImage = isLiftImage
        self.isHeld = isHeld
        self.isTitleHidden = isTitleHidden
        self.reopenings = reopenings
    }

    private var accent: Color { settings.accentColor }
    private var isMarkedActive: Bool { isActive && showsActive }

    var body: some View {
        VStack(alignment: .leading, spacing: spacing.s) {
            face.opacity(isHeld ? 0 : 1)
                .overlay(alignment: .topTrailing) { if !isLiftImage { selectionMark.opacity(isHeld ? 0 : 1) } }
            if !isLiftImage {
                title
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { titleHeight = $0 }
                    .offset(titleLanding ?? .zero)
                    .opacity(titleLanding == nil && !isTitleHidden ? 1 : 0)
            }
        }
        .contentShape(
            Self.liftedShapes, FaceOnly(below: titleHeight + spacing.s, cornerRadius: PinkhaRadius.page))
        // One element for VoiceOver, the size of the card: the title under
        // the page would only be read a second time.
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: card.displayTitle))
        .accessibilityValue(isMarkedActive ? Text("Reading") : Text(verbatim: ""))
        .accessibilityAddTraits(isSelected == true ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction(.default, open)
        .modifier(CardActionsForVoiceOver(actions: actions))
        .accessibilityIdentifier("tab-card")
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .scaleEffect(isLifted ? 1.05 : 1)
        .shadow(color: .black.opacity(isLifted ? 0.35 : 0), radius: 18, y: 10)
        .offset(x: swipe)
        .sensoryFeedback(.impact(weight: .medium), trigger: isPastThreshold) { _, now in
            now && settings.hapticsEnabled
        }
        .gesture(swipeToClose)
        .onAppear(perform: comeBack)
        .onChange(of: reopenings) { comeBack() }
    }

    // MARK: - The title

    /// The Mac has no Dynamic Type: its text follows `MacTextSize`.
    private var titleSize: CGFloat {
        UIDevice.current.userInterfaceIdiom == .mac ? MacTextSize.metric(scaledTitleSize) : scaledTitleSize
    }

    private var title: some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Image(systemName: isMarkedActive ? "book.fill" : "doc.text")
                .font(.pinkha(.caption))
                .foregroundStyle(accent)
            if let icon = card.leaf.icon {
                IconView(icon: icon, size: titleSize)
            }
            Text(verbatim: card.displayTitle)
                .lineLimit(textSize.isAccessibilitySize ? 2 : 1)
                .truncationMode(.tail)
        }
        .font(.system(size: titleSize, weight: isMarkedActive ? .bold : .semibold))
        .foregroundStyle(isMarkedActive ? AnyShapeStyle(accent) : AnyShapeStyle(.primary))
        .animation(reduceMotion ? nil : .easeInOut(duration: 0.3), value: isMarkedActive)
        .padding(.horizontal, spacing.xs)
    }

    // MARK: - The page

    private var face: some View {
        Button(action: open) {
            Color.clear
                .aspectRatio(Self.pageRatio, contentMode: .fit)
                .overlay(alignment: .top) { CardPage(card: card, picture: pictures?.ready(card.id)) }
                .background(Color.pinkhaSurface)
                .clipShape(.rect(cornerRadius: PinkhaRadius.page, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: PinkhaRadius.page, style: .continuous)
                        .strokeBorder(isSelected == true ? accent : .primary.opacity(0.08),
                                      lineWidth: isSelected == true ? 3 : 0.5)
                }
                .overlay {
                    ReadingOutline()
                        .opacity(isMarkedActive && !isOutlineArriving ? 1 : 0)
                        .animation(nil, value: isOutlineArriving)
                }
                .shadow(color: .black.opacity(isHeld || isLiftImage ? 0 : 0.25), radius: 8, y: 4)
                .contentShape(.rect(cornerRadius: PinkhaRadius.page))
                .pinkhaHoverCard(cornerRadius: PinkhaRadius.page)
        }
        .buttonStyle(.pinkhaPress(in: .rect(cornerRadius: PinkhaRadius.page, style: .continuous)))
    }

    @ViewBuilder
    private var selectionMark: some View {
        if let isSelected {
            Image(systemName: isSelected ? "checkmark.circle.fill" : "circle")
                .font(.pinkha(.title3).weight(.semibold))
                .symbolRenderingMode(.palette)
                .foregroundStyle(
                    isSelected ? AnyShapeStyle(.background) : AnyShapeStyle(.primary),
                    isSelected ? AnyShapeStyle(accent) : AnyShapeStyle(.clear))
                .background { if !isSelected { Circle().fill(.regularMaterial) } }
                .frame(width: markDiameter, height: markDiameter)
                .padding(spacing.s)
                .contentTransition(.symbolEffect(.replace))
                .allowsHitTesting(false)
        }
    }

    // MARK: - The swipe that closes

    private var swipeToClose: LeftSwipe {
        LeftSwipe(
            isEnabled: isSelected == nil,
            onChange: { translation in
                if !isLifted {
                    lift(true)
                    withAnimation(.spring(duration: 0.25, bounce: 0.2)) { isLifted = true }
                }
                swipe = min(translation, 0)
                isPastThreshold = -swipe > width * Self.closingFraction
            },
            onEnd: { translation, velocity in
                isPastThreshold = false
                let projected = translation + velocity * 0.25
                let isFlung = velocity < -Self.flingSpeed && -projected > width * 0.5
                guard isFlung || -translation > width * Self.closingFraction else { return settle() }
                close()
            },
            onCancel: {
                isPastThreshold = false
                settle()
            })
    }

    /// Closed by a swipe, then put back.
    private func comeBack() {
        guard swipe != 0 || isLifted else { return }
        settle()
    }

    private func settle() {
        withAnimation(.spring(duration: 0.5, bounce: 0.12)) {
            swipe = 0
            isLifted = false
        } completion: {
            lift(false)
        }
    }
}

extension RecentCardFfi {
    var displayTitle: String {
        leaf.titlePlain.isEmpty ? String(localized: "Untitled") : leaf.titlePlain
    }
}

/// What a card shows: the picture of its page, from the line read; or, until
/// there is one, the leaf's icon and title set as a page would.
struct CardPage: View {
    let card: RecentCardFfi
    let picture: PagePicture?

    @Environment(CardPictures.self) private var pictures: CardPictures?
    @State private var loaded: PagePicture?

    var body: some View {
        GeometryReader { box in
            if let picture = picture ?? loaded {
                PicturedPage(picture: picture, width: box.size.width, headroom: 1)
            } else {
                VStack(alignment: .leading, spacing: 6) {
                    if let icon = card.leaf.icon { IconView(icon: icon, size: 34) }
                    Text(verbatim: card.displayTitle)
                        .font(.pinkha(.headline))
                        .foregroundStyle(.primary)
                        .lineLimit(4)
                }
                .padding(14)
            }
        }
        .task(id: "\(card.id) \(pictures?.version(of: card.id) ?? 0)") {
            guard picture == nil else { return }
            loaded = await pictures?.load(card.id)
        }
    }
}

/// A page's picture at any width. `headroom`: how much of the room above the
/// text is cut, all of it in a card, none of it once the page is open.
struct PicturedPage: View {
    let picture: PagePicture
    let width: CGFloat
    let headroom: CGFloat

    var body: some View {
        let scale = width / max(picture.pageWidth, 1)
        Image(uiImage: picture.image)
            .resizable()
            .interpolation(.high)
            .frame(width: width, height: width * picture.image.size.height / max(picture.image.size.width, 1))
            .offset(y: -picture.headroom * scale * headroom)
    }
}

/// The frame of the card being read. It belongs to the card, which gives way,
/// slides and rises with it; the page draws one only while it goes from a card
/// to the next.
struct ReadingOutline: View {
    @Environment(AppSettings.self) private var settings

    var body: some View {
        RoundedRectangle(cornerRadius: PinkhaRadius.page, style: .continuous)
            .strokeBorder(settings.accentColor, lineWidth: 3)
            .shadow(color: settings.accentColor.opacity(0.55), radius: 8)
            .allowsHitTesting(false)
    }
}

/// The page of a card without its title: what is lifted, and what the menu
/// raises.
struct FaceOnly: Shape {
    let below: CGFloat
    let cornerRadius: CGFloat

    func path(in rect: CGRect) -> Path {
        let face = CGRect(x: rect.minX, y: rect.minY, width: rect.width, height: max(0, rect.height - below))
        return Path(roundedRect: face, cornerRadius: cornerRadius, style: .continuous)
    }
}

/// A pinned card: a capsule in the colours of the other theme, above the
/// grid.
struct PinnedCard: View {
    let card: RecentCardFfi
    let isSelected: Bool?
    let isActive: Bool
    let open: () -> Void

    @Environment(AppSettings.self) private var settings
    private var spacing = PinkhaSpacing()
    @ScaledMetric(relativeTo: .caption) private var pinDiameter: CGFloat = 26

    init(card: RecentCardFfi, isSelected: Bool?, isActive: Bool, open: @escaping () -> Void) {
        self.card = card
        self.isSelected = isSelected
        self.isActive = isActive
        self.open = open
    }

    var body: some View {
        Button(action: open) {
            HStack(spacing: spacing.s) {
                if let icon = card.leaf.icon {
                    IconView(icon: icon, textStyle: .body)
                } else {
                    Image(systemName: isActive ? "book.fill" : "doc.text.fill").font(.pinkha(.caption))
                }
                Text(verbatim: card.displayTitle).lineLimit(1).fontWeight(isActive ? .bold : .semibold)
                Image(systemName: isSelected == true ? "checkmark" : "pin.fill")
                    .font(.pinkha(.caption2).weight(.bold))
                    .frame(width: pinDiameter, height: pinDiameter)
                    .background(.background.opacity(0.18), in: Circle())
            }
            .font(.pinkha(.body))
            .foregroundStyle(.background)
            .padding(.leading, spacing.m)
            .padding(.trailing, spacing.xs + 2)
            .frame(minHeight: 44)
            .frame(maxWidth: 260)
            .background(Capsule().fill(.primary))
            .overlay {
                Capsule().strokeBorder(
                    isSelected == true || (isActive && isSelected == nil) ? settings.accentColor : .clear, lineWidth: 3)
            }
            .contentShape(Capsule())
        }
        .buttonStyle(.pinkhaPress(in: .capsule))
        .accessibilityLabel(Text(verbatim: card.displayTitle))
        .accessibilityValue(isActive && isSelected == nil ? Text("Pinned leaf, reading") : Text("Pinned leaf"))
        .accessibilityAddTraits(isSelected == true ? .isSelected : [])
        .accessibilityIdentifier("pinned-card")
    }
}

/// The last place of the grid: where the next leaf goes.
struct NewCard: View {
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            Color.clear
                .aspectRatio(RecentCardView.pageRatio, contentMode: .fit)
                .overlay {
                    Image(systemName: "plus").font(.pinkha(.title).weight(.light)).foregroundStyle(.primary)
                }
                .background {
                    RoundedRectangle(cornerRadius: PinkhaRadius.page, style: .continuous)
                        .strokeBorder(.primary.opacity(0.3), style: StrokeStyle(lineWidth: 1.5, dash: [6, 5]))
                }
                .contentShape(.rect(cornerRadius: PinkhaRadius.page))
        }
        .buttonStyle(.pinkhaPress(in: .rect(cornerRadius: PinkhaRadius.page, style: .continuous)))
        .accessibilityLabel(Text("Open another leaf"))
        .accessibilityIdentifier("new-card")
    }
}
