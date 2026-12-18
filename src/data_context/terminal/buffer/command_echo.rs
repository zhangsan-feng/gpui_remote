use alacritty_terminal::{
    grid::Dimensions,
    index::Line,
    term::{TermMode, cell::LineLength},
};

use crate::domain::terminal::{TerminalCommandEcho, shell_prompt};

use super::TerminalBuffer;

impl TerminalBuffer {
    pub(crate) fn shell_line_editing(&self) -> bool {
        let mode = self.terminal.mode();
        mode.contains(TermMode::BRACKETED_PASTE)
            && !mode.intersects(TermMode::ALT_SCREEN | TermMode::VI)
    }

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
        while start > first_row && self.line_wraps(start - 1) {
            start -= 1;
            if cursor_row - start > 128 {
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
        let mut text = String::new();
        self.append_grid_text(start..end + 1, &mut text);
        let prompt_end = command_prompt_end(&text)?;
        let active = (start..=end).contains(&cursor_row);
        Some(TerminalCommandEcho {
            row,
            prompt: text[..prompt_end].to_owned(),
            command: text[prompt_end..].trim_matches(' ').to_owned(),
            active,
            at_end: active
                && cursor_row == end
                && (cursor.input_needs_wrap
                    || cursor.point.column >= grid[Line(end)].line_length()),
        })
    }
}

fn command_prompt_end(text: &str) -> Option<usize> {
    if let Some((_, end)) = shell_prompt(text) {
        return Some(end);
    }
    if let Some((prompt, rest)) = text.strip_prefix('[').and_then(|text| text.split_once(']'))
        && let Some((user, host_and_path)) = prompt.split_once('@')
        && !user.is_empty()
        && host_and_path
            .split_once(' ')
            .is_some_and(|(host, path)| !host.is_empty() && !path.is_empty())
        && rest.starts_with(['$', '#', '%'])
        && rest[1..].chars().next().is_none_or(|ch| ch == ' ')
    {
        return Some(prompt.len() + 3);
    }
    let rest = text
        .strip_prefix("bash-")
        .or_else(|| text.strip_prefix("sh-"))?;
    let (version, command) = rest.split_once(['$', '#'])?;
    (!version.is_empty()
        && version
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
        && command.chars().next().is_none_or(|ch| ch == ' '))
    .then_some(text.len() - command.len())
}
