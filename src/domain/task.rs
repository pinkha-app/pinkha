//! The state of a task, as the character in its box: `[ ]`, `[x]`, and the
//! others Markdown apps give a meaning to (`[/]`, `[-]`, `[?]`…).

use crate::domain::leaf::{Block, BlockContent};

pub const OPEN: char = ' ';
pub const DONE: char = 'x';
pub const IN_PROGRESS: char = '/';
pub const CANCELLED: char = '-';

/// Whether a box can hold this character beside [`OPEN`] and [`DONE`].
pub fn is_mark(mark: char) -> bool {
    !mark.is_whitespace() && !mark.is_control() && !matches!(mark, 'x' | 'X' | '[' | ']' | '\\')
}

/// Whether nothing is left to do.
fn is_over(state: char) -> bool {
    matches!(state, DONE | 'X' | CANCELLED)
}

impl Block {
    /// The character in the task's box; `None` for any other block.
    pub fn task_state(&self) -> Option<char> {
        let BlockContent::Todo { done, .. } = &self.content else {
            return None;
        };
        let plain = if *done { DONE } else { OPEN };
        Some(
            self.task_mark
                .filter(|mark| is_mark(*mark))
                .unwrap_or(plain),
        )
    }

    /// `false` when the block is no task, or no box can hold `state`.
    pub fn set_task_state(&mut self, state: char) -> bool {
        let BlockContent::Todo { done, .. } = &mut self.content else {
            return false;
        };
        let is_plain = matches!(state, OPEN | DONE | 'X');
        if !is_plain && !is_mark(state) {
            return false;
        }
        *done = is_over(state);
        self.task_mark = (!is_plain).then_some(state);
        true
    }
}
