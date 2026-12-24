mod color {
    use alacritty_terminal::{
        term::{cell::Flags, color::Colors},
        vte::ansi::{Color, NamedColor, Rgb},
    };

    use crate::domain::terminal::{TerminalColor, TerminalRgb};

    pub(crate) fn resolve_color(
        color: Color,
        overrides: &Colors,
        foreground: bool,
        flags: Flags,
    ) -> TerminalColor {
        let color = match color {
            Color::Named(named) if foreground && flags.contains(Flags::BOLD) => {
                Color::Named(named.to_bright())
            }
            Color::Named(named) if foreground && flags.contains(Flags::DIM) => {
                Color::Named(named.to_dim())
            }
            color => color,
        };
        match color {
            Color::Spec(rgb) => TerminalColor::Rgb(rgb_to_terminal_rgb(rgb)),
            Color::Indexed(index) => overrides[index as usize]
                .map(|rgb| TerminalColor::Rgb(rgb_to_terminal_rgb(rgb)))
                .unwrap_or_else(|| {
                    if index < 16 {
                        ansi_color(index, false)
                    } else {
                        TerminalColor::Rgb(indexed_color(index))
                    }
                }),
            Color::Named(named) => overrides[named]
                .map(|rgb| TerminalColor::Rgb(rgb_to_terminal_rgb(rgb)))
                .unwrap_or_else(|| named_color(named)),
        }
    }

    fn rgb_to_terminal_rgb(value: Rgb) -> TerminalRgb {
        TerminalRgb {
            red: value.r,
            green: value.g,
            blue: value.b,
        }
    }

    fn named_color(color: NamedColor) -> TerminalColor {
        match color {
            NamedColor::Foreground | NamedColor::BrightForeground | NamedColor::Cursor => {
                TerminalColor::DefaultForeground
            }
            NamedColor::Background => TerminalColor::DefaultBackground,
            NamedColor::DimForeground => TerminalColor::DimForeground,
            NamedColor::Black
            | NamedColor::Red
            | NamedColor::Green
            | NamedColor::Yellow
            | NamedColor::Blue
            | NamedColor::Magenta
            | NamedColor::Cyan
            | NamedColor::White
            | NamedColor::BrightBlack
            | NamedColor::BrightRed
            | NamedColor::BrightGreen
            | NamedColor::BrightYellow
            | NamedColor::BrightBlue
            | NamedColor::BrightMagenta
            | NamedColor::BrightCyan
            | NamedColor::BrightWhite => ansi_color(color as u8, false),
            NamedColor::DimBlack
            | NamedColor::DimRed
            | NamedColor::DimGreen
            | NamedColor::DimYellow
            | NamedColor::DimBlue
            | NamedColor::DimMagenta
            | NamedColor::DimCyan
            | NamedColor::DimWhite => {
                ansi_color((color as usize - NamedColor::DimBlack as usize) as u8, true)
            }
        }
    }

    fn ansi_color(index: u8, dimmed: bool) -> TerminalColor {
        TerminalColor::Ansi { index, dimmed }
    }

    fn indexed_color(index: u8) -> TerminalRgb {
        if index < 232 {
            let value = index - 16;
            let component = |part: u8| {
                if part == 0 { 0 } else { 55 + part * 40 }
            };
            return TerminalRgb {
                red: component(value / 36),
                green: component((value % 36) / 6),
                blue: component(value % 6),
            };
        }
        let gray = 8 + (index - 232) * 10;
        TerminalRgb {
            red: gray,
            green: gray,
            blue: gray,
        }
    }
}

mod command_echo;
mod rows;

mod core {
    use std::sync::Arc;

    use alacritty_terminal::{
        grid::{Dimensions, Scroll},
        index::{Column, Line},
        term::{
            Config, Osc52, TermDamage, TermMode,
            cell::{Flags, LineLength},
        },
        vte::ansi,
    };

    use crate::domain::terminal::{
        McpTerminalHistoryPage, TerminalColor, TerminalCursor, TerminalCursorShape, TerminalFrame,
        TerminalLine, TerminalSpan, TerminalStyle, shell_prompt,
    };

