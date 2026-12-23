use super::leaf::InlineText;
use super::text_colour;

/// Reads the inline shorthands of a title or a line of text into styled runs
/// ([`chaqaq::parse_inline_with`]). `{name:text}` is a colour only when
/// `name` is one of Pinkha's; any other brace is text, and text is never
/// dropped (#543).
pub fn parse_inline(input: &str) -> Vec<InlineText> {
    chaqaq::parse_inline_with(input, |name| text_colour::canonical(name).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::leaf::InlineStyle;

    #[test]
    fn only_a_colour_of_the_palette_consumes_its_braces() {
        let run = |content: &str, styles| InlineText {
            content: content.into(),
            styles,
        };
        assert_eq!(
            parse_inline("{rouge:a} {note:b}"),
            [
                run("a", vec![InlineStyle::Color("rouge".into())]),
                run(" {note:b}", vec![])
            ]
        );
    }
}
