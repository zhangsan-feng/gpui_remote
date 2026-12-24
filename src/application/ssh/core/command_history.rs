use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use crate::domain::terminal::{
    SSH_COMMAND_HISTORY_LIMIT, TerminalCommandEcho, TerminalCommandSuggestions,
};

use super::pty::TerminalModel;

const MAX_COMMAND_BYTES: usize = 16 * 1024;
const ECHO_TIMEOUT: Duration = Duration::from_secs(5);

pub(super) struct CommandHistory {
    session_id: String,
    cache: CommandHistoryCache,
    draft: Option<CommandDraft>,
    submitted: Option<SubmittedCommand>,
    ignore_until_boundary: bool,
}

#[derive(Clone, Default)]
pub(super) struct CommandHistoryCache {
    sessions: Arc<Mutex<HashMap<String, Vec<Arc<str>>>>>,
}

struct SubmittedCommand {
    draft: CommandDraft,
    sent_at: Instant,
}

struct CommandDraft {
    row: u64,
    preceding_text: String,
    text: String,
    cursor: usize,
    suggestions_suppressed: bool,
    awaiting_shell_edit: bool,
    shell_edit_observed: bool,
}

impl CommandHistory {
    pub(super) fn new(session_id: String, cache: CommandHistoryCache) -> Self {
        Self {
            session_id,
            cache,
            draft: None,
            submitted: None,
            ignore_until_boundary: false,
        }
    }

    pub(super) fn user_input(
        &mut self,
        model: &TerminalModel,
        input: Vec<u8>,
        completion: Option<&str>,
    ) -> Vec<u8> {
        self.observe_echo(model);
        // A pasted single command can include its Enter key in the same input
        // event. Track both parts without changing the bytes sent to the shell.
        if completion.is_none() {
            let line = input
                .strip_suffix(b"\r\n")
                .or_else(|| input.strip_suffix(b"\r"))
                .or_else(|| input.strip_suffix(b"\n"));
            if let Some(line) = line
                .filter(|line| !line.is_empty() && !line.contains(&b'\r') && !line.contains(&b'\n'))
            {
                self.user_input(model, line.to_vec(), None);
                self.user_input(model, vec![b'\r'], None);
                return input;
            }
        }
        if matches!(input.as_slice(), b"\x03" | b"\x04" | b"\x1c") {
            self.draft = None;
            self.ignore_until_boundary = false;
            return input;
        }
        if matches!(input.as_slice(), b"\r" | b"\n") {
            self.ignore_until_boundary = false;
            if let Some(draft) = self.draft.take()
                && (!draft.text.trim().is_empty() || draft.awaiting_shell_edit)
            {
                self.submitted = Some(SubmittedCommand {
                    draft,
                    sent_at: Instant::now(),
                });
                self.observe_echo(model);
            }
            return input;
        }
        if self.ignore_until_boundary {
            return input;
        }
        let input = if let Some(completion) = completion {
            let Some(prefix) = self.completion_prefix(model) else {
                return input;
            };
            let Some(suffix) = completion.strip_prefix(prefix) else {
                return input;
            };
            if suffix.is_empty() {
                return input;
            }
            let sessions = self
                .cache
                .sessions
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            if !sessions.get(&self.session_id).is_some_and(|commands| {
                commands
                    .iter()
                    .any(|command| command.as_ref() == completion)
            }) {
                return input;
            }
            suffix.as_bytes().to_vec()
        } else {
            input
        };
        if self.draft.is_none() {
            self.draft = model.command_echo(None).map(|echo| CommandDraft {
                row: echo.row,
                preceding_text: echo.text,
                text: String::new(),
                cursor: 0,
                suggestions_suppressed: false,
                awaiting_shell_edit: false,
                shell_edit_observed: false,
            });
        }
        if let Some(draft) = &mut self.draft {
            // Keep history suggestions hidden after Tab, even if the remote
            // shell redraws its completion list or echoes a longer prefix.
            draft.suggestions_suppressed = completion.is_some() || input.as_slice() == b"\t";
            if input.as_slice() == b"\t" {
                log::debug!("SSH command history: Tab forwarded to shell, suggestions suppressed");
            }
            if matches!(
                input.as_slice(),
                b"\t" | b"\x1b[A" | b"\x1bOA" | b"\x1b[B" | b"\x1bOB" | b"\x10" | b"\x0e" | b"\x17"
            ) {
                // The shell, not the local editor, decides the new command text.
                draft.awaiting_shell_edit = true;
                draft.shell_edit_observed = false;
            } else if !draft.awaiting_shell_edit || draft.shell_edit_observed {
                draft.awaiting_shell_edit = false;
                if !draft.edit(&input) {
                    log::debug!(
                        "SSH command history: unsupported edit, draft discarded until line boundary"
                    );
                    self.draft = None;
                    self.ignore_until_boundary = true;
                }
            }
        }
        input
    }

    pub(super) fn discard_input(&mut self) {
        self.draft = None;
        self.submitted = None;
        self.ignore_until_boundary = false;
    }

