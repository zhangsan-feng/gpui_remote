use std::sync::Arc;

pub(crate) const DEFAULT_TERMINAL_FONT_SIZE: u8 = 14;
pub(crate) const MIN_TERMINAL_FONT_SIZE: u8 = 9;
pub(crate) const MAX_TERMINAL_FONT_SIZE: u8 = 26;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TerminalRgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalColor {
    DefaultForeground,
    DimForeground,
    DefaultBackground,
    Ansi { index: u8, dimmed: bool },
    Rgb(TerminalRgb),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalStyle {
    pub foreground: TerminalColor,
    pub background: TerminalColor,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalSpan {
    pub text: String,
    pub style: TerminalStyle,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TerminalLine {
    pub number: Option<u64>,
    pub timestamp: Option<Arc<str>>,
    pub spans: Vec<TerminalSpan>,
    pub wrapped: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TerminalFrame {
    pub lines: Arc<Vec<Arc<TerminalLine>>>,
    pub(crate) preceding_shell_prompt: Option<Arc<str>>,
    pub(crate) wrapped_line_prefix: Arc<str>,
    pub(crate) wrapped_line_suffix: Arc<str>,
    pub alternate_screen: bool,
    pub application_cursor: bool,
    pub cursor: Option<TerminalCursor>,
    pub history_size: usize,
    pub display_offset: usize,
}

pub(crate) fn shell_prompt(text: &str) -> Option<(usize, usize)> {
    let (user, rest) = text.split_once('@')?;
    let (host, path_and_command) = rest.split_once(':')?;
    let identifier = |value: &str| {
        !value.is_empty()
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
    };
    if !identifier(user) || !identifier(host) || !path_and_command.starts_with(['/', '~', '.']) {
        return None;
    }
    let (marker, _) = path_and_command
        .char_indices()
        .find(|&(index, character)| {
            matches!(character, '$' | '#' | '%')
                && path_and_command[index + 1..]
                    .chars()
                    .next()
                    .is_none_or(char::is_whitespace)
        })?;
    let host_end = user.len() + 1 + host.len();
    Some((host_end, host_end + 1 + marker + 1))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalCursorShape {
    Block,
    Underline,
    Beam,
    HollowBlock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalCursor {
    pub row: usize,
    pub column: usize,
    pub shape: TerminalCursorShape,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalStatus {
    Connecting,
    Connected,
    Disconnected,
    Failed,
}

#[derive(Clone, Debug)]
pub struct TerminalData {
    pub frame: Arc<TerminalFrame>,
    pub status: TerminalStatus,
    pub message: Option<String>,
}

#[derive(Clone, Debug)]
pub struct McpTerminalHistoryPage {
    pub text: String,
    pub total_lines: usize,
    pub offset: usize,
    pub limit: usize,
    pub has_more: bool,
    pub mcp_snapshot_version: u64,
    pub changed: bool,
}

pub enum TerminalSessionCommand {
    Input(Vec<u8>),
    Resize { columns: u32, rows: u32 },
    Scroll { lines: i32 },
    ScrollTo { offset: usize },
    Disconnect,
}
