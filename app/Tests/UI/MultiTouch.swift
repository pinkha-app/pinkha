import XCTest

/// Several fingers held still at chosen points. XCTest has no public call for
/// it: `rotate` and `pinch` choose their own points and move the fingers. This
/// uses the event record they are built on, found at run time, so a missing
/// class or method skips the test instead of breaking the build.
enum MultiTouch {
    static func press(_ points: [CGPoint], for duration: TimeInterval) throws {
        let record = try make("XCSynthesizedEventRecord", "initWithName:interfaceOrientation:") {
            typealias Init = @convention(c) (AnyObject, Selector, NSString, Int) -> Unmanaged<AnyObject>
            return unsafeBitCast($0, to: Init.self)($1, $2, "press", 1).takeRetainedValue()
        }
        for point in points {
            let path = try make("XCPointerEventPath", "initForTouchAtPoint:offset:") {
                typealias Init = @convention(c) (AnyObject, Selector, CGPoint, Double) -> Unmanaged<AnyObject>
                return unsafeBitCast($0, to: Init.self)($1, $2, point, 0).takeRetainedValue()
            }
            let lift = NSSelectorFromString("liftUpAtOffset:")
            typealias Lift = @convention(c) (AnyObject, Selector, Double) -> Void
            unsafeBitCast(try implementation(of: lift, in: path), to: Lift.self)(path, lift, duration)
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
