//! A table block: rich text in rows and columns, as GitHub Flavored Markdown
//! has them. The first row is the header; it may be left blank.

use serde::{Deserialize, Serialize};

use super::leaf::InlineText;

/// How the text of a column is set.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColumnAlignment {
    /// The reader's own: the start of the line.
    #[default]
    Natural,
    Left,
    Center,
    Right,
}

pub type Cell = Vec<InlineText>;

/// Always rectangular, with at least one row and one column: whatever is
/// read or built is completed with blank cells, never cut.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "TableFields")]
pub struct Table {
    alignments: Vec<ColumnAlignment>,
    rows: Vec<Vec<Cell>>,
}

#[derive(Deserialize)]
struct TableFields {
    #[serde(default)]
    alignments: Vec<ColumnAlignment>,
    #[serde(default)]
    rows: Vec<Vec<Cell>>,
}

impl From<TableFields> for Table {
    fn from(fields: TableFields) -> Self {
        Self::new(fields.alignments, fields.rows)
    }
}

/// A change of a table's shape. Indexes count the header as row 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableEdit {
    /// The new row takes this place; the length adds one at the end.
    InsertRow(usize),
    DeleteRow(usize),
    MoveRow {
        from: usize,
        to: usize,
    },
    InsertColumn(usize),
    DeleteColumn(usize),
    MoveColumn {
        from: usize,
        to: usize,
    },
    AlignColumn {
        column: usize,
        alignment: ColumnAlignment,
    },
}

impl Table {
    pub fn new(mut alignments: Vec<ColumnAlignment>, mut rows: Vec<Vec<Cell>>) -> Self {
        let columns = rows
            .iter()
            .map(Vec::len)
            .chain([alignments.len(), 1])
            .max()
            .unwrap_or(1);
        alignments.resize(columns, ColumnAlignment::default());
        if rows.is_empty() {
            rows.push(Vec::new());
        }
        for row in &mut rows {
            row.resize(columns, Cell::new());
        }
        Self { alignments, rows }
    }

    /// A blank table: a header and `rows - 1` rows below it.
    pub fn blank(columns: usize, rows: usize) -> Self {
        Self::new(
            vec![ColumnAlignment::default(); columns],
            vec![Vec::new(); rows],
        )
    }

    pub fn alignments(&self) -> &[ColumnAlignment] {
        &self.alignments
    }

    /// Every row, the header first.
    pub fn rows(&self) -> &[Vec<Cell>] {
        &self.rows
    }

    pub fn column_count(&self) -> usize {
        self.alignments.len()
    }

    pub fn cells(&self) -> impl Iterator<Item = &Cell> {
        self.rows.iter().flatten()
    }

    pub fn cells_mut(&mut self) -> impl Iterator<Item = &mut Cell> {
        self.rows.iter_mut().flatten()
    }

    pub fn has_blank_header(&self) -> bool {
        self.rows[0]
            .iter()
            .all(|cell| plain(cell).trim().is_empty())
    }

