import SwiftUI

/// The subjects of Settings.
enum SettingsPage: String, Hashable {
    case appearance, reading, locking, writing, recents, libraryInFiles, whatsNew
    #if DEBUG
    case superUser
    #endif

    var title: LocalizedStringKey {
        switch self {
        case .appearance: "Appearance"
        case .reading: "Reading settings"
        case .locking: "Locked leaves"
        case .writing: "Writing"
        case .recents: "Desk"
        case .libraryInFiles: "Library in files"
        case .whatsNew: "What’s new"
        #if DEBUG
        case .superUser: "Super user"
        #endif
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
        case .whatsNew: "sparkles"
        #if DEBUG
        case .superUser: "wrench.and.screwdriver"
        #endif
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
        case .whatsNew:
            if let update = AppUpdate.newest { WhatsNewPage(update: update) }
        #if DEBUG
        case .superUser: SuperUserSettingsPage()
        #endif
        }
    }
}

struct AppearanceSettingsPage: View {
    @Environment(AppSettings.self) private var settings

    var body: some View {
        @Bindable var settings = settings
        PinkhaForm {
            Section {
                Picker(selection: $settings.appearance) {
                    ForEach(AppSettings.AppearanceMode.allCases) { mode in
                        Label(mode.label, systemImage: mode.systemImage)
                            .tag(mode)
                    }
                } label: { Text("Appearance") }
                .pickerStyle(.inline)
                .labelsHidden()
            } header: {
                Text("Appearance")
            } footer: {
                Text("System follows iOS. Light, Parchment or Dark apply to the whole app, whatever your device is set to.")
            }

            Section {
                if settings.appearance == .parchment {
                    parchmentAccent
                } else {
                    accentColorPicker
                }
            } header: {
                Text("Accent color")
            } footer: {
                if settings.appearance == .parchment {
                    Text("Parchment has its own color. Yours comes back with the other appearances.")
                } else {
                    Text("Applies to the tab bar, selected icons, cursor, and other system controls.")
                }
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
                .accentSwitch()
            } header: {
                Text("Theme")
            } footer: {
                Text("Books-style reading theme applied to every doc. Each doc can override via its \"…\" overflow menu.")
            }

            if Platform.isMac {
                Section {
                    Picker(selection: $settings.hidesFoldedSidebar) {
                        Text("Icons").tag(false)
                        Text("Hidden").tag(true)
                    } label: { Text("Folded sidebar") }
                    .pickerStyle(.segmented)
                    .accessibilityIdentifier("settings-folded-sidebar")
                } header: {
                    Text("Folded sidebar")
                } footer: {
                    Text("Icons keeps the sections one click away. Hidden leaves the whole width to the list and the page.")
                }
            }

            // The Mac creates from its toolbar: nothing floats there.
            if !Platform.isMac {
                Section {
                    Picker(selection: $settings.handedness) {
                        ForEach(Handedness.allCases) { Text($0.label).tag($0) }
                    } label: { Text("Floating buttons") }
                    .pickerStyle(.segmented)
                    .accessibilityIdentifier("settings-handedness")
                } header: {
                    Text("Floating buttons")
                } footer: {
                    Text("Puts the + button and undo / redo under the thumb of the hand you use.")
                }
            }

            Section {
                Toggle("Lock rotation", isOn: $settings.rotationLocked)
                    .accentSwitch()
                    .onChange(of: settings.rotationLocked) { _, _ in Haptic.toggle() }
            } header: {
                Text("Rotation")
            } footer: {
                Text("Off (default): the app rotates between portrait and landscape with the device. On: stays in portrait whatever the device does — handy on iPhone while reading in bed.")
            }
        }
        .tint(.primary)
    }

