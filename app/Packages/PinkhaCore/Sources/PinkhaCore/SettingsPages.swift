import SwiftUI

/// The subjects of Settings.
enum SettingsPage: String, Hashable {
    case appearance, reading, locking, writing, recents, libraryInFiles

    var title: LocalizedStringKey {
        switch self {
        case .appearance: "Appearance"
        case .reading: "Reading settings"
        case .locking: "Locked leaves"
        case .writing: "Writing"
        case .recents: "Desk"
        case .libraryInFiles: "Library in files (beta)"
        }
    }

    var systemImage: String {
        switch self {
        case .appearance: "paintbrush"
        case .reading: "eyeglasses"
        case .locking: "lock"
        case .writing: "pencil"
        case .recents: "square.on.square"
        case .libraryInFiles: "folder"
        }
    }

    @MainActor @ViewBuilder
    var content: some View {
        switch self {
        case .appearance: AppearanceSettingsPage()
        case .reading: ReadingSettingsPage()
        case .locking: LockingSettingsPage()
        case .writing: WritingSettingsPage()
        case .recents: RecentsSettingsPage()
        case .libraryInFiles: VaultSettingsView()
        }
    }
}

struct AppearanceSettingsPage: View {
    @Environment(AppSettings.self) private var settings

    var body: some View {
        @Bindable var settings = settings
        Form {
            Section {
                Picker(selection: $settings.appearance) {
                    ForEach(AppSettings.AppearanceMode.allCases) { mode in
                        Label(mode.label, systemImage: mode.systemImage)
                            .tag(mode)
                    }
                } label: { Text("Appearance") }
                .pickerStyle(.segmented)
            } header: {
                Text("Appearance")
            } footer: {
                Text("System follows iOS. Light or Dark forces the theme app-wide, regardless of your device setting.")
            }

            Section {
                accentColorPicker
            } header: {
                Text("Accent color")
            } footer: {
                Text("Applies to the tab bar, selected icons, cursor, and other system controls.")
            }

            Section {
                Picker(selection: $settings.theme) {
                    ForEach(AppSettings.Theme.allCases) { theme in
                        Text(theme.label).tag(theme)
                    }
                } label: { Text("Theme") }
                // Right below the picker — sun ↔ moon toggle that
                // flips every leaf to the theme's dark palette.
                // Per-doc overrides from the reader sheet's
                // sun/moon button always win.
                Toggle(isOn: $settings.themeDarkVariant) {
                    HStack(spacing: 8) {
                        Image(systemName: settings.themeDarkVariant
                              ? "moon.stars.fill"
                              : "sun.horizon.fill")
                            .foregroundStyle(.secondary)
                        Text("Dark variant")
                    }
                }
                .tint(settings.accentColor)
            } header: {
                Text("Theme")
            } footer: {
                Text("Books-style reading theme applied to every doc. Each doc can override via its \"…\" overflow menu.")
            }

            Section {
                Toggle("Lock rotation", isOn: $settings.rotationLocked)
                    .tint(settings.accentColor)
                    .onChange(of: settings.rotationLocked) { _, _ in Haptic.toggle() }
            } header: {
                Text("Rotation")
            } footer: {
                Text("Off (default): the app rotates between portrait and landscape with the device. On: stays in portrait whatever the device does — handy on iPhone while reading in bed.")
            }
        }
    }

    /// Compact swatch row — one tappable circle per accent option.
    /// The currently-selected swatch shows a checkmark, à la iOS
    /// Settings → Wallpaper.
    private var accentColorPicker: some View {
        HStack(spacing: 14) {
            ForEach(AppSettings.AccentChoice.allCases) { choice in
                Button {
                    settings.accentChoice = choice
                } label: {
                    ZStack {
                        Circle()
                            .fill(choice.color)
                            .frame(width: 32, height: 32)
                        if choice == settings.accentChoice {
                            Image(systemName: "checkmark")
                                .font(.pinkha(.caption).weight(.bold))
                                .foregroundStyle(.white)
                        }
                    }
                    .overlay(
                        Circle().stroke(.primary.opacity(0.15), lineWidth: 0.5)
                    )
                }
                .buttonStyle(.plain)
                .accessibilityLabel(choice.label)
                .accessibilityAddTraits(choice == settings.accentChoice ? [.isSelected] : [])
            }
        }
        .padding(.vertical, 4)
        .frame(maxWidth: .infinity, alignment: .center)
    }
}

struct ReadingSettingsPage: View {
    @Environment(AppSettings.self) private var settings

