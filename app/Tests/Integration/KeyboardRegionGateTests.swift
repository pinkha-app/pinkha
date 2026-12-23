import Testing
import SwiftUI
import UIKit
@testable import LeafFeature

// Issue #530: SwiftUI can keep the keyboard's safe area after the keyboard
// has gone, which leaves the undo pill and the edit button mid-screen. That
// stale value cannot be planted from outside — SwiftUI ignores synthetic
// keyboard notifications (measured) — so a real keyboard stands in for it:
// with the gate closed, not even a keyboard that is really there takes room.

@MainActor
@Suite("Keyboard region gate — no keyboard, no room taken")
struct KeyboardRegionGateTests {

    @Observable final class Probe {
        var keyboardVisible = true
        var usableHeight: CGFloat = 0
    }

    private struct Page: View {
        let probe: Probe
        var body: some View {
            ZStack(alignment: .bottom) {
                Color.clear
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { probe.usableHeight = $0 }
                TextField("Text", text: .constant(""))
            }
            .modifier(KeyboardRegionGate(keyboardVisible: probe.keyboardVisible))
        }
    }

    @Test func aClosedGateGivesTheRoomBackWhateverSwiftUIBelieves() async throws {
        let probe = Probe()
        let scene = try #require(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        window.rootViewController = UIHostingController(rootView: Page(probe: probe))
        window.makeKeyAndVisible()
        defer { window.isHidden = true }

        try await settle { probe.usableHeight > 0 }
        let full = probe.usableHeight

        let field = try #require(Self.textField(in: window))
        #expect(field.becomeFirstResponder())
        defer { field.resignFirstResponder() }
        try await settle { probe.usableHeight < full - 100 }
        // The open gate leaves keyboard avoidance as it was.
        try #require(probe.usableHeight < full - 100, "no software keyboard on this simulator")

        probe.keyboardVisible = false
        try await settle { probe.usableHeight == full }
        #expect(field.isFirstResponder)
        #expect(probe.usableHeight == full)
    }

    private func settle(until done: () -> Bool) async throws {
        for _ in 0..<60 where !done() { try await Task.sleep(for: .milliseconds(50)) }
    }

    private static func textField(in view: UIView) -> UITextField? {
        if let field = view as? UITextField { return field }
        for child in view.subviews { if let found = textField(in: child) { return found } }
        return nil
    }
}
