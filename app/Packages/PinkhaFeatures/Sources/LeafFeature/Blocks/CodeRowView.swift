import PinkhaDesignSystem
import SwiftUI
import PinkhaCore
import PinkhaFFI
import PinkhaRichText

// ── Code block ────────────────────────────────────────────────────────────────

/// A code block: its language, which opens a menu, a copy button, and the
/// source in the same text view as any other block — so typing, undo, focus
/// and arrow keys work as they do elsewhere.
struct CodeRowView: View {
    @Binding var block: EditableBlock
    @Binding var autoFocusId: String?
    @Binding var autoFocusOffset: Int?
    let language: String
    let cb: BlockCallbacks
    @Environment(\.isEnabled) private var isEnabled
    @Environment(\.readerFontScale) private var fontScale
    @Environment(\.readerTypography) private var typography
    @State private var isNamingLanguage = false
    @State private var typedLanguage = ""
    @State private var justCopied = false
    @State private var isSourceShown = false
    @State private var isUnreadable = false

    /// Told to be read-only rather than disabled when it is a diagram, which
    /// opens full screen on a locked leaf too.
    private var canWrite: Bool { isEnabled && !cb.isReadOnly }

    var body: some View {
        if block.content.isDiagram {
            diagram
        } else {
            code
        }
    }

    /// The picture, and the source under it when it is asked for, when the
    /// caret comes in, or when the picture cannot be drawn.
    private var diagram: some View {
        VStack(alignment: .leading, spacing: 4) {
            DiagramView(source: block.plainText, ink: cb.themeForegroundColor ?? .primary, isUnreadable: $isUnreadable)
            if isUnreadable || isSourceShown {
                code.disabled(!canWrite)
            }
            if !isUnreadable {
                Button { isSourceShown.toggle() } label: {
                    Label(isSourceShown ? LocalizedStringKey("Hide the source") : "Show the source",
                          systemImage: "chevron.left.forwardslash.chevron.right")
                        .font(.pinkha(.body).weight(.semibold))
                        .frame(minHeight: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.pinkhaPress)
                .foregroundStyle(cb.themeForegroundColor ?? .primary)
                .accessibilityIdentifier("diagram-source")
            }
        }
        .onAppear(perform: showSourceForTheCaret)
        .onChange(of: autoFocusId) { showSourceForTheCaret() }
    }

    private func showSourceForTheCaret() {
        if autoFocusId == block.id, canWrite { isSourceShown = true }
    }

    private var code: some View {
        let size = UIFont.pinkhaPreferred(forTextStyle: .body).pointSize * fontScale
        return VStack(alignment: .leading, spacing: 0) {
            header
            BlockTextEditor(
                block: $block, autoFocusId: $autoFocusId, autoFocusOffset: $autoFocusOffset,
                placeholder: String(localized: "Code…"),
                baseFont: .monospacedSystemFont(ofSize: size, weight: typography.bold ? .bold : .regular),
                convertible: false,
                isCode: true,
                cb: cb)
            .padding(.horizontal, 12)
            .padding(.bottom, 6)
        }
        .background(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(Color.secondary.opacity(0.12))
        )
        .padding(.vertical, 4)
        .alert("Code language", isPresented: $isNamingLanguage) {
            TextField("Language", text: $typedLanguage)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
            Button("Cancel", role: .cancel) {}
            Button("Apply") { setLanguage(typedLanguage) }
        }
    }

    /// On a locked leaf, the language alone: disabled controls would only be
    /// dimmed text.
    private var header: some View {
        Group {
            if canWrite {
                tools
            } else {
                languageName.frame(minHeight: 44).opacity(language.isEmpty ? 0 : 1)
            }
        }
        .font(.pinkha(.body).weight(.semibold))
        .tint(cb.themeForegroundColor ?? .primary)
        .foregroundStyle(cb.themeForegroundColor ?? .primary)
        .padding(.leading, 12)
        .padding(.trailing, 2)
    }

    private var languageName: Text {
        language.isEmpty ? Text("Plain text") : Text(verbatim: CodeLanguage.displayName(of: language))
    }

    private var tools: some View {
        HStack {
            Menu {
                MenuChoice(isSelected: language.isEmpty) { setLanguage("") } label: {
                    row("Plain text", isCurrent: language.isEmpty)
                }
                Divider()
                ForEach(CodeLanguage.common) { common in
                    MenuChoice(isSelected: common.names(language)) { setLanguage(common.id) } label: {
                        if common.names(language) && !Platform.isMac {
                            Label { Text(verbatim: common.name) } icon: { Image(systemName: "checkmark") }
                        } else {
                            Text(verbatim: common.name)
                        }
                    }
                }
                Divider()
                Button("Other…") {
                    typedLanguage = language
                    isNamingLanguage = true
                }
            } label: {
                HStack(spacing: 4) {
                    languageName
                    Image(systemName: "chevron.up.chevron.down").imageScale(.small)
                }
                .frame(minHeight: 44)
                .contentShape(Rectangle())
            }
            .accessibilityLabel(Text("Code language"))
            .accessibilityValue(languageName)
            .accessibilityIdentifier("code-language")
            Spacer()
            Button(action: copy) {
                Image(systemName: justCopied ? "checkmark" : "doc.on.doc")
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.pinkhaPress)
            .accessibilityLabel(justCopied ? Text("Copied") : Text("Copy code"))
            .accessibilityIdentifier("copy-code")
        }
    }

    @ViewBuilder
    private func row(_ title: LocalizedStringKey, isCurrent: Bool) -> some View {
        if isCurrent && !Platform.isMac { Label(title, systemImage: "checkmark") } else { Text(title) }
    }

    private func setLanguage(_ name: String) {
        let name = CodeLanguage.storable(name)
        guard name != language else { return }
        cb.onConvertContent?(.code(language: name, text: block.plainText))
    }

    private func copy() {
        UIPasteboard.general.string = block.plainText
        Haptic.success()
        withAnimation { justCopied = true }
        Task {
            try? await Task.sleep(for: .seconds(1.5))
            withAnimation { justCopied = false }
        }
    }
}

/// The languages the menu offers. The block stores any name: it is the word
/// after the fence in Markdown.
struct CodeLanguage: Identifiable {
    let id: String
    let name: String
    var aliases: [String] = []