    use super::{
        DEFAULT_COLUMNS, DEFAULT_ROWS, MAX_SCROLLBACK_LINES, Mutex, TerminalBuffer,
        TerminalPtyProxy, TerminalSize, VecDeque, color::resolve_color, rows::PrimaryRows,
    };

    impl TerminalBuffer {
        pub(crate) fn new() -> Self {
            let pending_writes = Arc::new(Mutex::new(VecDeque::new()));
            let event_proxy = TerminalPtyProxy {
                writes: pending_writes.clone(),
            };
            let config = Config {
                scrolling_history: MAX_SCROLLBACK_LINES,
                default_cursor_style: ansi::CursorStyle {
                    shape: ansi::CursorShape::Beam,
                    blinking: false,
                },
                vi_mode_cursor_style: Some(ansi::CursorStyle {
                    shape: ansi::CursorShape::Block,
                    blinking: false,
                }),
                osc52: Osc52::Disabled,
                ..Default::default()
            };
            Self {
                parser: ansi::Processor::new(),
                terminal: alacritty_terminal::term::Term::new(
                    config,
                    &TerminalSize {
                        columns: DEFAULT_COLUMNS,
                        rows: DEFAULT_ROWS,
                    },
                    event_proxy,
                ),
                pending_writes,
                primary_rows: PrimaryRows::default(),
            }
        }

        pub(crate) fn process(&mut self, bytes: &[u8]) {
            if bytes.is_empty() {
                return;
            }
            let previous = self.primary_rows.position(&self.terminal);
            self.parser.advance(&mut self.terminal, bytes);
            if let Some(previous) = previous {
                self.primary_rows.record_output(previous, &self.terminal);
            }
        }

        pub(crate) fn drain_pty_writes(&self) -> Vec<Vec<u8>> {
            std::mem::take(
                &mut *self
                    .pending_writes
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()),
            )
            .into_iter()
            .collect()
        }

        pub(crate) fn resize(&mut self, columns: u32, rows: u32) {
            let size = TerminalSize {
                columns: columns.max(2) as usize,
                rows: rows.max(1) as usize,
            };
            if size.columns == self.terminal.columns()
                && size.rows == self.terminal.screen_lines()
            {
                return;
            }
            let before = self.primary_rows.before_resize(&self.terminal);
            self.terminal.resize(size);
            self.primary_rows.after_resize(before, &self.terminal);
        }

        pub(crate) fn scroll(&mut self, lines: i32) {
            if lines != 0 {
                self.terminal.scroll_display(Scroll::Delta(lines));
            }
        }

        pub(crate) fn scroll_to(&mut self, offset: usize) {
            let current_offset = self.terminal.grid().display_offset();
            let delta = offset as i64 - current_offset as i64;
            if delta != 0 {
                self.terminal.scroll_display(Scroll::Delta(
                    delta.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
                ));
            }
        }

