use alacritty_terminal::{grid::Dimensions, term::TermMode};

use crate::domain::terminal::TerminalCommandEcho;

use super::TerminalBuffer;

impl TerminalBuffer {
    pub(crate) fn command_echo(&self, submitted_row: Option<u64>) -> Option<TerminalCommandEcho> {
        if self
            .terminal
            .mode()
            .intersects(TermMode::ALT_SCREEN | TermMode::VI)
        {
            return None;
        }
        let grid = self.terminal.grid();
        let history = grid.history_size();
        let cursor = &grid.cursor;
        let cursor_row = cursor.point.line.0;
        let first_row = -(history as i32);
        let last_row = grid.screen_lines() as i32 - 1;
        let mut start = if let Some(number) = submitted_row {
            let first_number = self.primary_rows.number(history, first_row);
            first_row.checked_add(i32::try_from(number.checked_sub(first_number)?).ok()?)?
        } else {
            cursor_row
        };
        if start < first_row || start > last_row {
            return None;
        }
        let original_start = start;
        while start > first_row && self.line_wraps(start - 1) {
            start -= 1;
            if original_start - start > 128 {
                return None;
            }
        }
        let row = self.primary_rows.number(history, start);
        if submitted_row.is_some_and(|expected| expected != row) {
            return None;
        }
        let mut end = start;
        while end < last_row && self.line_wraps(end) {
            end += 1;
            if end - start > 128 {
                return None;
            }
        }
        let active = (start..=end).contains(&cursor_row);
        let mut text = String::new();
        if active {
            // Only read through the input cursor. A shell can show status text to its right.
            self.append_grid_text(start..cursor_row, &mut text);
            let cursor_column = cursor.point.column.0 + usize::from(cursor.input_needs_wrap);
            self.append_grid_row_text(cursor_row, cursor_column, &mut text);
        } else {
            self.append_grid_text(start..end + 1, &mut text);
        }
        Some(TerminalCommandEcho { row, text, active })
    }
}
