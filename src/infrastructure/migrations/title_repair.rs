//! v21 (#543) and v22 (#542): the title a leaf shares with its row.
//!
//! v21 gives leaves back the part of their title the old inline
//! parser dropped.
//!
//! A leaf titled `Word [x] rest` was stored as `Word  rest`. When the leaf
//! is a row of a book, the row's Title cell was stored without going through
//! the parser and still holds the whole name: the only surviving copy. It
//! must be read before anything copies the leaf's title over the row's, which
//! is what v22 does.

use rusqlite::Connection;
use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::domain::book::Book;
use crate::domain::leaf::{InlineStyle, InlineText};
use crate::domain::parser::parse_inline;

/// The title a leaf should have had, given the name its row kept: `None`
/// unless `leaf_title` is exactly what the old parser made of `row_name` and
/// it lost something doing so. Any other difference is a rename.
fn undamaged_title(row_name: &str, leaf_title: &[InlineText]) -> Option<Vec<InlineText>> {
    let title = parse_inline(row_name);
    let damaged = legacy_parse_inline(row_name);
    (joined(&damaged) == joined(leaf_title) && plain(&title) != plain(leaf_title)).then_some(title)
}

fn plain(runs: &[InlineText]) -> String {
    runs.iter().map(|r| r.content.as_str()).collect()
}

/// Neighbouring runs of the same style as one: where a title is cut says
/// nothing about what it reads.
fn joined(runs: &[InlineText]) -> Vec<InlineText> {
    let mut out: Vec<InlineText> = Vec::new();
    for run in runs.iter().filter(|r| !r.content.is_empty()) {
        match out.last_mut() {
            Some(last) if last.styles == run.styles => last.content.push_str(&run.content),
            _ => out.push(run.clone()),
        }
    }
    out
}

/// Restores every damaged title from its row. The leaf's `updated_at` stays:
/// this is not an edit.
pub(super) fn restore_titles_from_rows(conn: &Connection) -> Result<(), PinkhaError> {
    for (_, book) in stored_books(conn)? {
        for entry in &book.entries {
            if let (Some(leaf), Some(name)) = (book.row_leaf(entry), book.row_title(entry)) {
                restore_title(conn, leaf, &plain(name))?;
            }
        }
    }
    Ok(())
}

fn stored_title(conn: &Connection, leaf: Uuid) -> Option<Vec<InlineText>> {
    let json: Option<String> = conn
        .query_row(
            "SELECT json_extract(data, '$.title') FROM leaves WHERE id = ?1",
            [leaf.to_string()],
            |row| row.get(0),
        )
        .unwrap_or(None);
    serde_json::from_str(&json?).ok()
}

/// Copies each leaf's title into the rows bound to it. The book's
/// `updated_at` stays: this is not an edit.
pub(super) fn copy_titles_to_rows(conn: &Connection) -> Result<(), PinkhaError> {
    for (id, mut book) in stored_books(conn)? {
        if book.adopt_leaf_titles(|leaf| stored_title(conn, leaf)) {
            conn.execute(
                "UPDATE books SET data = ?1 WHERE id = ?2",
                rusqlite::params![serde_json::to_string(&book)?, id],
            )
            .map_err(|e| PinkhaError::Db(e.to_string()))?;
        }
    }
    Ok(())
}

/// Every book, composted ones included. A blob that does not parse is left
/// alone rather than failing the opening of the whole library.
fn stored_books(conn: &Connection) -> Result<Vec<(String, Book)>, PinkhaError> {
    let db = |e: rusqlite::Error| PinkhaError::Db(e.to_string());
    let mut stmt = conn.prepare("SELECT id, data FROM books").map_err(db)?;
    let rows: Vec<(String, String)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(db)?
        .collect::<Result<_, _>>()
        .map_err(db)?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, data)| Some((id, serde_json::from_str(&data).ok()?)))
        .collect())
}

