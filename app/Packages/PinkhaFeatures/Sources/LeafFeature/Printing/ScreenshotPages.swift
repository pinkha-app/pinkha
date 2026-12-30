import UIKit

/// Answers the « Full Page » of the system's screenshot editor with the whole
/// leaf, as Mail does with a message. One per scene; the leaf on screen says
/// what there is to print.
@MainActor
final class ScreenshotPages: NSObject, UIScreenshotServiceDelegate {
    /// What the service is given: pages, and where the screen is in them.
    struct Answer {
        let pdf: Data
        let page: Int
        /// In the page's own coordinates, from its bottom left.
        let visible: CGRect
    }

    private weak var owner: AnyObject?
    private var answer: (() async throws -> Answer)?

    /// The service holds its delegate weakly: the scene keeps it.
    static func of(_ scene: UIWindowScene) -> ScreenshotPages {
        if let known = objc_getAssociatedObject(scene, &key) as? ScreenshotPages { return known }
        let pages = ScreenshotPages()
        objc_setAssociatedObject(scene, &key, pages, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        scene.screenshotService?.delegate = pages
        return pages
    }
    private static var key: UInt8 = 0

    func show(_ owner: AnyObject, answer: @escaping () async throws -> Answer) {
        self.owner = owner
        self.answer = answer
    }

    /// A leaf that goes after the next one came changes nothing.
    func hide(_ owner: AnyObject) {
        guard self.owner === owner else { return }
        self.owner = nil
        answer = nil
    }

    /// The editor waits for the call: every way out makes it.
    func screenshotService(_ service: UIScreenshotService,
                           generatePDFRepresentationWithCompletion done: @escaping (Data?, Int, CGRect) -> Void) {
        respond(done)
    }

    func respond(_ done: @escaping (Data?, Int, CGRect) -> Void) {
        guard owner != nil, let answer else { return done(nil, 0, .zero) }
        Task {
            let made = try? await answer()
            done(made?.pdf, made?.page ?? 0, made?.visible ?? .zero)
        }
    }
}