    var body: some View {
        @Bindable var settings = settings
        Form {
            if UIDevice.current.userInterfaceIdiom == .mac {
                Section {
                    Picker(selection: $settings.pageOpenMode) {
                        ForEach(PageOpenMode.allCases) { mode in
                            Text(mode.label).tag(mode)
                        }
                    } label: {
                        Text("Open leaves as")
                    }
                    .pickerStyle(.segmented)
                } header: {
                    Text("Open leaves as")
                }
            }

            Section {
                Picker(selection: $settings.bookPageTurn) {
                    ForEach(BookPageTurn.allCases) { style in
                        Text(style.label).tag(style)
                    }
                } label: {
                    Text("Page turn in books")
                }
                .pickerStyle(.segmented)
                .onChange(of: settings.bookPageTurn) { _, _ in Haptic.tap() }
            } header: {
                Text("Page turn in books")
            } footer: {
                Text("In a leaf opened from a book, swipe from the left or right edge of the screen to the previous or next leaf, in the order the book shows. Curl folds the page like Apple Books, following where you grab it. Slide moves the page aside and shows the next leaf's title.")
            }

            Section {
                Toggle("Long-press gesture", isOn: $settings.readerLongPressEnabled)
                    .tint(settings.accentColor)
                    .onChange(of: settings.readerLongPressEnabled) { _, _ in Haptic.toggle() }
                Picker(selection: $settings.readerLongPressFingerCount) {
                    Text("2 fingers").tag(2)
                    Text("3 fingers").tag(3)
                } label: {
                    Text("Fingers")
                }
                .pickerStyle(.segmented)
                .disabled(!settings.readerLongPressEnabled)
                .onChange(of: settings.readerLongPressFingerCount) { _, _ in Haptic.tap() }
                Toggle("Hide status bar", isOn: $settings.readerHidesStatusBar)
                    .tint(settings.accentColor)
                    .onChange(of: settings.readerHidesStatusBar) { _, _ in Haptic.toggle() }
            } header: {
                Text("Reader mode")
            } footer: {
                Text("Hides the tab bar and the buttons so you can just read. Hold several fingers on a leaf, or use the glasses in its ⋯ menu. The floating glasses button brings everything back.")
            }

            Section {
                Toggle("Tint focused block", isOn: $settings.spotlightTinted)
                    .tint(settings.accentColor)
                    .onChange(of: settings.spotlightTinted) { _, _ in Haptic.toggle() }
            } header: {
                Text("Search spotlight")
            } footer: {
                Text("When you open a leaf from search, the rest of the page is blurred. Turn this on to also paint a soft tint behind the matched block.")
            }
        }
    }
}

struct LockingSettingsPage: View {
    @Environment(AppSettings.self) private var settings

    var body: some View {
        @Bindable var settings = settings
        Form {
                Section {
                    Toggle("Lock while reading", isOn: $settings.locksLeafWhileReading)
                        .tint(settings.accentColor)
                        .onChange(of: settings.locksLeafWhileReading) { _, _ in Haptic.toggle() }
                    if settings.locksLeafWhileReading {
                        Stepper(value: $settings.readingLockDelay, in: AppSettings.readingLockDelays, step: 250) {
                            LabeledContent("Delay") { Text("\(settings.readingLockDelay) ms").monospacedDigit() }
                        }
                    }
                } footer: {
                    Text("A leaf locks itself once you have stopped writing and touching the screen for this long, so that scrolling never opens the keyboard. Tap twice in the text to unlock it and write there.")
                }

                Section {
                    Toggle("Lock a leaf when leaving it", isOn: $settings.locksLeafOnLeaving)
                        .tint(settings.accentColor)
                        .onChange(of: settings.locksLeafOnLeaving) { _, _ in Haptic.toggle() }
                } footer: {
                    if settings.showsRecentsTab {
                        Text("A leaf that is on the Desk stays as it is: taking it off locks it.")
                    } else {
                        Text("Leaving is going back, turning the page, switching tab or putting the app in the background.")
                    }
                }

                Section {
                    Toggle("Full text when locked", isOn: $settings.readsLockedLeavesInFullText)
                        .tint(settings.accentColor)
                        .onChange(of: settings.readsLockedLeavesInFullText) { _, _ in Haptic.toggle() }
                } footer: {
                    Text("Reader mode comes by itself as soon as a leaf is locked, or opened locked. The glasses button brings the controls back and unlocks the leaf.")
                }
        }
    }
}

struct WritingSettingsPage: View {
    @Environment(AppSettings.self) private var settings

    var body: some View {
        @Bindable var settings = settings
        Form {
            Section {
                Toggle("Cursor follows accent", isOn: $settings.cursorFollowsAccent)
                    .tint(settings.accentColor)
                    .onChange(of: settings.cursorFollowsAccent) { _, _ in Haptic.toggle() }
            } header: {
                Text("Text input")
            } footer: {
                Text("On (default): the caret and selection use your accent color. Off: white, Notion-style.")
            }

            Section {
                Toggle("Haptic feedback", isOn: $settings.hapticsEnabled)
                    .tint(settings.accentColor)
                    .onChange(of: settings.hapticsEnabled) { _, _ in Haptic.toggle() }
            } header: {
                Text("Feedback")
            } footer: {
                Text("On (default): every button tap, theme pick and toggle triggers a soft taptic click. Off: silent. Also respects the iOS system setting (Settings → Sounds & Haptics → System Haptics).")
            }

            Section {
                Toggle("Link previews", isOn: $settings.linkPreviewsEnabled)
                    .tint(settings.accentColor)
                    .onChange(of: settings.linkPreviewsEnabled) { _, _ in Haptic.toggle() }
            } header: {
                Text("Privacy")
            } footer: {
                Text("On (default): embedded links load a title, image and icon from the site itself. Off: an embed shows only its address, and opening a leaf makes no network request.")
            }
        }
    }
}