        pub(crate) fn frame_reusing(&mut self, previous: Option<&TerminalFrame>) -> TerminalFrame {
            let screen_lines = self.terminal.screen_lines();
            let history_size = self
                .terminal
                .grid()
                .total_lines()
                .saturating_sub(screen_lines);
            let display_offset = self.terminal.grid().display_offset();
            let renderable_cursor = {
                let renderable = self.terminal.renderable_content();
                (renderable.cursor.shape, renderable.cursor.point)
            };
            let damaged_lines = match self.terminal.damage() {
                TermDamage::Full => None,
                TermDamage::Partial(lines) => Some(lines.map(|line| line.line).collect::<Vec<_>>()),
            };
            let rebuild_all = previous.is_none_or(|frame| {
                frame.lines.len() != screen_lines
                    || frame.history_size != history_size
                    || frame.display_offset != display_offset
            }) || damaged_lines.is_none();
            let alternate_screen = self.terminal.mode().contains(TermMode::ALT_SCREEN);
            let (preceding_shell_prompt, wrapped_line_prefix) =
                if alternate_screen || history_size == display_offset {
                    (None, Arc::default())
                } else if let Some(previous) = previous.filter(|_| !rebuild_all) {
                    (
                        previous.preceding_shell_prompt.clone(),
                        previous.wrapped_line_prefix.clone(),
                    )
                } else {
                    self.preceding_text(history_size, display_offset)
                };
            let wrapped_line_suffix = if alternate_screen || display_offset == 0 {
                Arc::default()
            } else {
                self.following_text(screen_lines, display_offset)
            };
            let mut lines = if rebuild_all {
                vec![Arc::new(TerminalLine::default()); screen_lines]
            } else {
                previous
                    .map(|frame| frame.lines.as_ref().clone())
                    .unwrap_or_default()
            };
            let changed_lines = damaged_lines
                .as_deref()
                .filter(|_| !rebuild_all)
                .map_or_else(|| (0..screen_lines).collect::<Vec<_>>(), <[_]>::to_vec);

            for index in changed_lines {
                let Some(line) = self.line(index) else {
                    continue;
                };
                if lines
                    .get(index)
                    .is_some_and(|previous_line| previous_line.as_ref() == &line)
                {
                    continue;
                }
                if let Some(target) = lines.get_mut(index) {
                    *target = Arc::new(line);
                }
            }
            if !alternate_screen && !rebuild_all {
                for (index, line) in lines.iter_mut().enumerate() {
                    let row = index as i32 - display_offset as i32;
                    let (number, timestamp) = self.primary_rows.metadata(
                        history_size,
                        row,
                        line.wrapped || !line.spans.is_empty(),
                    );
                    if line.number != number || line.timestamp != timestamp {
                        let line = Arc::make_mut(line);
                        line.number = number;
                        line.timestamp = timestamp;
                    }
                }
            }
            if rebuild_all && !alternate_screen && tracing::enabled!(tracing::Level::DEBUG) {
                let wrapped_rows = lines.iter().filter(|line| line.wrapped).count();
                if wrapped_rows > 0 {
                    let first_number = lines.iter().find_map(|line| line.number);
                    let last_number = lines.iter().rev().find_map(|line| line.number);
                    let unstamped_content_rows = lines
                        .iter()
                        .filter(|line| !line.spans.is_empty() && line.timestamp.is_none())
                        .count();
                    tracing::debug!(
                        "SSH terminal frame row metadata: history_size={history_size}, display_offset={display_offset}, wrapped_rows={wrapped_rows}, first_number={first_number:?}, last_number={last_number:?}, unstamped_content_rows={unstamped_content_rows}"
                    );
                }
            }
            self.terminal.reset_damage();

            TerminalFrame {
                lines: Arc::new(lines),
                columns: self.terminal.columns(),
                first_row_number: if alternate_screen {
                    1
                } else {
                    self.primary_rows.number(history_size, -(display_offset as i32))
                },
                preceding_shell_prompt,
                wrapped_line_prefix,
                wrapped_line_suffix,
                alternate_screen,
                application_cursor: self.terminal.mode().contains(TermMode::APP_CURSOR),
                command_suggestions: None,
                cursor: terminal_cursor(
                    renderable_cursor.0,
                    renderable_cursor.1.line.0,
                    renderable_cursor.1.column.0,
                    self.terminal.mode().contains(TermMode::VI),
                    display_offset,
                    screen_lines,
                ),
                history_size,
                display_offset,
            }
        }

        fn preceding_text(
            &self,
            history_size: usize,
            display_offset: usize,
        ) -> (Option<Arc<str>>, Arc<str>) {
            let history_start = -(history_size as i32);
            let viewport_start = -(display_offset as i32);
            let mut start = viewport_start;
            while start > history_start && self.line_wraps(start - 1) {
                start -= 1;
            }

            let mut text = String::new();
            self.append_grid_text(start..viewport_start, &mut text);
            let prefix = Arc::from(text.as_str());

            let mut end = start;
            for row in (history_start..start).rev() {
                if row > history_start && self.line_wraps(row - 1) {
                    continue;
                }
                text.clear();
                self.append_grid_text(row..end, &mut text);
                if shell_prompt(text.trim_end()).is_some() {
                    return (Some(Arc::from(text.trim_end())), prefix);
                }
                end = row;
            }
            (None, prefix)
        }

