import UIKit
import PinkhaCore

// ── Suggestion bar ────────────────────────────────────────────────────────────
//
// Floating glass capsule right above the keyboard pill, while the user types
// an `@`-mention or a `/` command: a horizontal scroll of chips that filter as
// more letters come. Tapping a chip hands its index to the coordinator.
//
// It is a subview of the input-accessory container (see `showSuggestionBar`),
// so it always rides with the keyboard.
final class SuggestionBar: UIView {

    struct Chip: Equatable {
        let title: String
        let symbol: String
    }

    var onPick: ((Int) -> Void)?
    var onDismiss: (() -> Void)?

    static let height: CGFloat = 44

    private let pill = UIView()
    private let glass = UIVisualEffectView(effect: UIGlassEffect())
    private let scroll = UIScrollView()
    private let closeButton = UIButton(type: .system)
    private var chipButtons: [UIButton] = []

    private let sideMargin: CGFloat = 12
    private let chipHeight: CGFloat = 34
    private let chipPadding: CGFloat = 12
    private let chipGap: CGFloat = 6

    init() {
        super.init(frame: .zero)
        backgroundColor = .clear
        autoresizingMask = [.flexibleWidth]
        accessibilityIdentifier = "suggestion-bar"

        pill.backgroundColor = .clear
        pill.layer.cornerRadius = Self.height / 2
        pill.layer.masksToBounds = true
        scroll.showsHorizontalScrollIndicator = false
        scroll.backgroundColor = .clear

        closeButton.setImage(
            UIImage(systemName: "xmark", withConfiguration:
                        UIImage.SymbolConfiguration(pointSize: 15, weight: .semibold)),
            for: .normal)
        closeButton.tintColor = .label
        closeButton.accessibilityLabel = NSLocalizedString(
            "Close", bundle: .main, comment: "Closes the suggestions above the keyboard")
        closeButton.accessibilityIdentifier = "suggestion-bar-close"
        closeButton.addAction(UIAction { [weak self] _ in self?.onDismiss?() }, for: .touchUpInside)

        for view in [pill, glass, scroll, closeButton] {
            view.translatesAutoresizingMaskIntoConstraints = false
        }
        addSubview(pill)
        for view in [glass, scroll, closeButton] { pill.addSubview(view) }

        NSLayoutConstraint.activate([
            pill.leadingAnchor.constraint(equalTo: leadingAnchor, constant: sideMargin),
            pill.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -sideMargin),
            pill.topAnchor.constraint(equalTo: topAnchor),
            pill.bottomAnchor.constraint(equalTo: bottomAnchor),
            glass.leadingAnchor.constraint(equalTo: pill.leadingAnchor),
            glass.trailingAnchor.constraint(equalTo: pill.trailingAnchor),
            glass.topAnchor.constraint(equalTo: pill.topAnchor),
            glass.bottomAnchor.constraint(equalTo: pill.bottomAnchor),
            closeButton.trailingAnchor.constraint(equalTo: pill.trailingAnchor),
            closeButton.topAnchor.constraint(equalTo: pill.topAnchor),
            closeButton.bottomAnchor.constraint(equalTo: pill.bottomAnchor),
            closeButton.widthAnchor.constraint(equalToConstant: Self.height),
            scroll.leadingAnchor.constraint(equalTo: pill.leadingAnchor, constant: 8),
            scroll.trailingAnchor.constraint(equalTo: closeButton.leadingAnchor),
            scroll.topAnchor.constraint(equalTo: pill.topAnchor),
            scroll.bottomAnchor.constraint(equalTo: pill.bottomAnchor),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    /// Lays out one button per chip, `highlighted` being the one Return picks.
    /// Cheap enough to call on every keystroke.
    func setChips(_ chips: [Chip], highlighted: Int? = nil) {
        chipButtons.forEach { $0.removeFromSuperview() }
        chipButtons.removeAll()
        var x: CGFloat = 0
        for (index, chip) in chips.enumerated() {
            let button = makeButton(chip, isHighlighted: index == highlighted)
            button.addAction(UIAction { [weak self] _ in self?.onPick?(index) }, for: .touchUpInside)
            let width = max(chipHeight, button.intrinsicContentSize.width)
            button.frame = CGRect(x: x, y: (Self.height - chipHeight) / 2,
                                  width: width, height: chipHeight)
            scroll.addSubview(button)
            chipButtons.append(button)
            x += width + chipGap
        }
        scroll.contentSize = CGSize(width: x, height: Self.height)
        layoutIfNeeded()
        if let highlighted, chipButtons.indices.contains(highlighted) {
            scroll.scrollRectToVisible(chipButtons[highlighted].frame, animated: false)
        } else {
            scroll.setContentOffset(.zero, animated: false)
        }
    }

    private func makeButton(_ chip: Chip, isHighlighted: Bool) -> UIButton {
        var config = UIButton.Configuration.plain()
        var title = AttributedString(chip.title)
        // As large as the text being typed, up to what the bar holds.
        let size = min(UIFont.pinkhaPreferred(forTextStyle: .body).pointSize, 24)
        title.font = .systemFont(ofSize: size, weight: .medium)
        config.attributedTitle = title
        config.image = UIImage(systemName: chip.symbol, withConfiguration:
                                UIImage.SymbolConfiguration(pointSize: size * 0.85, weight: .medium))
        config.imagePadding = 5
        config.contentInsets = NSDirectionalEdgeInsets(
            top: 0, leading: chipPadding, bottom: 0, trailing: chipPadding)
        // Inverted rather than tinted: the strongest contrast in both modes.
        config.baseForegroundColor = isHighlighted ? .systemBackground : .label
        config.background.backgroundColor = isHighlighted ? .label : .tertiarySystemFill
        config.background.cornerRadius = chipHeight / 2
        let button = UIButton(configuration: config)
        button.accessibilityLabel = chip.title
        button.accessibilityIdentifier = "suggestion-chip"
        if isHighlighted { button.accessibilityTraits.insert(.selected) }
        return button
    }
}
