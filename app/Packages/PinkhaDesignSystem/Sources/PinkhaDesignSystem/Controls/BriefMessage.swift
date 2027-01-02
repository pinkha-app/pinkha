import Observation
import PinkhaCore
import SwiftUI

/// A word after an action, that goes away by itself. `undo` puts back what
/// the action did; without it there is no button.
public struct BriefMessage: Identifiable {
    public let id = UUID()
    public let text: String
    public let systemImage: String
    public let undo: (@MainActor () -> Void)?

    public init(_ text: String, systemImage: String, undo: (@MainActor () -> Void)? = nil) {
        self.text = text
        self.systemImage = systemImage
        self.undo = undo
    }

    /// The time to read it and to reach « Undo ». Large text reads slower, and
    /// VoiceOver must say it, then let the reader swipe to the button: one
    /// delay for everyone would keep « Undo » for those who see well.
    public func duration(isLargeText: Bool, isVoiceOverRunning: Bool) -> Duration {
        let reading = 2.5 + Double(text.count) * 0.06
        let base = max(reading + (undo == nil ? 0 : 2), 3.5)
        if isVoiceOverRunning, undo != nil { return .seconds(max(base * 2, 15)) }
        return .seconds(isLargeText || isVoiceOverRunning ? base * 2 : base)
    }
}

/// The one place a brief message is shown from. One at a time: a queue would
/// offer to undo something the reader has moved on from.
@MainActor
@Observable
public final class BriefMessages {
    public private(set) var current: BriefMessage?

    /// What can show the message, the last one in front: a sheet covers the
    /// screen under it, and the message shows on the sheet while it is there.
    private var hosts: [UUID] = []
    @ObservationIgnored private var announcedId: BriefMessage.ID?

    public init() {}

    /// Attaching again moves the host in front, without a second entry.
    func attach(_ host: UUID) {
        hosts.removeAll { $0 == host }
        hosts.append(host)
    }

    /// With nowhere left to show, the message is gone: coming back later to
    /// an offer to undo would be puzzling.
    func detach(_ host: UUID) {
        hosts.removeAll { $0 == host }
        if hosts.isEmpty { current = nil }
    }

    func isInFront(_ host: UUID) -> Bool { hosts.last == host }

    /// True once per message: going from a sheet to the screen under it does
    /// not say it again.
    func claimAnnouncement(of id: BriefMessage.ID) -> Bool {
        guard announcedId != id else { return false }
        announcedId = id
        return true
    }

    public func show(_ message: BriefMessage) { current = message }

    /// Only the one named: the delay of a message must not take away the one
    /// that replaced it.
    public func dismiss(_ id: BriefMessage.ID) {
        if current?.id == id { current = nil }
    }

    public func undoCurrent() {
        guard let message = current else { return }
        current = nil
        message.undo?()
    }
}

extension View {
    /// Shows the messages at the bottom of this view, within thumb's reach.
    ///
    /// A section of the tab bar passes `isShowing`: a tab that is not the
    /// selected one can appear after the one on screen, and would take the
    /// message with it. `lift` keeps the message above what floats at the foot
    /// of the screen.
    @ViewBuilder
    public func briefMessages(_ messages: BriefMessages?, isShowing: Bool = true, lift: CGFloat = 0) -> some View {
        if let messages {
            modifier(BriefMessagesHost(messages: messages, isShowing: isShowing, lift: lift))
        } else {
            self
        }
    }
}

private struct BriefMessagesHost: ViewModifier {
    let messages: BriefMessages
    let isShowing: Bool
    let lift: CGFloat

    @State private var id = UUID()
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.accessibilityVoiceOverEnabled) private var isVoiceOverRunning
    @Environment(\.dynamicTypeSize) private var textSize

    private var shown: BriefMessage? { messages.isInFront(id) ? messages.current : nil }

    func body(content: Content) -> some View {
        content
            .onAppear { if isShowing { messages.attach(id) } }
            .onDisappear { messages.detach(id) }
            .onChange(of: isShowing) { _, shows in
                if shows { messages.attach(id) } else { messages.detach(id) }
            }
            .overlay(alignment: .bottom) {
                ZStack(alignment: .bottom) {
                    if let message = shown {
                        BriefMessageCapsule(message: message, messages: messages)
                            .id(message.id)
                            .transition(
                                reduceMotion ? .opacity : .offset(y: 40).combined(with: .opacity))
                    }
                }
                .padding(.bottom, lift)
                .animation(reduceMotion ? .easeOut(duration: 0.2) : PinkhaMotion.settle, value: shown?.id)
            }
            // On the content, which is always there: on the capsule, the
            // delay would leave with it.
            .task(id: shown?.id) {
                guard let message = shown else { return }
                if messages.claimAnnouncement(of: message.id) { announce(message) }
                try? await Task.sleep(
                    for: message.duration(
                        isLargeText: textSize.isAccessibilitySize, isVoiceOverRunning: isVoiceOverRunning))
                if !Task.isCancelled { messages.dismiss(message.id) }
            }
    }

    /// High: VoiceOver first says the button just pressed, which would cut an
    /// ordinary announcement short.
    private func announce(_ message: BriefMessage) {
        var text = AttributedString(message.text)
        text.accessibilitySpeechAnnouncementPriority = .high
        AccessibilityNotification.Announcement(text).post()
    }
}

private struct BriefMessageCapsule: View {
    let message: BriefMessage
    let messages: BriefMessages

    @Environment(\.dynamicTypeSize) private var textSize

    private var shape: RoundedRectangle { RoundedRectangle(cornerRadius: PinkhaRadius.xl, style: .continuous) }

    var body: some View {
        // In large text « Undo » goes under the words: beside them, it cut
        // them.
        let isLarge = textSize.isAccessibilitySize
        let layout = isLarge
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 0)) : AnyLayout(HStackLayout(spacing: 4))
        layout {
            Label {
                Text(verbatim: message.text).fixedSize(horizontal: false, vertical: true)
            } icon: {
                Image(systemName: message.systemImage).accessibilityHidden(true)
            }
            .font(.pinkha(.body).weight(.medium))
            .padding(.vertical, 12)
            if message.undo != nil {
                Button {
                    messages.undoCurrent()
                } label: {
                    Text("Undo")
                        .font(.pinkha(.body).weight(.bold))
                        .padding(.horizontal, isLarge ? 0 : 10)
                        .frame(minWidth: 44, minHeight: 44)
                        .contentShape(.rect)
                }
                .buttonStyle(.pinkhaPress)
                .padding(.bottom, isLarge ? 12 : 0)
                .accessibilityIdentifier("brief-message-undo")
            }
        }
        .foregroundStyle(.primary)
        .padding(.leading, 18)
        .padding(.trailing, message.undo == nil || isLarge ? 18 : 8)
        // Under the glass: cards pass there, and two texts would mix.
        .background(Color(uiColor: .pinkhaPageCard).opacity(0.8), in: shape)
        .pinkhaGlassPlate(in: shape)
        .contentShape(shape)
        .gesture(
            DragGesture(minimumDistance: 10).onEnded { drag in
                if drag.translation.height > 0 { messages.dismiss(message.id) }
            }
        )
        .padding(.horizontal, 16)
        .padding(.bottom, 10)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("brief-message")
    }
}
