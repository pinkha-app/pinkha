import UIKit
import PinkhaFFI

// ── Extension Style ───────────────────────────────────────────────────────────

extension RichTextEditorCoordinator {

    @objc func toggleBold()       { applyStyle(.bold) }
    @objc func toggleItalic()     { applyStyle(.italic) }
    @objc func toggleUnderline()  { applyStyle(.underline) }
    @objc func toggleStrike()     { applyStyle(.strikethrough) }
    @objc func toggleCode()       { applyStyle(.code) }

    func applyColor(_ name: String) { applyStyle(.color(name)) }

    func applyHighlight(_ color: HighlightColor) { applyStyle(.highlight(color.rawValue)) }

    /// The attributes of a run once highlighted, or no longer: its own text
    /// colour comes back from under the band.
    func withHighlight(_ attrs: [NSAttributedString.Key: Any], _ color: HighlightColor?) -> [NSAttributedString.Key: Any] {
        var changed = attrs
        if let color {
            changed[.backgroundColor] = color.band
            changed[.foregroundColor] = HighlightColor.text
        } else {
            changed[.backgroundColor] = attributesAreCode(attrs, baseFont: parent.baseFont) ? inlineCodeBackground
                : attrs[.pinkhaNote] != nil ? Aside.noteBand : nil
            changed[.foregroundColor] = (attrs[.pinkhaColor] as? String ?? parent.blockColor).map(uiColorFromName)
                ?? parent.themeForegroundColor ?? .label
        }
        return changed
    }

    func clearColor() {
        defer { toolbarActionInProgress = false }
        guard let tv, let attr = tv.attributedText else { return }
        // Falling back to UIColor.label hardcoded would erase the block-level
        // colour applied via the ¶ palette. The fallback foreground must be
        // the current `blockColor` when one is set, so removing an inline
        // colour reveals the block colour underneath — matches the
        // domain rule "inline color overrides block color".
        let fallback: UIColor = parent.blockColor.map(uiColorFromName) ?? .label
        let range = selectionForToolbar(currentSelection: tv.selectedRange, length: attr.length)
        guard range.length > 0 else {
            var attrs = tv.typingAttributes
            attrs.removeValue(forKey: .pinkhaColor)
            attrs[.foregroundColor] = fallback
            tv.typingAttributes = attrs
            pendingColor = nil
            updateToolbar()
            clearRememberedSelection()
            _ = tv.becomeFirstResponder()
            return
        }
        let m = NSMutableAttributedString(attributedString: attr)
        m.removeAttribute(.pinkhaColor, range: range)
        attr.enumerateAttributes(in: range) { attrs, r, _ in
            guard HighlightColor.of(attrs) == nil else { return }
            m.addAttribute(.foregroundColor, value: fallback, range: r)
        }
        tv.textStorage.beginEditing()
        tv.textStorage.setAttributedString(m)
        tv.textStorage.endEditing()
        tv.selectedRange = range
        rememberSelection(range, length: m.length)
        save(spans(of: tv.attributedText))
        updateToolbar()
    }

