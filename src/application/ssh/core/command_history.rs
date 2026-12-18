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
}

#[derive(Clone, Default)]
pub(super) struct CommandHistoryCache {
    sessions: Arc<Mutex<HashMap<String, Vec<Arc<str>>>>>,
}

struct SubmittedCommand {
    draft: CommandDraft,
    sent_at: Instant,
    echoed: bool,
}

struct CommandDraft {
    row: u64,
    prompt: String,
    text: String,
    cursor: usize,
}

impl CommandHistory {
    pub(super) fn new(session_id: String, cache: CommandHistoryCache) -> Self {
        Self {
            session_id,
            cache,
            draft: None,
            submitted: None,
        }
    }

    pub(super) fn user_input(
        &mut self,
        model: &TerminalModel,
        input: Vec<u8>,
        completion: Option<&str>,
    ) -> Vec<u8> {
        self.observe_echo(model);
        if self
            .submitted
            .as_ref()
            .is_some_and(|submitted| submitted.echoed)
            && model.shell_line_editing()
        {
            // Input at a continuation or an interactive program's prompt is separate
            // from the previous single-line candidate.
            self.submitted = None;
        }
        if matches!(input.as_slice(), b"\r" | b"\n") {
            if let Some(draft) = self.draft.take()
                && !draft.text.trim().is_empty()
                && model.shell_line_editing()
                && model
                    .command_echo(None)
                    .is_some_and(|echo| echo.row == draft.row && echo.prompt == draft.prompt)
            {
                self.submitted = Some(SubmittedCommand {
                    draft,
                    sent_at: Instant::now(),
                    echoed: false,
                });
            }
            return input;
        }
        if self.submitted.is_some() {
            return input;
        }
        let input = if let Some(completion) = completion {
            let Some(prefix) = self.completion_prefix(model) else {
                return input;
            };
            let Some(suffix) = completion
                .strip_prefix(prefix)
                .filter(|suffix| !suffix.is_empty())
            else {
                return input;
            };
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
        if self.draft.is_none() && model.shell_line_editing() {
            self.draft = model.command_echo(None).and_then(|echo| {
                (echo.at_end && echo.command.is_empty()).then_some(CommandDraft {
                    row: echo.row,
                    prompt: echo.prompt,
                    text: String::new(),
                    cursor: 0,
                })
            });
        }
        if let Some(draft) = &mut self.draft
            && !draft.edit(&input)
        {
            self.draft = None;
        }
        input
    }

    pub(super) fn discard_input(&mut self) {
        self.draft = None;
        self.submitted = None;
    }

    pub(super) fn observe_echo(&mut self, model: &TerminalModel) {
        let Some(submitted) = self.submitted.as_mut() else {
            return;
        };
        if !submitted.echoed {
            if submitted.sent_at.elapsed() >= ECHO_TIMEOUT {
                self.submitted = None;
                return;
            }
            // Use the displayed text only to confirm the exact local input.
            let Some(echo) = model
                .command_echo(Some(submitted.draft.row))
                .filter(|echo| !echo.active)
            else {
                return;
            };
            if !submitted.draft.matches_echo(&echo) {
                self.submitted = None;
                return;
            }
            submitted.echoed = true;
        }
        if !model.shell_line_editing()
            || model
                .command_echo(None)
                .is_none_or(|prompt| prompt.row <= submitted.draft.row)
        {
            return;
        }
        self.record_submitted();
    }

    pub(super) fn finish(&mut self, model: &TerminalModel) {
        if !model.shell_line_editing()
            && self
                .submitted
                .as_ref()
                .is_some_and(|submitted| submitted.echoed)
        {
            self.record_submitted();
        }
    }

    fn record_submitted(&mut self) {
        let Some(submitted) = self.submitted.take() else {
            return;
        };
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
            .get(&self.session_id)?
            .iter()
            .filter(|command| command.as_ref() != prefix && command.starts_with(prefix))
            .cloned()
            .collect();
        (!commands.is_empty()).then(|| {
            Arc::new(TerminalCommandSuggestions {
                prefix: prefix.to_owned(),
                commands,
            })
        })
    }

    fn completion_prefix(&self, model: &TerminalModel) -> Option<&str> {
        let draft = self.draft.as_ref()?;
        if draft.text.trim().is_empty()
            || draft.cursor != draft.text.len()
            || !model.shell_line_editing()
        {
            return None;
        }
        let echo = model.command_echo(Some(draft.row))?;
        if !echo.at_end || !draft.matches_echo(&echo) {
            return None;
        }
        Some(&draft.text)
    }
}

impl CommandDraft {
    fn matches_echo(&self, echo: &TerminalCommandEcho) -> bool {
        echo.row == self.row
            && echo.prompt == self.prompt
            && echo.command == self.text.trim_matches(' ')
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
