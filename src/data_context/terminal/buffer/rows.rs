use std::{collections::VecDeque, sync::Arc};

use alacritty_terminal::{
    grid::Dimensions,
    index::{Column, Line},
    term::{Term, TermMode, cell::Flags},
};

use super::{MAX_SCROLLBACK_LINES, TerminalPtyProxy};

#[derive(Default)]
pub(super) struct PrimaryRows {
    retired: u64,
    timestamps: VecDeque<Option<Arc<str>>>,
}

pub(super) struct Position {
    history: usize,
    cursor: usize,
    screen_top: usize,
}

pub(super) struct BeforeResize {
    groups: Vec<Vec<Option<Arc<str>>>>,
    cursor_group: usize,
}

impl PrimaryRows {
    pub(super) fn position(&self, terminal: &Term<TerminalPtyProxy>) -> Option<Position> {
        if terminal.mode().contains(TermMode::ALT_SCREEN) {
            return None;
        }
        let grid = terminal.grid();
        let history = grid.history_size();
        Some(Position {
            history,
            cursor: history + grid.cursor.point.line.0 as usize,
            screen_top: screen_row_key(terminal, 0),
        })
    }

    pub(super) fn record_output(&mut self, before: Position, terminal: &Term<TerminalPtyProxy>) {
        let Some(after) = self.position(terminal) else {
            return;
        };
        let history_growth = after.history.saturating_sub(before.history);
        // Once history fills up, the old top row still moves into history even
        // when the history length stays the same.
        let scrolled = if after.history == MAX_SCROLLBACK_LINES
            && before.screen_top != after.screen_top
        {
            (history_growth.max(1)..=after.history)
                .find(|&distance| screen_row_key(terminal, -(distance as i32)) == before.screen_top)
                .unwrap_or(history_growth)
        } else {
            history_growth
        };
        let retired = (before.history + scrolled).saturating_sub(after.history);
        if retired != 0 {
            self.retired += retired as u64;
            self.timestamps.drain(..retired.min(self.timestamps.len()));
        }

        let start = before.cursor.saturating_sub(retired).min(after.cursor);
        if self.timestamps.len() <= after.cursor {
            self.timestamps.resize(after.cursor + 1, None);
        }
        let mut timestamp: Option<Arc<str>> = None;
        for index in start..=after.cursor {
            self.timestamps[index].get_or_insert_with(|| {
                timestamp
                    .get_or_insert_with(|| {
                        chrono::Local::now().format("%H:%M:%S").to_string().into()
                    })
                    .clone()
            });
        }
        if retired != 0 {
            tracing::debug!(
                "SSH terminal grid rows retired: retired={retired}, retained_history={}",
                after.history
            );
        }
    }

    pub(super) fn metadata(
        &self,
        history: usize,
        row: i32,
        has_content: bool,
    ) -> (Option<u64>, Option<Arc<str>>) {
        let index = (history as i32 + row) as usize;
        let timestamp = self.timestamps.get(index).cloned().flatten();
        let number = (timestamp.is_some() || has_content).then(|| self.number(history, row));
        (number, timestamp)
    }

    pub(super) fn number(&self, history: usize, row: i32) -> u64 {
        self.retired + (history as i32 + row) as u64 + 1
    }

    pub(super) fn before_resize(&self, terminal: &Term<TerminalPtyProxy>) -> Option<BeforeResize> {
        let position = self.position(terminal)?;
        let mut groups = Vec::new();
        let mut cursor_group = 0;
        for (index, rows) in logical_rows(terminal).into_iter().enumerate() {
            if rows.contains(&position.cursor) {
                cursor_group = index;
            }
            groups.push(
                rows.map(|row| self.timestamps.get(row).cloned().flatten())
                    .collect(),
            );
        }
        Some(BeforeResize {
            groups,
            cursor_group,
        })
    }

    pub(super) fn after_resize(
        &mut self,
        before: Option<BeforeResize>,
        terminal: &Term<TerminalPtyProxy>,
    ) {
        let Some((before, position)) = before.zip(self.position(terminal)) else {
            self.timestamps.clear();
            return;
        };
        let groups = logical_rows(terminal);
        let cursor_group = groups
            .iter()
            .position(|rows| rows.contains(&position.cursor))
            .unwrap_or_default();
        let shift = before.cursor_group as isize - cursor_group as isize;
        self.timestamps.clear();
        for (index, rows) in groups.into_iter().enumerate() {
            let old_index = index.checked_add_signed(shift);
            let previous = old_index.and_then(|index| before.groups.get(index));
            match previous {
                Some(previous) if previous.len() == rows.len() => {
                    self.timestamps.extend(previous.iter().cloned());
                }
                Some(previous) => {
                    let timestamp = previous.iter().flatten().next().cloned();
                    self.timestamps
                        .extend(std::iter::repeat_n(timestamp, rows.len()));
                }
                None => self
                    .timestamps
                    .extend(std::iter::repeat_n(None, rows.len())),
            }
        }
    }
}

fn screen_row_key(terminal: &Term<TerminalPtyProxy>, row: i32) -> usize {
    // Grid rotation moves the row's cell allocation with its contents.
    std::ptr::from_ref(&terminal.grid()[Line(row)][Column(0)]) as usize
}

fn logical_rows(terminal: &Term<TerminalPtyProxy>) -> Vec<std::ops::Range<usize>> {
    let grid = terminal.grid();
    let history = grid.history_size();
    let last_column = Column(grid.columns() - 1);
    let mut groups = Vec::new();
    let mut start = 0;
    for index in 0..grid.total_lines() {
        let row = Line(index as i32 - history as i32);
        let wraps = grid[row][last_column].flags.contains(Flags::WRAPLINE);
        if !wraps || index + 1 == grid.total_lines() {
            groups.push(start..index + 1);
            start = index + 1;
        }
    }
    groups
}
