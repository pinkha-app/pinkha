import UIKit
import PinkhaFFI

// ── Formulas in a text ────────────────────────────────────────────────────────

extension RichTextEditorCoordinator {

    /// Turns `$x^2$` into the formula when its last dollar has been typed.
    /// Same undo as inline code.
    func convertTypedFormula(_ tv: UITextView, previousText: String) -> Bool {
        guard let settle = parent.onSettleTyping, tv.markedTextRange == nil,
              let typed = typedFormula(previous: previousText, current: tv.text ?? "",
                                       caret: tv.selectedRange.location) else { return false }
        var isText = true
        tv.textStorage.enumerateAttributes(in: typed.whole) { attrs, _, _ in
            if attrs[.pinkhaRaw] != nil || attributesAreCode(attrs, baseFont: parent.baseFont) { isText = false }
        }
        guard isText else { return false }
        settle(spans(of: tv.attributedText))
        let outside = tv.typingAttributes
        let formula = formulaText(typed.tex, like: tv.textStorage.attributes(at: typed.whole.location, effectiveRange: nil))
        tv.textStorage.replaceCharacters(in: typed.whole, with: formula)
        knownText = tv.text ?? ""
        tv.selectedRange = NSRange(location: typed.whole.location + formula.length, length: 0)
        tv.typingAttributes = outside
        return true
    }

    /// The formula at a place of the text, in the sheet.
    func editFormula(in range: NSRange) {
        guard let tv, let formula = tv.attributedText.formula(at: range.location) else { return }
        edit(formula.tex, in: NSRange(location: range.location, length: 1),
             like: tv.textStorage.attributes(at: range.location, effectiveRange: nil))
    }

    /// From the style menu: what is selected becomes the source to start from.
    func insertFormula() {
        defer { toolbarActionInProgress = false }
        guard let tv, let text = tv.attributedText else { return }
        let range = selectionForToolbar(currentSelection: tv.selectedRange, length: text.length)
        if range.length == 1, text.formula(at: range.location) != nil { return editFormula(in: range) }
        edit(text.attributedSubstring(from: range).string, in: range, like: tv.typingAttributes)
    }

    /// The text cannot change under the sheet, but its view can go (a cell of
    /// a table is only a text view while written in): all it takes to apply
    /// the edit is kept here.
    private func edit(_ tex: String, in range: NSRange, like attrs: [NSAttributedString.Key: Any]) {
        guard let tv, let onEdit = parent.onEditFormula else { return }
        let before = NSAttributedString(attributedString: tv.attributedText)
        let editor = parent
        let coordinator = self
        onEdit(FormulaEdit(tex: tex, isBlock: false) { typed in
            let tex = formulaFromTyped(source: typed)
            let after = NSMutableAttributedString(attributedString: before)
            after.replaceCharacters(in: range, with: tex.isEmpty ? NSAttributedString()
                                                                 : coordinator.formulaText(tex, like: attrs))
            editor.onSettleTyping?(coordinator.spans(of: before))
            coordinator.save(coordinator.spans(of: after))
        })
    }

    /// With the styles of `attrs`, but for those of code.
    func formulaText(_ tex: String, like attrs: [NSAttributedString.Key: Any]) -> NSAttributedString {
        let formula = NSMutableAttributedString(attachment: FormulaAttachment(tex: tex, font: parent.baseFont))
        var styles = withCode(attrs, on: false)
        styles[.attachment] = nil
        styles[.pinkhaRaw] = nil
        formula.addAttributes(styles, range: NSRange(location: 0, length: formula.length))
        return formula
    }

    /// Runs copied from Pinkha, where the caret is.
    func pasteRuns(_ runs: [InlineTextFfi]) -> Bool {
        guard let tv, !parent.isCode else { return false }
        parent.onSettleTyping?(spans(of: tv.attributedText))
        let outside = tv.typingAttributes
        let text = NSMutableAttributedString(attributedString: spansToAttributed(
            runs, police: parent.baseFont, blockColor: parent.blockColor, themeForeground: parent.themeForegroundColor))
        text.addAttributes(parent.extraAttrs ?? [:], range: NSRange(location: 0, length: text.length))
        let range = tv.selectedRange
        tv.textStorage.replaceCharacters(in: range, with: text)
        knownText = tv.text ?? ""
        tv.selectedRange = NSRange(location: range.location + text.length, length: 0)
        tv.typingAttributes = outside
        save(spans(of: tv.attributedText))
        tv.invalidateIntrinsicContentSize()
        return true
    }
}