    private var parchmentAccent: some View {
        HStack(spacing: 14) {
            Circle()
                .fill(settings.accentColor)
                .frame(width: 32, height: 32)
                .accessibilityHidden(true)
            Text("Burgundy")
        }
        .padding(.vertical, 4)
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
                .buttonStyle(.pinkhaPress)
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
        PinkhaForm {
            if Platform.isMac {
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
                    .accentSwitch()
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
                    .accentSwitch()
                    .onChange(of: settings.readerHidesStatusBar) { _, _ in Haptic.toggle() }
            } header: {
                Text("Reader mode")
            } footer: {
                Text("Hides the tab bar and the buttons so you can just read. Hold several fingers on a leaf, or use the glasses in its ⋯ menu. The floating glasses button brings everything back.")
            }

            Section {
                Toggle("Tint focused block", isOn: $settings.spotlightTinted)
                    .accentSwitch()
                    .onChange(of: settings.spotlightTinted) { _, _ in Haptic.toggle() }
            } header: {
                Text("Search spotlight")
            } footer: {
                Text("When you open a leaf from search, the rest of the page is blurred. Turn this on to also paint a soft tint behind the matched block.")
            }
        }
        .tint(.primary)
    }
}

struct LockingSettingsPage: View {
    @Environment(AppSettings.self) private var settings

    var body: some View {
        @Bindable var settings = settings
        PinkhaForm {
                Section {
                    Toggle("Lock while reading", isOn: $settings.locksLeafWhileReading)
                        .accentSwitch()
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
                        .accentSwitch()
                        .onChange(of: settings.locksLeafOnLeaving) { _, _ in Haptic.toggle() }
                } footer: {
                    if settings.showsRecentsTab {
                        Text("A leaf that is on the Desk stays as it is: taking it off locks it.")
                    } else {
                        Text("Leaving is going back, turning the page, switching tab or putting the app in the background.")
                    }
                }

                Section {
                    Toggle("Double tap always unlocks", isOn: $settings.doubleTapOpensEveryLock)
                        .accentSwitch()
                        .onChange(of: settings.doubleTapOpensEveryLock) { _, _ in Haptic.toggle() }
                } footer: {
                    Text("A double tap in the text unlocks the leaf and writes there, even when you locked it yourself. Off: only a leaf that locked itself while you were reading opens this way.")
                }

                Section {
                    Toggle("Full text when locked", isOn: $settings.readsLockedLeavesInFullText)
                        .accentSwitch()
                        .onChange(of: settings.readsLockedLeavesInFullText) { _, _ in Haptic.toggle() }
                } footer: {
                    Text("Reader mode comes by itself as soon as a leaf is locked, or opened locked. The glasses button brings the controls back and unlocks the leaf.")
                }
        }
        .tint(.primary)
    }
}

struct WritingSettingsPage: View {
    @Environment(AppSettings.self) private var settings

    var body: some View {
        @Bindable var settings = settings
        PinkhaForm {
            Section {
                Toggle("Cursor follows accent", isOn: $settings.cursorFollowsAccent)
                    .accentSwitch()
                    .onChange(of: settings.cursorFollowsAccent) { _, _ in Haptic.toggle() }
            } header: {
                Text("Text input")
            } footer: {
                Text("On (default): the caret and selection use your accent color. Off: white, Notion-style.")
            }

            Section {
                Toggle("Haptic feedback", isOn: $settings.hapticsEnabled)
                    .accentSwitch()
                    .onChange(of: settings.hapticsEnabled) { _, _ in Haptic.toggle() }
            } header: {
                Text("Feedback")
            } footer: {
                Text("On (default): every button tap, theme pick and toggle triggers a soft taptic click. Off: silent. Also respects the iOS system setting (Settings → Sounds & Haptics → System Haptics).")
            }

            Section {
                Toggle("Link previews", isOn: $settings.linkPreviewsEnabled)
                    .accentSwitch()
                    .onChange(of: settings.linkPreviewsEnabled) { _, _ in Haptic.toggle() }
            } header: {
                Text("Privacy")
            } footer: {
                Text("On (default): embedded links load a title, image and icon from the site itself. Off: an embed shows only its address, and opening a leaf makes no network request.")
            }
        }
        .tint(.primary)
    }
}
