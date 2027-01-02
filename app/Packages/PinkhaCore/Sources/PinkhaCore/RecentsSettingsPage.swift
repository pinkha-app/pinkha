import SwiftUI

/// Settings → Recents: the tab, when its cards close by themselves, and the
/// strip at the top of the Library.
struct RecentsSettingsPage: View {
    @Environment(AppSettings.self) private var settings

    var body: some View {
        @Bindable var settings = settings
        PinkhaForm {
            Section {
                Toggle("Desk tab", isOn: $settings.showsRecentsTab)
                    .accentSwitch()
                    .onChange(of: settings.showsRecentsTab) { _, _ in Haptic.toggle() }
            } footer: {
                Text("The leaves you open are kept there.")
            }
            if settings.showsRecentsTab { closing($settings.recentsClosing) }

        Section {
            Stepper(
                value: $settings.recentCount,
                in: 5...20,
                step: 1
            ) {
                HStack {
                    Text("Recent strip count")
                    Spacer()
                    Text("\(settings.recentCount)")
                        .foregroundStyle(.secondary)
                        .monospacedDigit()
                }
            }
        } header: {
            Text("Recent strip")
        } footer: {
            Text("How many leaves appear in the horizontal strip at the top of the Library home. Bounded between 5 and 20.")
        }
        }
        .tint(.primary)
    }

    @ViewBuilder
    private func closing(_ closing: Binding<RecentsClosing>) -> some View {
        Section {
            Picker("Close by themselves", selection: closing.mode) {
                Text("Never").tag(RecentsClosing.Mode.never)
                Text("All together").tag(RecentsClosing.Mode.together)
                Text("One by one").tag(RecentsClosing.Mode.oneByOne)
            }
            .accessibilityIdentifier("recents-closing-mode")
            switch closing.wrappedValue.mode {
            case .never:
                EmptyView()
            case .together:
                Picker("When", selection: closing.trigger) {
                    Text("At a set time").tag(RecentsClosing.Trigger.atTime)
                    Text("After the last one opened").tag(RecentsClosing.Trigger.afterLastOpened)
                    Text("After the first one opened").tag(RecentsClosing.Trigger.afterFirstOpened)
                }
                if closing.wrappedValue.trigger == .atTime {
                    DatePicker("Every day at", selection: closing.time, displayedComponents: .hourAndMinute)
                } else {
                    DelayRow(seconds: closing.togetherDelay)
                }
            case .oneByOne:
                DelayRow(seconds: closing.oneByOneDelay)
            }
        } header: {
            Text("Leaves")
        } footer: {
            Text(footer(closing.wrappedValue))
        }
    }

    private func footer(_ closing: RecentsClosing) -> LocalizedStringKey {
        switch closing.mode {
        case .never: "Leaves stay until you close them."
        case .together: "The leaves close all at once. Pinned leaves stay, and so does the one you are reading."
        case .oneByOne: "Each leaf closes when it has not been opened for this long. Pinned leaves stay, and so does the one you are reading."
        }
    }
}

private struct DelayRow: View {
    @Binding var seconds: Int

    var body: some View {
        NavigationLink {
            DelayPage(seconds: $seconds)
        } label: {
            LabeledContent("After") { Text(verbatim: RecentsClosing.name(ofDelay: seconds)) }
        }
        .accessibilityIdentifier("recents-delay")
    }
}

/// The usual delays, and any other on three wheels, as in Apple's timers.
private struct DelayPage: View {
    @Binding var seconds: Int
    @State private var isCustom: Bool

    init(seconds: Binding<Int>) {
        _seconds = seconds
        _isCustom = State(initialValue: !RecentsClosing.presets.contains(seconds.wrappedValue))
    }

    private static let custom = 0
    private static let wheels = "wheels"

    private var choice: Binding<Int> {
        Binding {
            isCustom ? Self.custom : seconds
        } set: { chosen in
            isCustom = chosen == Self.custom
            if !isCustom {
                seconds = chosen
            } else if seconds >= RecentsClosing.day {
                // Past what the wheels can show.
                seconds = RecentsClosing.hour
            }
        }
    }

    var body: some View {
        ScrollViewReader { page in
        PinkhaForm {
            Section {
                Picker("After", selection: choice) {
                    ForEach(RecentsClosing.presets, id: \.self) { delay in
                        Text(verbatim: RecentsClosing.name(ofDelay: delay)).tag(delay)
                    }
                    Text("Custom").tag(Self.custom)
                }
                .pickerStyle(.inline)
                .labelsHidden()
            }
            if isCustom {
                Section { DelayWheels(seconds: $seconds).id(Self.wheels) }
            }
        }
        .tint(.primary)
        // The wheels open under « Custom », the last row: below the screen.
        .onChange(of: isCustom) { _, isCustom in
            guard isCustom else { return }
            Task { @MainActor in withAnimation { page.scrollTo(Self.wheels, anchor: .bottom) } }
        }
        }
        .navigationTitle("Close after")
        .inlineNavigationTitle()
    }
}

private struct DelayWheels: View {
    @Binding var seconds: Int

    var body: some View {
        HStack(spacing: 0) {
            wheel("Hours", 0..<24, unit: "h", part(3_600, 24))
            wheel("Minutes", 0..<60, unit: "min", part(60, 60))
            wheel("Seconds", 0..<60, unit: "s", part(1, 60))
        }
    }

    /// One wheel's share of the whole: `size` seconds a notch, `count` notches.
    private func part(_ size: Int, _ count: Int) -> Binding<Int> {
        Binding {
            seconds / size % count
        } set: { value in
            seconds = max(1, seconds + (value - seconds / size % count) * size)
        }
    }

    private func wheel(
        _ name: LocalizedStringKey, _ values: Range<Int>, unit: String, _ value: Binding<Int>
    ) -> some View {
        Picker(name, selection: value) {
            ForEach(values, id: \.self) { Text(verbatim: "\($0) \(unit)").monospacedDigit() }
        }
        .spinningPickerStyle()
        .labelsHidden()
        .accessibilityLabel(name)
    }
}