fn restore_title(conn: &Connection, leaf: Uuid, row_name: &str) -> Result<(), PinkhaError> {
    let Some(title) =
        stored_title(conn, leaf).and_then(|leaf_title| undamaged_title(row_name, &leaf_title))
    else {
        return Ok(());
    };
    // The columns and the blob together: the next `save()` serialises from
    // the blob.
    conn.execute(
        "UPDATE leaves
            SET title_text = ?1,
                title_json = ?2,
                data       = json_set(data, '$.title', json(?2))
          WHERE id = ?3",
        rusqlite::params![
            plain(&title),
            serde_json::to_string(&title)?,
            leaf.to_string()
        ],
    )
    .map_err(|e| PinkhaError::Db(e.to_string()))?;
    Ok(())
}

enum LinkState {
    Text(String),
    WaitingUrl(String),
    Url(String, String),
}

enum ColorState {
    ColorName(String),
    Text(String, String), // (colour, text)
}

fn flush(result: &mut Vec<InlineText>, current_text: &mut String, styles: Vec<InlineStyle>) {
    if !current_text.is_empty() {
        result.push(InlineText {
            content: current_text.clone(),
            styles,
        });
        current_text.clear();
    }
}

fn active_styles(
    bold: bool,
    italic: bool,
    underline: bool,
    strikethrough: bool,
) -> Vec<InlineStyle> {
    let mut styles = vec![];
    if bold {
        styles.push(InlineStyle::Bold);
    }
    if italic {
        styles.push(InlineStyle::Italic);
    }
    if underline {
        styles.push(InlineStyle::Underline);
    }
    if strikethrough {
        styles.push(InlineStyle::Strikethrough);
    }
    styles
}

