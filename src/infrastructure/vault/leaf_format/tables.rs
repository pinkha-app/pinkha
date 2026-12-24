//! Tables, GitHub Flavored Markdown's: a header row, a delimiter row that
//! gives the alignments, then a row per line (`VAULT-FORMAT.md` § 24.4).
//!
//! `|` separates cells wherever it stands, inside a code span too, unless a
//! backslash comes before it. That backslash is taken off before the cell is
//! read as inline Markdown, and put back after it is written.

use crate::domain::leaf::InlineText;
use crate::domain::table::{Cell, ColumnAlignment, Table};

use super::BLANKS;

/// A table's source: its alignments, and the inline Markdown of its cells.
pub(crate) struct TableSource {
    pub alignments: Vec<ColumnAlignment>,
    pub rows: Vec<Vec<String>>,
}

impl TableSource {
    pub(crate) fn read(self, mut cell: impl FnMut(&str) -> Cell) -> Table {
        let rows = self
            .rows
            .iter()
            .map(|row| row.iter().map(|source| cell(source)).collect())
            .collect();
        Table::new(self.alignments, rows)
    }
}

/// True when `lines[at]` is the header of a table: the line below it is a
/// delimiter row with as many cells.
pub(crate) fn starts_table(lines: &[&str], at: usize) -> bool {
    let (Some(header), Some(below)) = (lines.get(at), lines.get(at + 1)) else {
        return false;
    };
    // A lone column needs a `|` to be told from a paragraph over a rule.
    (has_bar(header) || has_bar(below))
        && !header.trim_matches(BLANKS).is_empty()
        && delimiter_row(below).is_some_and(|alignments| alignments.len() == cells(header).len())
}

/// The table whose header is `lines[at]`, and the index after it. `ends`
/// tells a line that starts another block.
pub(crate) fn table_at(
    lines: &[&str],
    at: usize,
    ends: impl Fn(&str) -> bool,
) -> Option<(TableSource, usize)> {
    if !starts_table(lines, at) {
        return None;
    }
    let alignments = delimiter_row(lines[at + 1])?;
    let mut rows = vec![cells(lines[at])];
    let mut next = at + 2;
    while let Some(line) = lines.get(next)
        && !line.trim_matches(BLANKS).is_empty()
        && !ends(line)
    {
        rows.push(cells(line));
        next += 1;
    }
    Some((TableSource { alignments, rows }, next))
}

/// A `|` that separates cells. An escaped one is a character like another.
fn has_bar(line: &str) -> bool {
    escape_bars(line) != line
}

fn delimiter_row(line: &str) -> Option<Vec<ColumnAlignment>> {
    if line.starts_with('\t') || line.starts_with("    ") {
        return None;
    }
    cells(line)
        .iter()
        .map(|cell| {
            let dashes = cell.trim_start_matches(':').trim_end_matches(':');
            let marks = cell.len() - dashes.len();
            let valid = !dashes.is_empty() && dashes.bytes().all(|b| b == b'-') && marks <= 2;
            match (valid, cell.starts_with(':'), cell.ends_with(':')) {
                (true, false, false) => Some(ColumnAlignment::Natural),
                (true, true, false) if marks == 1 => Some(ColumnAlignment::Left),
                (true, false, true) if marks == 1 => Some(ColumnAlignment::Right),
                (true, true, true) if marks == 2 => Some(ColumnAlignment::Center),
                _ => None,
            }
        })
        .collect()
}

pub(crate) fn cell_count(line: &str) -> usize {
    cells(line).len()
}

/// The cells of a row, without the bars around it, each trimmed, `\|` as `|`.
fn cells(line: &str) -> Vec<String> {
    let line = line.trim_matches(BLANKS);
    let line = line.strip_prefix('|').unwrap_or(line);
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut chars = line.chars().peekable();
    let mut closed = false;
    while let Some(c) = chars.next() {
        closed = false;
        match c {
            '|' => {
                cells.push(std::mem::take(&mut cell));
                closed = true;
            }
            '\\' if chars.peek() == Some(&'|') => {
                chars.next();
                cell.push('|');
            }
            // Any other escape stays, and its character opens nothing here.
            '\\' if chars.peek() == Some(&'\\') => {
                chars.next();
                cell.push_str("\\\\");
            }
            _ => cell.push(c),
        }
    }
    if !closed || cells.is_empty() {
        cells.push(cell);
    }
    cells
        .iter()
        .map(|cell| cell.trim_matches(BLANKS).to_string())
        .collect()
}

