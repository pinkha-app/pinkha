use serde::{Deserialize, Serialize};

/// Inline style applied to a text segment.
///
/// Styles can be combined on the same [`InlineText`] by listing multiple values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum InlineStyle {
    /// **Bold** text.
    Bold,
    /// __Underlined__ text.
    Underline,
    /// ~~Strikethrough~~ text.
    Strikethrough,
    /// Hyperlink. The inner `String` is the URL.
    Link(String),
    /// _Italic_ text.
    Italic,
    /// Colored text. The inner `String` is the color name (e.g. `"red"`).
    Color(String),
    /// Source text that a host format could not interpret (a Markdown
    /// `#tag`, unknown HTML…). The run's `content` is kept
    /// verbatim: shown as typed, and written back without any escaping.
    Raw,
    /// `Inline code`. The run's `content` is literal: no other markup is read
    /// inside it.
    Code,
    /// A picture inside the text. The run's `content` is what it shows, in
    /// words; the inner `String` is its URL.
    Image(String),
    /// The mark of a footnote. The inner `String` is the note's label, which
    /// is also the run's `content`.
    Footnote(String),
    /// A band behind the text, as a marker pen leaves. The inner `String` is
    /// its colour, empty for the usual one.
    Highlight(String),
    /// What only the author reads. The run's `content` is literal.
    Comment,
    /// A note written where it is called. Runs that touch are one note.
    Note,
    /// A formula. The run's `content` is its TeX, without the `$` around it.
    Math,
    /// What a link or an image says when it is pointed at. Means nothing on a
    /// run that is neither.
    Title(String),
}

/// A run of text sharing the same set of [`InlineStyle`]s.
///
/// A `Vec<InlineText>` is the canonical serializable representation of a
/// styled paragraph. [`RichText`](crate::RichText) is the in-memory editing
/// form; the two convert to each other without loss.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InlineText {
    /// Plain text content of this run.
    pub content: String,
    /// Styles applied to the whole run.
    pub styles: Vec<InlineStyle>,
}