/// The inline parser as it was until #543, kept word for word: it dropped
/// `[text]` without an url, an unclosed `{`, and every unpaired marker.
fn legacy_parse_inline(input: &str) -> Vec<InlineText> {
    let mut block: Vec<InlineText> = vec![];
    let mut current_text = String::new();
    let mut chars = input.chars().peekable();
    let mut bold = false;
    let mut italic = false;
    let mut underline = false;
    let mut strikethrough = false;
    let mut link: Option<LinkState> = None;
    let mut color: Option<ColorState> = None;

    while let Some(ch) = chars.next() {
        match ch {
            '*' if chars.peek() == Some(&'*') && link.is_none() && color.is_none() => {
                chars.next();
                flush(
                    &mut block,
                    &mut current_text,
                    active_styles(bold, italic, underline, strikethrough),
                );
                bold = !bold;
            }
            '*' if link.is_none() && color.is_none() => current_text.push('*'),

            '~' if chars.peek() == Some(&'~') && link.is_none() && color.is_none() => {
                chars.next();
                flush(
                    &mut block,
                    &mut current_text,
                    active_styles(bold, italic, underline, strikethrough),
                );
                strikethrough = !strikethrough;
            }
            '~' if link.is_none() && color.is_none() => current_text.push('~'),

            '_' if chars.peek() == Some(&'_') && link.is_none() && color.is_none() => {
                chars.next();
                flush(
                    &mut block,
                    &mut current_text,
                    active_styles(bold, italic, underline, strikethrough),
                );
                underline = !underline;
            }
            '_' if link.is_none() && color.is_none() => {
                flush(
                    &mut block,
                    &mut current_text,
                    active_styles(bold, italic, underline, strikethrough),
                );
                italic = !italic;
            }

            '{' if link.is_none() && color.is_none() => {
                flush(
                    &mut block,
                    &mut current_text,
                    active_styles(bold, italic, underline, strikethrough),
                );
                color = Some(ColorState::ColorName(String::new()));
            }
            ':' if matches!(color, Some(ColorState::ColorName(_))) => {
                if let Some(ColorState::ColorName(name)) = color.take() {
                    color = Some(ColorState::Text(name, String::new()));
                }
            }
            '}' if color.is_some() => match color.take() {
                None => {}
                Some(ColorState::Text(color_name, mut text)) => {
                    flush(&mut block, &mut text, vec![InlineStyle::Color(color_name)]);
                }
                Some(ColorState::ColorName(name)) => {
                    current_text.push('{');
                    current_text.push_str(&name);
                    current_text.push('}');
                }
            },

            '[' if link.is_none() && color.is_none() => {
                flush(
                    &mut block,
                    &mut current_text,
                    active_styles(bold, italic, underline, strikethrough),
                );
                link = Some(LinkState::Text(String::new()));
            }
            ']' if matches!(link, Some(LinkState::Text(_))) => {
                if let Some(LinkState::Text(content)) = link.take() {
                    link = Some(LinkState::WaitingUrl(content));
                }
            }
            '(' if matches!(link, Some(LinkState::WaitingUrl(_))) => {
                if let Some(LinkState::WaitingUrl(content)) = link.take() {
                    link = Some(LinkState::Url(content, String::new()));
                }
            }
            ')' if matches!(link, Some(LinkState::Url(_, _))) => {
                if let Some(LinkState::Url(mut content, url)) = link.take() {
                    flush(&mut block, &mut content, vec![InlineStyle::Link(url)]);
                }
            }

            _ => {
                if let Some(LinkState::Text(ref mut content)) = link {
                    content.push(ch);
                } else if let Some(LinkState::Url(_, ref mut url)) = link {
                    url.push(ch);
                } else if let Some(ColorState::ColorName(ref mut name)) = color {
                    name.push(ch);
                } else if let Some(ColorState::Text(_, ref mut text)) = color {
                    text.push(ch);
                } else {
                    current_text.push(ch);
                }
            }
        }
    }

    if !current_text.is_empty() {
        block.push(InlineText {
            content: current_text,
            styles: active_styles(bold, italic, underline, strikethrough),
        });
    }

    block
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::book::{Entry, PAGE_LINK_PROPERTY, Property, PropertyType, PropertyValue};
    use crate::domain::leaf::Leaf;
    use crate::infrastructure::migrations::apply_migrations;
    use std::collections::HashMap;

    fn run(content: &str) -> InlineText {
        InlineText {
            content: content.into(),
            styles: vec![],
        }
    }

    #[test]
    fn a_cut_title_is_told_from_a_rename() {
        for (row, leaf) in [
            ("Word [x] rest", "Word  rest"),
            ("[Draft] Notes", " Notes"),
            ("Notes [2", "Notes "),
            ("Plan {b", "Plan "),
            ("file_name", "filename"),
        ] {
            let stored = legacy_parse_inline(row);
            assert_eq!(plain(&stored), leaf, "the old parser on {row}");
            let whole = undamaged_title(row, &stored).map(|t| plain(&t));
            assert_eq!(whole.as_deref(), Some(row));
            // The same title saved since as a single run.
            if joined(&stored).len() == 1 {
                assert!(undamaged_title(row, &[run(leaf)]).is_some());
            }
        }
        for (row, leaf) in [
            ("Word [x] rest", "Word rest"),
            ("Word [x] rest", "Another name"),
            ("Word [x] rest", "Word [x] rest"),
            ("Word [x] rest", ""),
            ("Same", "Same"),
            ("Old", "New"),
        ] {
            assert_eq!(undamaged_title(row, &[run(leaf)]), None, "{row} / {leaf}");
        }
        // Markup the old parser read right: nothing was lost.
        let read = legacy_parse_inline("**Bold** name");
        assert_eq!(undamaged_title("**Bold** name", &read), None);
    }

    fn insert_leaf(conn: &Connection, title: Vec<InlineText>) -> Uuid {
        let leaf = Leaf::new(title);
        conn.execute(
            "INSERT INTO leaves (id, title_text, title_json, updated_at, created_at,
                                 published_at, data)
             VALUES (?1, ?2, ?3, 'before', 'before', 'before', ?4)",
            rusqlite::params![
                leaf.id.to_string(),
                plain(&leaf.title),
                serde_json::to_string(&leaf.title).expect("title"),
                serde_json::to_string(&leaf).expect("leaf"),
            ],
        )
        .expect("insert");
        leaf.id
    }

    /// The three copies of a title, and when the leaf was last edited.
    fn stored(conn: &Connection, id: Uuid) -> (String, String, String, String) {
        conn.query_row(
            "SELECT title_text, title_json, json_extract(data, '$.title'), updated_at
               FROM leaves WHERE id = ?1",
            [id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .expect("leaf")
    }

    #[test]
    fn v21_restores_cut_titles_once_then_v22_names_the_rows() {
        let mut conn = Connection::open_in_memory().expect("open");
        apply_migrations(&mut conn).expect("initial");

        let name = Property::new("Name", PropertyType::Title);
        let link = Property::new(PAGE_LINK_PROPERTY, PropertyType::Text);
        let (name_id, link_id) = (name.id, link.id);
        let mut book = Book::new(vec![], vec![name, link]);
        let title = |text: &str| (name_id, PropertyValue::Title(vec![run(text)]));

        let cut = insert_leaf(&conn, legacy_parse_inline("Word [x] rest"));
        let by_cell = insert_leaf(&conn, legacy_parse_inline("Page [y]"));
        let renamed = insert_leaf(&conn, vec![run("A new name")]);
        book.entries = vec![
            Entry::with_leaf(HashMap::from([title("Word [x] rest")]), cut),
            Entry::new(HashMap::from([
                title("Page [y]"),
                (link_id, PropertyValue::Text(by_cell.to_string())),
            ])),
            Entry::with_leaf(HashMap::from([title("Old [z] name")]), renamed),
        ];
        conn.execute(
            "INSERT INTO books (id, updated_at, created_at, data) VALUES (?1, 'b', 'b', ?2)",
            [
                book.id.to_string(),
                serde_json::to_string(&book).expect("book"),
            ],
        )
        .expect("book");
        conn.execute(
            "INSERT INTO books (id, updated_at, created_at, data) VALUES ('x', 'b', 'b', '{}')",
            [],
        )
        .expect("a blob that is not a book");
        conn.pragma_update(None, "user_version", 20)
            .expect("as before v21");

        apply_migrations(&mut conn).expect("migrate");
        for (leaf, whole) in [
            (cut, "Word [x] rest"),
            (by_cell, "Page [y]"),
            (renamed, "A new name"),
        ] {
            let (text, json, blob, updated) = stored(&conn, leaf);
            assert_eq!(text, whole);
            assert_eq!(json, blob, "column and blob agree");
            let runs: Vec<InlineText> = serde_json::from_str(&blob).expect("runs");
            assert_eq!(runs, [run(whole)]);
            assert_eq!(updated, "before", "a repair is not an edit");
        }

        // v22: the row of the renamed leaf now has the leaf's name; the
        // restored titles were read before being copied over.
        let names = |conn: &Connection| -> Vec<String> {
            let (_, book) = stored_books(conn).expect("books").remove(0);
            book.entries
                .iter()
                .map(|e| plain(book.row_title(e).expect("name")))
                .collect()
        };
        assert_eq!(names(&conn), ["Word [x] rest", "Page [y]", "A new name"]);

        // Once only: a leaf later named like a cut title keeps that name.
        restore_title(&conn, cut, "unrelated").expect("no-op");
        let later = serde_json::to_string(&legacy_parse_inline("Word [x] rest")).expect("json");
        conn.execute(
            "UPDATE leaves SET data = json_set(data, '$.title', json(?1)) WHERE id = ?2",
            [later.as_str(), &cut.to_string()],
        )
        .expect("rename");
        apply_migrations(&mut conn).expect("reopen");
        assert_eq!(stored(&conn, cut).2, later);
    }
}
