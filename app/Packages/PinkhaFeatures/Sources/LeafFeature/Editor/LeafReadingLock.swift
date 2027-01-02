import SwiftUI
import UIKit
import UIKit.UIGestureRecognizerSubclass
import PinkhaCore
import PinkhaRichText

// ── « Lock a leaf while reading it » ─────────────────────────────────────────

extension LeafViewModel {
    /// Kept in memory, never written: reading a leaf must not change its date,
    /// nor its file in a vault, and a leaf the reader never locked has to open
    /// unlocked the next time Pinkha starts.
    func lockWhileReading() {
        guard !locked else { return }
        flushAllBursts()
        saveTitle()
        guard conflict == nil, errorMessage == nil else { return }
        isLockedByReading = true
        locked = true
    }

    /// Opens a leaf that reading had locked. Written all the same: « Lock a
    /// leaf when leaving it » may have put that lock on disk since. Rust does
    /// nothing when the leaf is already open there.
    func unlockAfterReading() {
        guard isLockedByReading else { return }
        do {
            try api.updateLeafLocked(id: leafId, locked: false)
            isLockedByReading = false
            locked = false
        } catch { report(error) }
    }

    /// A page just taken has nothing to read yet, only to write.
    var hasSomethingToRead: Bool {
        !blocks.allSatisfy { block in
            if case .text = block.content { return block.spans.allSatisfy(\.content.isEmpty) }
            return false
        }
    }
}

struct LockWhileReadingModifier: ViewModifier {
    let vm: LeafViewModel
    let glimpse: PageGlimpse?
    /// The leaf is in the middle of something that is not reading.
    let isBusy: Bool

    @Environment(AppSettings.self) private var settings
    @Environment(ReaderMode.self) private var readerMode
    @Environment(\.scenePhase) private var scenePhase
    @State private var isWriting = false
    @State private var page = ReadPage()

    /// `nil` when the leaf is to stay as it is. The wait starts over whenever
    /// this changes.
    private struct Wait: Equatable {
        let delay: Int
    }

    private var wait: Wait? {
        guard settings.locksLeafWhileReading, scenePhase == .active, glimpse?.isActive != true,
              !vm.locked, !vm.staysOpen, !isWriting, !isBusy, vm.hasSomethingToRead
        else { return nil }
        return Wait(delay: settings.readingLockDelay)
    }

    func body(content: Content) -> some View {
        content
            .background(ReadPageHost(page: page).frame(width: 0, height: 0))
            .onAppear {
                page.wantsDoubleTap = { [weak vm, settings] in
                    guard let vm, vm.locked else { return false }
                    return vm.isLockedByReading || settings.doubleTapOpensEveryLock
                }
                page.write = write
            }
            .onReceive(Self.editing(UITextView.textDidBeginEditingNotification)) { _ in isWriting = true }
            .onReceive(Self.editing(UITextView.textDidEndEditingNotification)) { _ in
                isWriting = false
                vm.staysOpen = false
            }
            .onDisappear {
                isWriting = false
                vm.staysOpen = false
            }
            .onChange(of: settings.locksLeafWhileReading) { _, isOn in
                if !isOn { vm.unlockAfterReading() }
            }
            .task(id: wait) {
                guard let wait, await page.stayedQuiet(for: .milliseconds(wait.delay), in: vm) else { return }
                withAnimation(ReaderMode.motion) { vm.lockWhileReading() }
            }
    }

    private static func editing(_ name: Notification.Name) -> NotificationCenter.Publisher {
        NotificationCenter.default.publisher(for: name)
    }

    /// The lock and the full text it had brought on go in one change (see
    /// `ReaderMode.exit`), then the caret goes where the finger pointed.
    private func write(in text: UITextView, at offset: Int) {
        if readerMode.isActive { readerMode.exit() }
        withAnimation(ReaderMode.motion) { vm.saveLocked(false) }
        // Until the writing begins: the first keyboard can take longer to come
        // than the delay, and the leaf would lock again under the finger.
        vm.staysOpen = true
        Task { @MainActor in
            // SwiftUI makes the text editable in the update that follows.
            for _ in 0..<30 where !text.isEditable { try? await Task.sleep(for: .milliseconds(16)) }
            if let editor = text.delegate as? RichTextEditorCoordinator {
                if !editor.takeKeyboard(at: offset) { vm.staysOpen = false }
            } else if text.becomeFirstResponder() {
                // A SwiftUI text field: no block of ours to hand over.
                text.selectedRange = NSRange(location: min(offset, text.text.utf16.count), length: 0)
            } else {
                vm.staysOpen = false
            }
        }
    }
}

/// The page as UIKit has it: what is open over it, the finger on it, and the
/// double tap. The rows of a locked leaf take no touch, so none of them can
/// answer for its own text.
@MainActor
final class ReadPage: NSObject, UIGestureRecognizerDelegate {
    private static let step: Duration = .milliseconds(100)

    var wantsDoubleTap: () -> Bool = { false }
    var write: (UITextView, Int) -> Void = { _, _ in }

