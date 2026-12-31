import SwiftUI
import PinkhaCore
import PinkhaFFI
import PinkhaRichText

/// The source of a formula, and above it the formula as it is typed.
struct FormulaSheet: View {
    let edit: FormulaEdit
    @Environment(\.dismiss) private var dismiss
    @State private var source: String
    @FocusState private var isWriting: Bool

    init(edit: FormulaEdit) {
        self.edit = edit
        _source = State(initialValue: edit.tex)
    }

    var body: some View {
        let tex = formulaFromTyped(source: source)
        let isDrawn = tex.isEmpty || Formula.drawing(of: tex, size: 17, isBlock: edit.isBlock) != nil
        NavigationStack {
            VStack(alignment: .leading, spacing: 12) {
                ScrollView([.horizontal, .vertical]) {
                    FormulaView(tex: tex, fontScale: 1.3)
                        .padding(12)
                }
                .defaultScrollAnchor(.center)
                .frame(maxWidth: .infinity, minHeight: 90, maxHeight: 220)
                .background(Color.secondary.opacity(0.12), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(tex.isEmpty ? Text("Empty formula") : Text(verbatim: Formula.spoken(tex)))
                .accessibilityIdentifier("formula-preview")
                if !isDrawn {
                    Label("This formula cannot be drawn: its source is shown instead.",
                          systemImage: "exclamationmark.triangle")
                        .font(.pinkha(.body).weight(.semibold))
                        .fixedSize(horizontal: false, vertical: true)
                }
                TextEditor(text: $source)
                    .font(.system(.title3, design: .monospaced))
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .keyboardType(.asciiCapable)
                    .scrollContentBackground(.hidden)
                    .padding(8)
                    .background(Color.secondary.opacity(0.12), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                    .focused($isWriting)
                    .accessibilityLabel(Text("Source of the formula, in TeX"))
                    .accessibilityIdentifier("formula-source")
            }
            .padding()
            .navigationTitle("Formula")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }.tint(.primary).macGlassButton()
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") {
                        edit.apply(source)
                        dismiss()
                    }
                        .tint(.primary).macGlassButton()
                }
            }
        }
        .tint(.primary)
        .onAppear { isWriting = true }
    }
}