    pub(super) fn observe_echo(&mut self, model: &TerminalModel) {
        let Some(submitted) = self.submitted.as_ref() else {
            return;
        };
        if submitted.sent_at.elapsed() >= ECHO_TIMEOUT {
            log::debug!("SSH command history: echo timed out");
            self.submitted = None;
            return;
        }
        // Confirm the user's input while the echo is still visible, even before the
        // remote shell advances or redraws the line.
        let Some(echo) = model.command_echo(Some(submitted.draft.row)) else {
            return;
        };
        if submitted.draft.awaiting_shell_edit && !submitted.draft.shell_edit_observed {
            // Enter may arrive before a remote Tab/history response. Wait for the
            // submitted line, and use the shell's actual input instead of a stale local prefix.
            if !echo.active {
                if let Some(text) = submitted.draft.echoed_input(&echo).filter(|text| {
                    !text.trim().is_empty()
                        && text.len() <= MAX_COMMAND_BYTES
                        && !text.chars().any(char::is_control)
                }) {
                    let text = text.to_owned();
                    if let Some(submitted) = &mut self.submitted {
                        submitted.draft.text = text;
                    }
                    self.record_submitted();
                } else {
                    self.submitted = None;
                }
            }
            return;
        }
        if submitted.draft.echoed_input(&echo) == Some(submitted.draft.text.trim_end_matches(' ')) {
            self.record_submitted();
        } else if !echo.active {
            log::debug!("SSH command history: echo did not match");
            self.submitted = None;
        }
    }

    pub(super) fn observe_output(&mut self, model: &TerminalModel) {
        self.observe_echo(model);
        let Some(draft) = self
            .draft
            .as_mut()
            .filter(|draft| draft.awaiting_shell_edit)
        else {
            return;
        };
        // Completion listings can redraw the prompt on a different row.
        let Some(echo) = model.command_echo(None) else {
            return;
        };
        let Some(text) = echo.text.strip_prefix(&draft.preceding_text) else {
            return;
        };
        if !echo.active || text.len() > MAX_COMMAND_BYTES || text.chars().any(char::is_control) {
            return;
        }
        draft.row = echo.row;
        draft.text = text.to_owned();
        draft.cursor = draft.text.len();
        draft.shell_edit_observed = true;
        log::debug!("SSH command history: draft synchronized after shell edit");
    }

    fn record_submitted(&mut self) {
        let Some(submitted) = self.submitted.take() else {
            return;
        };
        log::debug!("SSH command history: command cached");
        let command = Arc::<str>::from(submitted.draft.text);
        let mut sessions = self
            .cache
            .sessions
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let commands = sessions.entry(self.session_id.clone()).or_default();
        commands.retain(|cached| cached != &command);
        commands.insert(0, command);
        commands.truncate(SSH_COMMAND_HISTORY_LIMIT);
    }

    pub(super) fn suggestions(
        &self,
        model: &TerminalModel,
    ) -> Option<Arc<TerminalCommandSuggestions>> {
        let prefix = self.completion_prefix(model)?;
        let sessions = self
            .cache
            .sessions
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let commands: Vec<_> = sessions
            .get(&self.session_id)
            .into_iter()
            .flatten()
            .filter(|command| command.len() > prefix.len() && command.starts_with(prefix))
            .cloned()
            .collect();
        log::debug!(
            "SSH command history: prefix_bytes={}, candidates={}",
            prefix.len(),
            commands.len()
        );
        (!commands.is_empty()).then(|| {
            Arc::new(TerminalCommandSuggestions {
                prefix: prefix.to_owned(),
                commands,
            })
        })
    }

    fn completion_prefix(&self, model: &TerminalModel) -> Option<&str> {
        let draft = self.draft.as_ref()?;
        if draft.suggestions_suppressed
            || (draft.awaiting_shell_edit && !draft.shell_edit_observed)
            || draft.text.trim().is_empty()
            || draft.cursor != draft.text.len()
        {
            return None;
        }
        let Some(echo) = model.command_echo(Some(draft.row)) else {
            log::debug!("SSH command history: prefix unavailable, echo row missing");
            return None;
        };
        let Some(echoed) = draft.echoed_input(&echo) else {
            log::debug!("SSH command history: prefix unavailable, prompt changed");
            return None;
        };
        // The visible echo can be a few key presses behind the local prefix.
        if !echo.active || echoed.is_empty() || !draft.text.starts_with(echoed) {
            log::debug!(
                "SSH command history: prefix waiting for echo, active={}, local_bytes={}, echo_bytes={}",
                echo.active,
                draft.text.len(),
                echoed.len()
            );
            return None;
        }
        Some(&draft.text)
    }
}

impl CommandDraft {
    fn echoed_input<'a>(&self, echo: &'a TerminalCommandEcho) -> Option<&'a str> {
        echo.text
            .strip_prefix(self.preceding_text.as_str())
            .map(|text| text.trim_end_matches(' '))
    }

    fn edit(&mut self, bytes: &[u8]) -> bool {
        let previous = self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map(|(index, _)| index);
        let next = self.text[self.cursor..]
            .chars()
            .next()
            .map(|ch| self.cursor + ch.len_utf8());
        match bytes {
            b"\x7f" | b"\x08" => {
                if let Some(previous) = previous {
                    self.text.replace_range(previous..self.cursor, "");
                    self.cursor = previous;
                }
            }
            b"\x1b[D" | b"\x1bOD" | b"\x02" => self.cursor = previous.unwrap_or(self.cursor),
            b"\x1b[C" | b"\x1bOC" | b"\x06" => self.cursor = next.unwrap_or(self.cursor),
            b"\x1b[H" | b"\x1bOH" | b"\x01" => self.cursor = 0,
            b"\x1b[F" | b"\x1bOF" | b"\x05" => self.cursor = self.text.len(),
            b"\x1b[3~" => {
                if let Some(next) = next {
                    self.text.replace_range(self.cursor..next, "");
                }
            }
            b"\x15" => {
                self.text.drain(..self.cursor);
                self.cursor = 0;
            }
            b"\x0b" => self.text.truncate(self.cursor),
            _ => {
                let Ok(text) = std::str::from_utf8(bytes) else {
                    return false;
                };
                if self.text.len() + text.len() > MAX_COMMAND_BYTES
                    || text.chars().any(char::is_control)
                {
                    return false;
                }
                self.text.insert_str(self.cursor, text);
                self.cursor += text.len();
            }
        }
        true
    }
}
