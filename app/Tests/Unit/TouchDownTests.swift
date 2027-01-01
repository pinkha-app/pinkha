import Testing
import UIKit
@testable import PinkhaCore

/// A recognizer that stays « possible » once the finger is gone holds every
/// other one back: the list does not scroll any more until the app restarts.
@Suite("The contact of a finger")
@MainActor
struct TouchDownTests {

    private final class MovingList: UIScrollView {
        override var isDecelerating: Bool { true }
    }

    private final class Finger: UITouch {
        var touched: UIView?
        override var view: UIView? { touched }
        override func location(in view: UIView?) -> CGPoint { .zero }
    }

    private func observer(in view: UIView) -> TouchDown.Observer {
        let observer = TouchDown.Observer()
        observer.yieldsToScrolling = true
        view.addGestureRecognizer(observer)
        return observer
    }

    @Test("The finger that stops a moving list is given up at once")
    func stoppingAList() {
        let list = MovingList()
        let observer = observer(in: list)
        let finger = Finger()
        finger.touched = list
        observer.touchesBegan([finger], with: UIEvent())
        #expect(observer.state == .failed)
    }

    @Test("A finger that leaves without being followed ends the wait")
    func leavingUnfollowed() {
        let observer = observer(in: UIView())
        observer.touchesEnded([Finger()], with: UIEvent())
        #expect(observer.state == .failed)
    }

    @Test("A finger on a still list is followed until it leaves")
    func following() {
        let view = UIView()
        let observer = observer(in: view)
        let finger = Finger()
        finger.touched = view
        observer.touchesBegan([finger], with: UIEvent())
        #expect(observer.state == .possible)
        observer.touchesEnded([finger], with: UIEvent())
        #expect(observer.state == .failed)
    }
}
