import Testing
import SwiftUI
import UIKit
import PinkhaCore
@testable import LeafFeature

// `pinkhaSoftScrollEdges()` is applied once at the root of the app, which
// covers every tab and every pushed screen, and once at the root of each
// scrolling sheet, because a sheet does not inherit it. SwiftUI keeps the
// style it was given to itself, so the only place it can be read back is
// where it lands: the UIKit scroll view behind a `List` or a `ScrollView`,
// whose `topEdgeEffect.style` and `bottomEdgeEffect.style` are what the
// system draws.
//
// The baseline test is what makes the others mean something: without the
// modifier the same probe has to read something other than `.soft`.

@MainActor
@Suite("Soft scroll edges — the style reaches the UIKit scroll view")
struct SoftScrollEdgesTests {

    @Test func aListWithoutTheModifierKeepsTheSystemStyle() async throws {
        let host = Host(SampleList())
        defer { host.close() }
        let scroll = try #require(await host.contentScrollView())
        #expect(scroll.topEdgeEffect.style != .soft)
    }

    @Test func aListUnderTheModifierIsSoftAtTopAndBottom() async throws {
        let host = Host(SampleList().pinkhaSoftScrollEdges())
        defer { host.close() }
        let scroll = try #require(await host.contentScrollView())
        #expect(scroll.topEdgeEffect.style == .soft)
        #expect(scroll.bottomEdgeEffect.style == .soft)
    }

    /// The app applies it above the `TabView`, so the screens get it through
    /// a navigation container, never directly.
    @Test func theStyleCrossesANavigationStackAndATabView() async throws {
        let root = TabView {
            Tab("Library", systemImage: "books.vertical") {
                NavigationStack { SampleList().navigationTitle("Library") }
            }
        }
        .pinkhaSoftScrollEdges()
        let host = Host(root)
        defer { host.close() }
        let scroll = try #require(await host.contentScrollView())
        #expect(scroll.topEdgeEffect.style == .soft)
    }

    /// A `ScrollView` is backed by a different UIKit class than a `List`.
    @Test func aScrollViewIsSoftToo() async throws {
        let root = NavigationStack {
            ScrollView {
                LazyVStack { ForEach(0..<80, id: \.self) { Text("Row \($0)") } }
            }
        }
        .pinkhaSoftScrollEdges()
        let host = Host(root)
        defer { host.close() }
        let scroll = try #require(await host.contentScrollView())
        #expect(scroll.topEdgeEffect.style == .soft)
    }

    /// Why each sheet applies the modifier itself. Measured on iOS 27.2: a
    /// sheet presented below the root does not inherit the style, unlike a
    /// pushed screen. If this starts failing, the platform now propagates it,
    /// and the per-sheet copies can go.
    @Test func aSheetDoesNotInheritItFromTheRoot() async throws {
        let root = Color.clear
            .sheet(isPresented: .constant(true)) {
                NavigationStack { SampleList().navigationTitle("Sheet") }
            }
            .pinkhaSoftScrollEdges()
        let host = Host(root)
        defer { host.close() }
        let scroll = try #require(await host.contentScrollView(inPresented: true))
        #expect(await !host.settles { scroll.topEdgeEffect.style == .soft })
    }

    /// The same sheet, the modifier at its own root.
    @Test func aSheetCarryingTheModifierIsSoft() async throws {
        let root = Color.clear
            .sheet(isPresented: .constant(true)) {
                NavigationStack { SampleList().navigationTitle("Sheet") }
                    .pinkhaSoftScrollEdges()
            }
        let host = Host(root)
        defer { host.close() }
        let scroll = try #require(await host.contentScrollView(inPresented: true))
        #expect(await host.settles { scroll.topEdgeEffect.style == .soft })
    }

    /// A real sheet of the app, presented from a root that does not apply
    /// the modifier: the emoji picker, presented from six places.
    @Test func theAppsEmojiPickerSheetIsSoftOnItsOwn() async throws {
        let root = Color.clear
            .sheet(isPresented: .constant(true)) {
                EmojiPickerSheet(selection: nil, recents: []) { _ in }
                    .environment(AppSettings())
            }
        let host = Host(root)
        defer { host.close() }
        let scroll = try #require(await host.contentScrollView(inPresented: true))
        #expect(await host.settles { scroll.topEdgeEffect.style == .soft })
    }

    private struct SampleList: View {
        var body: some View {
            List {
                Section("Pinned header") {
                    ForEach(0..<60, id: \.self) { Text("Row \($0)") }
                }
            }
        }
    }

    /// A real window, so the hosting controller builds its UIKit hierarchy.
    private final class Host {
        private let window: UIWindow
        private let controller: UIViewController

        init(_ view: some View) {
            controller = UIHostingController(rootView: view)
            window = UIWindow(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
            window.rootViewController = controller
            window.isHidden = false
        }

        func close() {
            controller.presentedViewController?.dismiss(animated: false)
            window.isHidden = true
            window.rootViewController = nil
        }

        /// The tallest scroll view that is not a text view: the screen's
        /// content. Polls, because SwiftUI builds the `List` and presents
        /// sheets over a few run-loop turns.
        func contentScrollView(inPresented: Bool = false) async -> UIScrollView? {
            for _ in 0..<40 {
                window.layoutIfNeeded()
                let root = inPresented ? controller.presentedViewController?.view : controller.view
                if let root,
                   let found = Self.all(UIScrollView.self, in: root)
                       .filter({ !($0 is UITextView) && $0.contentSize.height > 0 })
                       .max(by: { $0.bounds.height < $1.bounds.height }) {
                    return found
                }
                try? await Task.sleep(for: .milliseconds(50))
            }
            return nil
        }

        /// True once `condition` holds, within about a second: a sheet's
        /// content finishes its updates after it is on screen.
        func settles(_ condition: () -> Bool) async -> Bool {
            for _ in 0..<20 {
                window.layoutIfNeeded()
                if condition() { return true }
                try? await Task.sleep(for: .milliseconds(50))
            }
            return false
        }

        private static func all<T: UIView>(_: T.Type, in view: UIView) -> [T] {
            ((view as? T).map { [$0] } ?? []) + view.subviews.flatMap { all(T.self, in: $0) }
        }
    }
}