/// Rows of cells separated by tabs, as every spreadsheet copies them. Two
/// rows at least, all of the same length: a lone tab is only a tab.
pub(crate) fn from_spreadsheet(text: &str) -> Option<Table> {
    let lines: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
    let tabs = |line: &&str| line.matches('\t').count();
    let columns = tabs(lines.first()?);
    let is_grid = lines.len() > 1
        && columns > 0
        && lines.iter().all(|line| tabs(line) == columns)
        // A list indented with tabs is text.
        && !lines.iter().all(|line| line.starts_with('\t'));
    is_grid.then(|| {
        let cell = |text: &str| match text.trim() {
            "" => Cell::new(),
            text => vec![InlineText {
                content: text.to_string(),
                styles: vec![],
            }],
        };
        let rows = lines
            .iter()
            .map(|line| line.split('\t').map(cell).collect())
            .collect();
        Table::new(vec![], rows)
    })
}

/// The lines of a table. `cell` writes a cell's inline Markdown for
/// [`Place::Cell`](super::inline_write::Place).
pub(crate) fn table_lines(table: &Table, cell: impl Fn(&Cell) -> String) -> Vec<String> {
    let row = |cells: &Vec<Cell>| {
        let mut line = String::from("|");
        for source in cells.iter().map(|c| escape_bars(&cell(c))) {
            line.push(' ');
            line.push_str(&source);
            line.push_str(if source.is_empty() { "|" } else { " |" });
        }
        line
    };
    let mut rule = String::from("|");
    for alignment in table.alignments() {
        rule.push_str(match alignment {
            ColumnAlignment::Natural => " --- |",
            ColumnAlignment::Left => " :-- |",
            ColumnAlignment::Center => " :-: |",
            ColumnAlignment::Right => " --: |",
        });
    }
    let mut lines = vec![row(&table.rows()[0]), rule];
    lines.extend(table.rows()[1..].iter().map(row));
    lines
}

/// A backslash before each `|` that has none: the ones of a link alias, a
/// code span or a destination, which inline Markdown does not escape.
fn escape_bars(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut escaped = false;
    for c in source.chars() {
        if c == '|' && !escaped {
            out.push('\\');
        }
        escaped = c == '\\' && !escaped;
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_split_cells_unless_escaped() {
        assert_eq!(cells("| a | b |"), ["a", "b"]);
        assert_eq!(cells("a | b"), ["a", "b"]);
        assert_eq!(cells("|a\\|b|`c\\|d`|"), ["a|b", "`c|d`"]);
        assert_eq!(
            cells("| a \\\\| b |"),
            ["a \\\\", "b"],
            "an escaped backslash"
        );
        assert_eq!(cells("| | |"), ["", ""]);
        assert_eq!(cells("||"), [""]);
        assert_eq!(cells("|"), [""]);
    }

    #[test]
    fn a_delimiter_row_gives_the_alignments() {
        use ColumnAlignment::{Center, Left, Natural, Right};
        assert_eq!(
            delimiter_row("| - | :-- | :-: | ---: |"),
            Some(vec![Natural, Left, Center, Right])
        );
        for line in ["| a |", "| :: |", "| -- - |", "| |", "    | - |", "| ::- |"] {
            assert_eq!(delimiter_row(line), None, "{line}");
        }
    }

    #[test]
    fn a_header_needs_as_many_cells_as_the_delimiter_row() {
        assert!(starts_table(&["a | b", "- | -"], 0));
        assert!(starts_table(&["| a |", "| - |"], 0));
        assert!(!starts_table(&["a | b", "| - |"], 0));
        assert!(!starts_table(&["a", "---"], 0), "a heading");
        assert!(!starts_table(&["\\|", "-"], 0), "no bar separates anything");
        assert!(!starts_table(&["a | b"], 0));
    }
}