    private weak var host: UIView?
    private weak var window: UIWindow?
    private weak var controller: UIViewController?
    private let finger = FingerWatch()
    private lazy var doubleTap: UITapGestureRecognizer = {
        let tap = UITapGestureRecognizer(target: self, action: #selector(doubleTapped))
        tap.numberOfTapsRequired = 2
        tap.cancelsTouchesInView = false
        tap.delegate = self
        return tap
    }()

    func attach(from marker: UIView) {
        var responder: UIResponder? = marker
        while let current = responder, !(current is UIViewController) { responder = current.next }
        guard let controller = responder as? UIViewController, let view = controller.view, view !== host else { return }
        detach()
        host = view
        self.controller = controller
        finger.delegate = self
        // On the window: a button of the bar is the screen being touched too.
        window = marker.window
        window?.addGestureRecognizer(finger)
        view.addGestureRecognizer(doubleTap)
    }

    func detach() {
        window?.removeGestureRecognizer(finger)
        host?.removeGestureRecognizer(doubleTap)
        window = nil
        host = nil
        controller = nil
    }

    /// False when the wait was called off. The whole delay runs again after a
    /// touch, a change of the page, the page's own arrival on screen, and
    /// anything opened over it.
    func stayedQuiet(for delay: Duration, in vm: LeafViewModel) async -> Bool {
        let clock = ContinuousClock()
        var quiet = QuietSpell(since: clock.now)
        var blocks = vm.blocks
        while true {
            let left = quiet.left(of: delay, at: clock.now)
            do { try await clock.sleep(for: max(min(left, Self.step), .milliseconds(10))) } catch { return false }
            if let touch = finger.lastTouch { quiet.broken(at: touch) }
            if vm.blocks != blocks || finger.isDown || isCovered {
                blocks = vm.blocks
                quiet.broken(at: clock.now)
            } else if quiet.left(of: delay, at: clock.now) <= .zero {
                return true
            }
        }
    }

    /// The page still arriving, a sheet, an alert, a menu, or a row slid aside
    /// to show its actions.
    private var isCovered: Bool {
        guard let controller, let window = host?.window else { return true }
        if controller.transitionCoordinator != nil || controller.presentedViewController != nil { return true }
        if window.subviews.contains(where: { $0 is PageCurtain }) { return true }
        if window.subviews.contains(where: { String(describing: type(of: $0)).contains("ContextMenu") }) { return true }
        return Self.lists(in: controller.view).contains { list in
            list.visibleCells.contains { $0.configurationState.isSwiped }
        }
    }

    private static func lists(in view: UIView) -> [UICollectionView] {
        if let list = view as? UICollectionView { return [list] }
        return view.subviews.flatMap(lists)
    }

    @objc private func doubleTapped(_ tap: UITapGestureRecognizer) {
        guard let host, let text = Self.text(at: tap.location(in: host), in: host),
              let caret = text.closestPosition(to: tap.location(in: text)) else { return }
        write(text, text.offset(from: text.beginningOfDocument, to: caret))
    }

    private static func text(at point: CGPoint, in view: UIView) -> UITextView? {
        guard !view.isHidden, view.alpha > 0.01, view.bounds.contains(point) else { return nil }
        if let text = view as? UITextView { return text }
        return view.subviews.reversed().lazy
            .compactMap { text(at: $0.convert(point, from: view), in: $0) }.first
    }

    func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        recognizer === finger || wantsDoubleTap()
    }

    func gestureRecognizer(
        _ recognizer: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
    ) -> Bool { true }
}

/// How long nothing has happened.
struct QuietSpell {
    private(set) var since: ContinuousClock.Instant

    init(since: ContinuousClock.Instant) { self.since = since }

    mutating func broken(at instant: ContinuousClock.Instant) { since = max(since, instant) }

    func left(of delay: Duration, at now: ContinuousClock.Instant) -> Duration { delay - (now - since) }
}

/// Laid over a page while it is brought on screen: it is not read yet.
public final class PageCurtain: UIView {}

/// Knows whether a finger is on the screen and when one last was, and
/// recognises nothing.
private final class FingerWatch: UIGestureRecognizer {
    private(set) var isDown = false
    private(set) var lastTouch: ContinuousClock.Instant?

    init() {
        super.init(target: nil, action: nil)
        cancelsTouchesInView = false
        delaysTouchesEnded = false
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        isDown = true
        lastTouch = .now
    }
    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) { liftIfLast(event) }
    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) { liftIfLast(event) }

    private func liftIfLast(_ event: UIEvent) {
        let isLast = event.touches(for: self)?.allSatisfy { $0.phase == .ended || $0.phase == .cancelled } ?? true
        if isLast { state = .failed }
    }

    override func reset() {
        super.reset()
        if isDown { lastTouch = .now }
        isDown = false
    }

    override func canBePrevented(by preventingGestureRecognizer: UIGestureRecognizer) -> Bool { false }
    override func canPrevent(_ preventedGestureRecognizer: UIGestureRecognizer) -> Bool { false }
}

private struct ReadPageHost: UIViewRepresentable {
    let page: ReadPage

    func makeUIView(context: Context) -> Marker { Marker(page: page) }
    func updateUIView(_ marker: Marker, context: Context) {}
    static func dismantleUIView(_ marker: Marker, coordinator: ()) { marker.page.detach() }

    final class Marker: UIView {
        let page: ReadPage

        init(page: ReadPage) {
            self.page = page
            super.init(frame: .zero)
            isUserInteractionEnabled = false
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { nil }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            if window == nil { page.detach() } else { page.attach(from: self) }
        }
    }
}