    /// The text of the table, a line per row, for search.
    pub fn plain_text(&self) -> String {
        self.rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(plain)
                    .filter(|cell| !cell.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Applies `edit`; `false` when it does not fit the table, which is then
    /// unchanged. The last row and the last column cannot be deleted.
    ///
    /// The row that becomes first is the header: moving a row there, or
    /// deleting the header, promotes it.
    pub fn edit(&mut self, edit: TableEdit) -> bool {
        let (rows, columns) = (self.rows.len(), self.column_count());
        match edit {
            TableEdit::InsertRow(at) if at <= rows => {
                self.rows.insert(at, vec![Cell::new(); columns]);
            }
            TableEdit::DeleteRow(at) if at < rows && rows > 1 => {
                self.rows.remove(at);
            }
            TableEdit::MoveRow { from, to } if from < rows && to < rows && from != to => {
                let row = self.rows.remove(from);
                self.rows.insert(to, row);
            }
            TableEdit::InsertColumn(at) if at <= columns => {
                self.alignments.insert(at, ColumnAlignment::default());
                for row in &mut self.rows {
                    row.insert(at, Cell::new());
                }
            }
            TableEdit::DeleteColumn(at) if at < columns && columns > 1 => {
                self.alignments.remove(at);
                for row in &mut self.rows {
                    row.remove(at);
                }
            }
            TableEdit::MoveColumn { from, to } if from < columns && to < columns && from != to => {
                let alignment = self.alignments.remove(from);
                self.alignments.insert(to, alignment);
                for row in &mut self.rows {
                    let cell = row.remove(from);
                    row.insert(to, cell);
                }
            }
            TableEdit::AlignColumn { column, alignment }
                if column < columns && self.alignments[column] != alignment =>
            {
                self.alignments[column] = alignment;
            }
            _ => return false,
        }
        true
    }
}

fn plain(cell: &Cell) -> String {
    cell.iter().map(|run| run.content.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(text: &str) -> Cell {
        if text.is_empty() {
            return Vec::new();
        }
        vec![InlineText {
            content: text.into(),
            styles: vec![],
        }]
    }

    fn table(rows: &[&str]) -> Table {
        let rows = rows
            .iter()
            .map(|row| row.split(' ').map(cell).collect())
            .collect();
        Table::new(vec![], rows)
    }

    fn shown(table: &Table) -> Vec<String> {
        table
            .rows()
            .iter()
            .map(|row| {
                row.iter()
                    .map(|c| {
                        let text = plain(c);
                        if text.is_empty() { "·".into() } else { text }
                    })
                    .collect::<Vec<String>>()
                    .join(" ")
            })
            .collect()
    }

    #[test]
    fn a_table_is_completed_never_cut() {
        assert_eq!(shown(&table(&["a", "b c d"])), ["a · ·", "b c d"]);
        assert_eq!(table(&["a", "b c d"]).alignments().len(), 3);
        assert_eq!(shown(&Table::new(vec![], vec![])), ["·"]);
        assert_eq!(shown(&Table::blank(2, 3)), ["· ·"; 3]);
    }

    #[test]
    fn a_ragged_table_in_json_is_completed_and_reads_back() {
        let json = r#"{"alignments":["Right"],"rows":[[[]],[[{"content":"x","styles":[]}],[]]]}"#;
        let read: Table = serde_json::from_str(json).expect("table");
        assert_eq!(shown(&read), ["· ·", "x ·"]);
        let again: Table =
            serde_json::from_str(&serde_json::to_string(&read).expect("json")).expect("table");
        assert_eq!(again, read);
    }

    #[test]
    fn rows_and_columns_are_added_moved_and_removed() {
        let mut t = table(&["a b", "c d"]);
        assert!(t.edit(TableEdit::InsertRow(2)));
        assert_eq!(shown(&t), ["a b", "c d", "· ·"]);
        assert!(t.edit(TableEdit::MoveRow { from: 1, to: 0 }));
        assert_eq!(shown(&t), ["c d", "a b", "· ·"], "it becomes the header");
        assert!(t.edit(TableEdit::DeleteRow(2)));
        assert!(t.edit(TableEdit::AlignColumn {
            column: 0,
            alignment: ColumnAlignment::Center
        }));
        assert!(t.edit(TableEdit::InsertColumn(0)));
        assert_eq!(shown(&t), ["· c d", "· a b"]);
        assert!(t.edit(TableEdit::MoveColumn { from: 1, to: 2 }));
        assert_eq!(shown(&t), ["· d c", "· b a"]);
        assert_eq!(
            t.alignments(),
            [
                ColumnAlignment::Natural,
                ColumnAlignment::Natural,
                ColumnAlignment::Center
            ],
            "the alignment moves with its column"
        );
        assert!(t.edit(TableEdit::DeleteColumn(0)));
        assert_eq!(shown(&t), ["d c", "b a"]);
    }

    #[test]
    fn what_does_not_fit_changes_nothing() {
        let mut t = table(&["a"]);
        let before = t.clone();
        for edit in [
            TableEdit::DeleteRow(0),
            TableEdit::DeleteColumn(0),
            TableEdit::InsertRow(2),
            TableEdit::InsertColumn(9),
            TableEdit::MoveRow { from: 0, to: 0 },
            TableEdit::MoveColumn { from: 0, to: 1 },
            TableEdit::AlignColumn {
                column: 1,
                alignment: ColumnAlignment::Left,
            },
        ] {
            assert!(!t.edit(edit), "{edit:?}");
            assert_eq!(t, before);
        }
    }
}
