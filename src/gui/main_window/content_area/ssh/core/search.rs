use std::{ops::Range, sync::Arc, time::Duration};

use gpui_kit::{
    component::input::{InputEvent, TextareaState},
    *,
};

use super::super::{
    FindTerminal, FindTerminalSelection, TerminalFrame, TerminalStatus, TerminalView,
};

pub(in crate::gui::main_window::content_area::ssh) struct TerminalSearch {
    pub(in crate::gui::main_window::content_area::ssh) input: Entity<TextareaState>,
    pub(in crate::gui::main_window::content_area::ssh) query: String,
    pub(in crate::gui::main_window::content_area::ssh) results: Arc<SearchResults>,
    pub(in crate::gui::main_window::content_area::ssh) active: usize,
    version: Option<(u64, usize, usize, bool)>,
    jump_on_update: bool,
    pub(in crate::gui::main_window::content_area::ssh) task: Option<Task<()>>,
    _input_subscription: Subscription,
}

#[derive(Default)]
pub(in crate::gui::main_window::content_area::ssh) struct SearchResults {
    pub(in crate::gui::main_window::content_area::ssh) alternate: bool,
    pub(in crate::gui::main_window::content_area::ssh) matches: Vec<Vec<SearchSegment>>,
}

pub(in crate::gui::main_window::content_area::ssh) struct SearchSegment {
    pub(in crate::gui::main_window::content_area::ssh) row: u64,
    pub(in crate::gui::main_window::content_area::ssh) bytes: Range<usize>,
}

impl TerminalView {
    pub(in crate::gui::main_window::content_area::ssh) fn find_terminal(
        &mut self,
        _: &FindTerminal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_search(None, window, cx);
        cx.stop_propagation();
    }

    pub(in crate::gui::main_window::content_area::ssh) fn find_terminal_selection(
        &mut self,
        _: &FindTerminalSelection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_search(self.search_selection(), window, cx);
        cx.stop_propagation();
    }