    func applyStyle(_ style: InlineStyleFfi) {
        defer { toolbarActionInProgress = false }
        guard let tv, let attr = tv.attributedText else { return }
        var range = selectionForToolbar(currentSelection: tv.selectedRange, length: attr.length)

        guard range.length > 0 else {
            applyStyleTyping(tv: tv, style: style)
            return
        }

        let m = NSMutableAttributedString(attributedString: attr)

        switch style {
        case .bold:
            let allBold = entireRange(in: attr, range: range, check: attrsContainBold)
            attr.enumerateAttributes(in: range) { attrs, r, _ in
                let italic = attrsContainItalic(attrs)
                m.addAttribute(.font, value: runFont(attrs, base: parent.baseFont, bold: !allBold, italic: italic), range: r)
                if italic { m.addAttribute(.pinkhaObliqueness, value: 0.2, range: r) }
                else       { m.removeAttribute(.pinkhaObliqueness, range: r) }
            }
            if !allBold { m.addAttribute(.pinkhaBold,    value: true, range: range) }
            else         { m.removeAttribute(.pinkhaBold,              range: range) }

        case .italic:
            let allItalic = entireRange(in: attr, range: range, check: attrsContainItalic)
            attr.enumerateAttributes(in: range) { attrs, r, _ in
                let bold = attrsContainBold(attrs)
                m.addAttribute(.font, value: runFont(attrs, base: parent.baseFont, bold: bold, italic: !allItalic), range: r)
            }
            if !allItalic {
                m.addAttribute(.pinkhaItalic, value: true, range: range)
                m.addAttribute(.pinkhaObliqueness, value: 0.2, range: range)
            } else {
                m.removeAttribute(.pinkhaItalic, range: range)
                m.removeAttribute(.pinkhaObliqueness, range: range)
            }

        case .underline:
            let already = isUnderlined(attr.attributes(at: range.location, effectiveRange: nil))
            if already { m.removeAttribute(.underlineStyle, range: range) }
            else    { m.addAttribute(.underlineStyle, value: NSUnderlineStyle.single.rawValue, range: range) }

        case .strikethrough:
            let already = attr.attribute(.strikethroughStyle, at: range.location, effectiveRange: nil) != nil
            if already { m.removeAttribute(.strikethroughStyle, range: range) }
            else    { m.addAttribute(.strikethroughStyle, value: NSUnderlineStyle.single.rawValue, range: range) }

        case .code:
            let allCode = entireRange(in: attr, range: range) { attributesAreCode($0, baseFont: parent.baseFont) }
            attr.enumerateAttributes(in: range) { attrs, r, _ in
                m.setAttributes(withCode(attrs, on: !allCode), range: r)
            }

        case .color(let nom):
            let current = attr.attribute(.pinkhaColor, at: range.location, effectiveRange: nil) as? String
            if current == nom {
                m.removeAttribute(.foregroundColor, range: range)
                m.removeAttribute(.pinkhaColor,     range: range)
                m.addAttribute(.foregroundColor, value: UIColor.label, range: range)
            } else {
                m.addAttribute(.foregroundColor, value: uiColorFromName(nom), range: range)
                m.addAttribute(.pinkhaColor,     value: nom,                  range: range)
            }
        case .highlight(let name):
            let color = HighlightColor(name: name)
            let isAlready = entireRange(in: attr, range: range) { HighlightColor.of($0) == color }
            attr.enumerateAttributes(in: range) { attrs, r, _ in
                m.setAttributes(withHighlight(attrs, isAlready ? nil : color), range: r)
            }
        case .comment, .note:
            let aside: Aside = style == .comment ? .comment : .note
            let isAlready = entireRange(in: attr, range: range) { Aside.of($0) == aside }
            let changed = asAside(attr.attributedSubstring(from: range), isAlready ? nil : aside)
            m.replaceCharacters(in: range, with: changed)
            range.length = changed.length
        case .link(let url):
            // Empty URL = remove the link from the selection — same
            // shape as `clearColor` for inline colours. Valid URL =
            // attach the `.link` attribute so `attributedToSpans`
            // round-trips it back to `InlineStyle::Link(String)`.
            if url.isEmpty {
                m.removeAttribute(.link, range: range)
            } else if let resolved = URL(string: url) {
                m.addAttribute(.link, value: resolved, range: range)
            }
        // Never offered by the toolbar: they come from the file, not the user.
        case .image, .title, .footnote, .math, .raw, .unknown:
            return
        }

        // A comment takes no other style.
        m.enumerateAttributes(in: range) { attrs, r, _ in
            if Aside.of(attrs) == .comment { m.setAttributes(withAside(attrs, .comment), range: r) }
        }
        tv.textStorage.beginEditing()
        tv.textStorage.setAttributedString(m)
        tv.textStorage.endEditing()
        knownText = tv.text ?? ""
        tv.selectedRange  = range
        rememberSelection(range, length: m.length)
        save(spans(of: tv.attributedText))
        updateToolbar()
        // The color menu (showsMenuAsPrimaryAction) resigns first responder;
        // restore it to keep the keyboard and selection visible.
        _ = tv.becomeFirstResponder()
    }

