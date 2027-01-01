import XCTest

/// Several fingers at chosen points, each at its own time. XCTest has no public call for
/// it: `rotate` and `pinch` choose their own points and move the fingers. This
/// uses the event record they are built on, found at run time, so a missing
/// class or method skips the test instead of breaking the build.
enum MultiTouch {
    /// A finger's path: where it touches, then where it is at each time.
    struct Finger {
        let start: CGPoint
        let touchesAt: TimeInterval
        var moves: [(to: CGPoint, at: TimeInterval)] = []
        let liftsAt: TimeInterval

        /// Holds still, goes to `end`, waits there.
        static func drag(_ start: CGPoint, to end: CGPoint, holdFor hold: TimeInterval,
                         liftsAt: TimeInterval) -> Finger {
            let steps = 24
            let travel = (1...steps).map { step in
                let part = CGFloat(step) / CGFloat(steps)
                return (to: CGPoint(x: start.x + (end.x - start.x) * part, y: start.y + (end.y - start.y) * part),
                        at: hold + 0.6 * Double(part))
            }
            // Without these, the next finger lands as soon as this one rests.
            let rest = stride(from: hold + 0.7, to: liftsAt - 0.05, by: 0.1).enumerated().map { index, time in
                (to: CGPoint(x: end.x + CGFloat(index % 2), y: end.y), at: time)
            }
            return Finger(start: start, touchesAt: 0, moves: travel + rest, liftsAt: liftsAt)
        }

        static func tap(_ point: CGPoint, at time: TimeInterval) -> Finger {
            Finger(start: point, touchesAt: time, liftsAt: time + 0.08)
        }

        static func swipe(_ start: CGPoint, to end: CGPoint, at time: TimeInterval) -> Finger {
            let steps = 12
            return Finger(start: start, touchesAt: time, moves: (1...steps).map { step in
                let part = CGFloat(step) / CGFloat(steps)
                return (CGPoint(x: start.x + (end.x - start.x) * part, y: start.y + (end.y - start.y) * part),
                        time + 0.25 * Double(part))
            }, liftsAt: time + 0.27)
        }
    }

    static func press(_ points: [CGPoint], for duration: TimeInterval) throws {
        try perform(points.map { Finger(start: $0, touchesAt: 0, liftsAt: duration) })
    }

    static func perform(_ fingers: [Finger]) throws {
        let record = try make("XCSynthesizedEventRecord", "initWithName:interfaceOrientation:") {
            typealias Init = @convention(c) (AnyObject, Selector, NSString, Int) -> Unmanaged<AnyObject>
            return unsafeBitCast($0, to: Init.self)($1, $2, "fingers", 1).takeRetainedValue()
        }
        for finger in fingers {
            let path = try make("XCPointerEventPath", "initForTouchAtPoint:offset:") {
                typealias Init = @convention(c) (AnyObject, Selector, CGPoint, Double) -> Unmanaged<AnyObject>
                return unsafeBitCast($0, to: Init.self)($1, $2, finger.start, finger.touchesAt).takeRetainedValue()
            }
            let move = NSSelectorFromString("moveToPoint:atOffset:")
            typealias Move = @convention(c) (AnyObject, Selector, CGPoint, Double) -> Void
            for step in finger.moves {
                unsafeBitCast(try implementation(of: move, in: path), to: Move.self)(path, move, step.to, step.at)
            }
            let lift = NSSelectorFromString("liftUpAtOffset:")
            typealias Lift = @convention(c) (AnyObject, Selector, Double) -> Void
            unsafeBitCast(try implementation(of: lift, in: path), to: Lift.self)(path, lift, finger.liftsAt)
            _ = record.perform(NSSelectorFromString("addPointerEventPath:"), with: path)
        }
        let synthesize = NSSelectorFromString("synthesizeWithError:")
        typealias Synthesize = @convention(c) (AnyObject, Selector, UnsafeMutablePointer<NSError?>?) -> Bool
        var error: NSError?
        let sent = unsafeBitCast(try implementation(of: synthesize, in: record), to: Synthesize.self)(
            record, synthesize, &error)
        if !sent { throw error ?? XCTSkip("the event was not sent") as NSError }
    }

    private static func make(
        _ className: String, _ initializer: String,
        _ call: (IMP, AnyObject, Selector) -> AnyObject
    ) throws -> AnyObject {
        guard let type = NSClassFromString(className) as? NSObject.Type,
              let blank = (type as AnyObject).perform(NSSelectorFromString("alloc"))?.takeUnretainedValue()
        else { throw XCTSkip("\(className) is not in this XCTest") }
        let selector = NSSelectorFromString(initializer)
        return call(try implementation(of: selector, in: blank), blank, selector)
    }

    private static func implementation(of selector: Selector, in object: AnyObject) throws -> IMP {
        guard let method = class_getInstanceMethod(object_getClass(object), selector) else {
            throw XCTSkip("\(selector) is not in this XCTest")
        }
        return method_getImplementation(method)
    }
}