    static let common: [CodeLanguage] = [
        .init(id: "bash", name: "Bash", aliases: ["sh", "shell", "zsh"]),
        .init(id: "c", name: "C"),
        .init(id: "cpp", name: "C++", aliases: ["c++"]),
        .init(id: "css", name: "CSS"),
        .init(id: "go", name: "Go", aliases: ["golang"]),
        .init(id: "html", name: "HTML"),
        .init(id: "java", name: "Java"),
        .init(id: "javascript", name: "JavaScript", aliases: ["js"]),
        .init(id: "json", name: "JSON"),
        .init(id: "kotlin", name: "Kotlin", aliases: ["kt"]),
        .init(id: "markdown", name: "Markdown", aliases: ["md"]),
        .init(id: "mermaid", name: "Mermaid"),
        .init(id: "python", name: "Python", aliases: ["py"]),
        .init(id: "ruby", name: "Ruby", aliases: ["rb"]),
        .init(id: "rust", name: "Rust", aliases: ["rs"]),
        .init(id: "sql", name: "SQL"),
        .init(id: "swift", name: "Swift"),
        .init(id: "typescript", name: "TypeScript", aliases: ["ts"]),
        .init(id: "yaml", name: "YAML", aliases: ["yml"]),
    ]

    func names(_ language: String) -> Bool {
        let language = language.lowercased()
        return id == language || aliases.contains(language)
    }

    static func displayName(of language: String) -> String {
        common.first { $0.names(language) }?.name ?? language
    }

    /// What can follow a fence: one line, and no backtick, which would end it.
    static func storable(_ name: String) -> String {
        name.components(separatedBy: .newlines).joined(separator: " ")
            .replacingOccurrences(of: "`", with: "")
            .trimmingCharacters(in: .whitespaces)
    }
}