        pub(super) fn append_grid_text(&self, rows: std::ops::Range<i32>, text: &mut String) {
            let grid = self.terminal.grid();
            for row in rows {
                self.append_grid_row_text(row, grid[Line(row)].line_length().0, text);
            }
        }

        pub(super) fn append_grid_row_text(&self, row: i32, columns: usize, text: &mut String) {
            for cell in (&self.terminal.grid()[Line(row)]).into_iter().take(columns) {
                if cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    continue;
                }
                text.push(cell.c);
                if let Some(zerowidth) = cell.zerowidth() {
                    text.extend(zerowidth);
                }
            }
        }

        fn following_text(&self, screen_lines: usize, display_offset: usize) -> Arc<str> {
            let start = screen_lines as i32 - display_offset as i32;
            let mut end = start;
            while end < screen_lines as i32 && self.line_wraps(end - 1) {
                end += 1;
            }
            let mut suffix = String::new();
            self.append_grid_text(start..end, &mut suffix);
            Arc::from(suffix)
        }

        pub(super) fn line_wraps(&self, row: i32) -> bool {
            let grid = self.terminal.grid();
            grid[Line(row)][Column(grid.columns() - 1)]
                .flags
                .contains(Flags::WRAPLINE)
        }

        pub(crate) fn read_text(&self, offset: usize, limit: usize) -> McpTerminalHistoryPage {
            let grid = self.terminal.grid();
            let total_lines = grid.total_lines();
            let offset = offset.min(total_lines);
            let end = total_lines.saturating_sub(offset);
            let start = end.saturating_sub(limit);
            let history_size = total_lines.saturating_sub(grid.screen_lines());
            let mut text = String::new();

            for index in start..end {
                let row = index as i32 - history_size as i32;
                let Some(line) = self.line_at_row(row) else {
                    continue;
                };
                for span in line.spans {
                    text.push_str(&span.text);
                }
                if !line.wrapped {
                    text.push('\n');
                }
            }

            McpTerminalHistoryPage {
                text,
                total_lines,
                offset,
                limit: end.saturating_sub(start),
                has_more: start > 0,
                mcp_snapshot_version: 0,
                changed: true,
            }
        }

        pub(crate) fn search_rows(&self) -> (bool, Vec<(u64, String, bool)>) {
            let grid = self.terminal.grid();
            let alternate = self.terminal.mode().contains(TermMode::ALT_SCREEN);
            let history = grid.history_size();
            let rows = (-(history as i32)..grid.screen_lines() as i32)
                .map(|row| {
                    let mut text = String::new();
                    self.append_grid_text(row..row + 1, &mut text);
                    let number = if alternate {
                        row as u64 + 1
                    } else {
                        self.primary_rows.number(history, row)
                    };
                    (number, text, self.line_wraps(row))
                })
                .collect();
            (alternate, rows)
        }

        fn line(&self, index: usize) -> Option<TerminalLine> {
            let grid = self.terminal.grid();
            if index >= grid.screen_lines() {
                return None;
            }
            let row = index as i32 - grid.display_offset() as i32;
            self.line_at_row(row)
        }

        fn line_at_row(&self, row: i32) -> Option<TerminalLine> {
            let grid = self.terminal.grid();
            let history_size = grid.total_lines().saturating_sub(grid.screen_lines());
            if row < -(history_size as i32) || row >= grid.screen_lines() as i32 {
                return None;
            }
            let colors = *self.terminal.renderable_content().colors;
            let wrapped = self.line_wraps(row);
            let mut spans = Vec::<TerminalSpan>::new();
            for column in 0..grid.columns() {
                let cell = &grid[Line(row)][Column(column)];
                if cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    continue;
                }
                let mut foreground = resolve_color(cell.fg, &colors, true, cell.flags);
                let mut background = resolve_color(cell.bg, &colors, false, cell.flags);
                if cell.flags.contains(Flags::INVERSE) {
                    std::mem::swap(&mut foreground, &mut background);
                }
                let style = TerminalStyle {
                    foreground,
                    background,
                    bold: cell.flags.contains(Flags::BOLD),
                    italic: cell.flags.contains(Flags::ITALIC),
                    underline: cell.flags.intersects(Flags::ALL_UNDERLINES),
                    hidden: cell.flags.contains(Flags::HIDDEN),
                };
                if let Some(span) = spans.last_mut().filter(|span| span.style == style) {
                    span.text.push(cell.c);
                    if let Some(zerowidth) = cell.zerowidth() {
                        span.text.extend(zerowidth);
                    }
                } else {
                    let mut text = String::with_capacity(4);
                    text.push(cell.c);
                    if let Some(zerowidth) = cell.zerowidth() {
                        text.extend(zerowidth);
                    }
                    spans.push(TerminalSpan { text, style });
                }
            }
            if !wrapped {
                trim_default_trailing_spaces(&mut spans);
            }
            let (number, timestamp) = if self.terminal.mode().contains(TermMode::ALT_SCREEN) {
                (None, None)
            } else {
                self.primary_rows
                    .metadata(history_size, row, wrapped || !spans.is_empty())
            };
            Some(TerminalLine {
                number,
                timestamp,
                spans,
                wrapped,
            })
        }

    }

    fn terminal_cursor(
        shape: ansi::CursorShape,
        line: i32,
        column: usize,
        vi_mode: bool,
        display_offset: usize,
        screen_lines: usize,
    ) -> Option<TerminalCursor> {
        if shape == ansi::CursorShape::Hidden || (!vi_mode && display_offset != 0) {
            return None;
        }
        let row = usize::try_from(line.saturating_add(display_offset as i32)).ok()?;
        if row >= screen_lines {
            return None;
        }
        Some(TerminalCursor {
            row,
            column,
            shape: match shape {
                ansi::CursorShape::Block => TerminalCursorShape::Block,
                ansi::CursorShape::Underline => TerminalCursorShape::Underline,
                ansi::CursorShape::Beam => TerminalCursorShape::Beam,
                ansi::CursorShape::HollowBlock => TerminalCursorShape::HollowBlock,
                ansi::CursorShape::Hidden => return None,
            },
        })
    }

    fn trim_default_trailing_spaces(spans: &mut Vec<TerminalSpan>) {
        while let Some(last) = spans.last_mut() {
            if last.style.background != TerminalColor::DefaultBackground {
                break;
            }
            let trimmed_length = last.text.trim_end_matches(' ').len();
            last.text.truncate(trimmed_length);
            if last.text.is_empty() {
                spans.pop();
            } else {
                break;
            }
        }
    }
}

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use alacritty_terminal::{
    event::{Event, EventListener},
    grid::Dimensions,
    term::Term,
    vte::ansi,
};
const DEFAULT_COLUMNS: usize = 120;
const DEFAULT_ROWS: usize = 36;
const MAX_SCROLLBACK_LINES: usize = 5_000;

#[derive(Clone, Copy)]
struct TerminalSize {
    columns: usize,
    rows: usize,
}

impl Dimensions for TerminalSize {
    fn total_lines(&self) -> usize {
        self.rows
    }

    fn screen_lines(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.columns
    }
}

#[derive(Clone, Default)]
struct TerminalPtyProxy {
    writes: Arc<Mutex<VecDeque<Vec<u8>>>>,
}

impl EventListener for TerminalPtyProxy {
    fn send_event(&self, event: Event) {
        if let Event::PtyWrite(text) = event {
            self.writes
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push_back(text.into_bytes());
        }
    }
}

pub(crate) struct TerminalBuffer {
    parser: ansi::Processor,
    terminal: Term<TerminalPtyProxy>,
    pending_writes: Arc<Mutex<VecDeque<Vec<u8>>>>,
    primary_rows: rows::PrimaryRows,
}