    /// The attributes of a run once it is code, or no longer code; every other
    /// style it has stays.
    func withCode(_ attrs: [NSAttributedString.Key: Any], on: Bool) -> [NSAttributedString.Key: Any] {
        let bold = attrsContainBold(attrs)
        let italic = attrsContainItalic(attrs)
        var changed = attrs
        changed[.pinkhaCode] = on ? true : nil
        if HighlightColor.of(attrs) == nil { changed[.backgroundColor] = on ? inlineCodeBackground : attrs[.pinkhaNote] != nil ? Aside.noteBand : nil }
        changed[.font] = on ? monospacedRunFont(parent.baseFont, bold: bold)
                            : fontWithTraits(parent.baseFont, bold: bold, italic: italic)
        return changed
    }

    func applyStyleTyping(tv: UITextView, style: InlineStyleFfi) {
        var attrs = tv.typingAttributes
        switch style {
        case .bold:
            let bold   = attrsContainBold(attrs)
            let italic = attrsContainItalic(attrs)
            attrs[.font] = runFont(attrs, base: parent.baseFont, bold: !bold, italic: italic)
            if !bold { attrs[.pinkhaBold] = true } else { attrs.removeValue(forKey: .pinkhaBold) }
            if italic { attrs[.pinkhaObliqueness] = 0.2 }
            else      { attrs.removeValue(forKey: .pinkhaObliqueness) }
        case .italic:
            let bold   = attrsContainBold(attrs)
            let italic = attrsContainItalic(attrs)
            attrs[.font] = runFont(attrs, base: parent.baseFont, bold: bold, italic: !italic)
            if !italic {
                attrs[.pinkhaItalic] = true
                attrs[.pinkhaObliqueness] = 0.2
            } else {
                attrs.removeValue(forKey: .pinkhaItalic)
                attrs.removeValue(forKey: .pinkhaObliqueness)
            }
        case .underline:
            if isUnderlined(attrs) { attrs.removeValue(forKey: .underlineStyle) }
            else { attrs[.underlineStyle] = NSUnderlineStyle.single.rawValue }
        case .strikethrough:
            if attrs[.strikethroughStyle] != nil { attrs.removeValue(forKey: .strikethroughStyle) }
            else { attrs[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
        case .code:
            attrs = withCode(attrs, on: !attributesAreCode(attrs, baseFont: parent.baseFont))
        case .color(let nom):
            // Source of truth: pendingColor (typingAttributes is reset by
            // textViewDidBeginEditing after the menu closes).
            let currentColor = pendingColor ?? (attrs[.pinkhaColor] as? String)
            if currentColor == nom {
                attrs.removeValue(forKey: .pinkhaColor)
                attrs[.foregroundColor] = UIColor.label
                pendingColor = nil
            } else {
                attrs[.foregroundColor] = uiColorFromName(nom)
                attrs[.pinkhaColor]     = nom
                pendingColor = nom
            }
        case .highlight(let name):
            // Same as the colour: the menu's closing resets `typingAttributes`.
            let color = HighlightColor(name: name)
            pendingHighlight = (pendingHighlight ?? HighlightColor.of(attrs)) == color ? nil : color
            attrs = withHighlight(attrs, pendingHighlight)
        case .comment, .note:
            let aside: Aside = style == .comment ? .comment : .note
            pendingAside = (pendingAside ?? Aside.of(attrs)) == aside ? nil : aside
            attrs = withAside(attrs, pendingAside)
        default: break
        }
        tv.typingAttributes = attrs
        updateToolbar()
        clearRememberedSelection()
        _ = tv.becomeFirstResponder()
    }
}