    fn open_search(
        &mut self,
        initial: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(model) = self
            .selected_workspace_id
            .as_deref()
            .and_then(|id| self.model(id))
        else {
            return;
        };
        if model.read().status == TerminalStatus::Failed {
            return;
        }
        self.focus_pending = false;
        let search = self.search.get_or_insert_with(|| {
            let input = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(1, 3)
                    .placeholder("搜索终端内容")
            });
            let subscription = cx.subscribe(&input, |this, input, event, cx| {
                if matches!(event, InputEvent::Change) {
                    this.set_search_query(input.read(cx).value().to_string(), cx);
                }
            });
            TerminalSearch {
                input,
                query: String::new(),
                results: Arc::default(),
                active: 0,
                version: None,
                jump_on_update: false,
                task: None,
                _input_subscription: subscription,
            }
        });
        let input = search.input.clone();
        if let Some(initial) = initial {
            input.update(cx, |input, cx| input.set_value(initial, window, cx));
            let value = input.read(cx).value().to_string();
            self.set_search_query(value, cx);
        }
        input.focus_handle(cx).focus(window, cx);
        input.update(cx, |input, cx| input.select_all(window, cx));
        cx.notify();
    }

    fn set_search_query(&mut self, query: String, cx: &mut Context<Self>) {
        let Some(search) = self.search.as_mut().filter(|search| search.query != query) else {
            return;
        };
        search.query = query;
        search.task = None;
        search.version = None;
        search.results = Arc::default();
        search.jump_on_update = true;
        cx.notify();
    }

    pub(in crate::gui::main_window::content_area::ssh) fn close_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search = None;
        self.focus.focus(window, cx);
        cx.notify();
        cx.stop_propagation();
    }

    pub(in crate::gui::main_window::content_area::ssh) fn refresh_search(
        &mut self,
        workspace_id: &str,
        content_version: u64,
        frame: &TerminalFrame,
        cx: &mut Context<Self>,
    ) {
        let version = (
            content_version,
            frame.columns,
            frame.lines.len(),
            frame.alternate_screen,
        );
        let Some(search) = self.search.as_mut().filter(|search| {
            !search.query.trim().is_empty()
                && search.task.is_none()
                && search.version != Some(version)
        }) else {
            return;
        };
        search.version = Some(version);
        let query = search.query.clone();
        let workspace_id = workspace_id.to_owned();
        search.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(90))
                .await;
            let result = tokio::spawn(async move {
                let Some((alternate, rows)) =
                    crate::data_context::DATA_CONTEXT.terminal_search_rows(&workspace_id)
                else {
                    return SearchResults::default();
                };
                find_matches(alternate, rows, &query)
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                let Some(search) = &mut this.search else {
                    return;
                };
                search.task = None;
                let results = match result {
                    Ok(results) => results,
                    Err(error) => {
                        log::debug!("SSH 终端搜索任务失败: {error}");
                        SearchResults::default()
                    }
                };
                let previous = search
                    .results
                    .matches
                    .get(search.active)
                    .and_then(|segments| segments.first());
                search.active = previous
                    .and_then(|previous| {
                        let index = results.matches.partition_point(|segments| {
                            let first = &segments[0];
                            (first.row, first.bytes.start) < (previous.row, previous.bytes.start)
                        });
                        Some(index.min(results.matches.len().checked_sub(1)?))
                    })
                    .unwrap_or_else(|| results.matches.len().saturating_sub(1));
                search.results = Arc::new(results);
                if std::mem::take(&mut search.jump_on_update) {
                    this.reveal_search_match(cx);
                }
                cx.notify();
            });
        }));
    }

    pub(in crate::gui::main_window::content_area::ssh) fn step_search(
        &mut self,
        previous: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(search) = self
            .search
            .as_mut()
            .filter(|search| !search.results.matches.is_empty())
        else {
            return;
        };
        let count = search.results.matches.len();
        search.active = if previous {
            (search.active + count - 1) % count
        } else {
            (search.active + 1) % count
        };
        self.reveal_search_match(cx);
        cx.notify();
    }

    fn reveal_search_match(&self, cx: &mut Context<Self>) {
        let Some(workspace_id) = self.selected_workspace_id.as_deref() else {
            return;
        };
        let Some(search) = &self.search else {
            return;
        };
        let Some(segments) = search.results.matches.get(search.active) else {
            return;
        };
        let Some(model) = self.model(workspace_id) else {
            return;
        };
        let terminal = model.read();
        let frame = &terminal.frame;
        if search.results.alternate || frame.alternate_screen {
            return;
        }
        let top = i128::from(frame.first_row_number);
        let row = i128::from(segments[0].row) - top;
        if row >= 0 && i128::from(segments.last().unwrap().row) - top < frame.lines.len() as i128 {
            return;
        }
        let offset = (frame.display_offset as i128 - row + (frame.lines.len() / 2) as i128)
            .clamp(0, frame.history_size as i128) as usize;
        let workspace_id = workspace_id.to_owned();
        cx.spawn(async move |_, _| {
            if let Err(error) = crate::application::APPLICATION
                .ssh
                .scroll_to(&workspace_id, offset)
                .await
            {
                log::debug!("定位 SSH 终端搜索结果失败: {error}");
            }
        })
        .detach();
    }
}

fn find_matches(alternate: bool, rows: Vec<(u64, String, bool)>, query: &str) -> SearchResults {
    let mut text = String::new();
    let positions: Vec<_> = rows
        .into_iter()
        .map(|(row, line, wrapped)| {
            let start = text.len();
            text.push_str(&line);
            let end = text.len();
            if !wrapped {
                text.push('\n');
            }
            (row, start..end)
        })
        .collect();
    text.make_ascii_lowercase();
    let query = query.to_ascii_lowercase();
    let matches = text
        .match_indices(&query)
        .filter_map(|(start, matched)| {
            let end = start + matched.len();
            let first = positions.partition_point(|(_, row)| row.end <= start);
            let segments: Vec<_> = positions[first..]
                .iter()
                .take_while(|(_, row)| row.start < end)
                .filter_map(|(row, bytes)| {
                    let from = bytes.start.max(start);
                    let to = bytes.end.min(end);
                    (from < to).then(|| SearchSegment {
                        row: *row,
                        bytes: from - bytes.start..to - bytes.start,
                    })
                })
                .collect();
            (!segments.is_empty()).then_some(segments)
        })
        .collect();
    SearchResults { alternate, matches }
}
