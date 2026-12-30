import Foundation
import PinkhaRichText

// ── The block types, as `/` commands ─────────────────────────────────────────

extension NewBlockType {
    /// The whole block picker, in its order.
    static let slashCommands: [SlashCommand] = allCases.map { type in
        SlashCommand(id: type.rawValue,
                     title: Bundle.main.localizedString(forKey: type.displayKey, value: nil, table: nil),
                     symbol: type.icone,
                     keywords: type.slashKeywords)
    }

    /// French and English names, whatever the app's language: the author types
    /// either. Accents, case and spaces are ignored when matching.
    private var slashKeywords: [String] {
        switch self {
        case .text:     return ["Text", "Texte", "Paragraph", "Paragraphe"]
        case .title1:   return ["Title 1", "Titre 1", "Heading 1", "H1"]
        case .title2:   return ["Title 2", "Titre 2", "Heading 2", "H2"]
        case .title3:   return ["Title 3", "Titre 3", "Heading 3", "H3"]
        case .title4:   return ["Title 4", "Titre 4", "Heading 4", "H4"]
        case .title5:   return ["Title 5", "Titre 5", "Heading 5", "H5"]
        case .title6:   return ["Title 6", "Titre 6", "Heading 6", "H6"]
        case .quote:    return ["Quote", "Citation"]
        case .callout:  return ["Callout", "Encart", "Encadré"]
        case .titledCallout:
            return ["Titled callout", "Encadré typé", "Warning", "Attention", "Info", "Tip", "Astuce", "Danger"]
        case .todo:     return ["To do", "À faire", "Task", "Tâche", "Checkbox", "Case à cocher"]
        case .bulleted: return ["Bulleted list", "Liste à puces", "Unordered list"]
        case .numbered: return ["Numbered list", "Liste numérotée", "Ordered list"]
        case .code:     return ["Code block", "Bloc de code", "Source"]
        case .formula:  return ["Formula", "Formule", "Math", "Maths", "Equation", "Équation", "TeX", "LaTeX"]
        case .diagram:  return ["Diagram", "Diagramme", "Schéma", "Mermaid", "Flowchart", "Organigramme"]
        case .comment:  return ["Comment", "Commentaire", "Hidden", "Caché"]
        case .table:    return ["Table", "Tableau", "Grid", "Grille"]
        case .footnote: return ["Footnote", "Note de bas de page", "Reference", "Référence"]
        case .divider:  return ["Divider", "Séparateur", "Line", "Ligne"]
        case .leaf:     return ["Leaf", "Feuille", "Page", "Subpage", "Sous-page"]
        case .image:    return ["Image", "Photo", "Picture"]
        case .pdf:      return ["PDF", "Document", "File", "Fichier"]
        case .video:    return ["Video", "Vidéo", "Movie", "Film", "Clip"]
        case .verse:    return ["ONT Bible verse", "La Bible ONT", "Verset"]
        }
    }
}
