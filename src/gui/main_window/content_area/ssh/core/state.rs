use std::time::Instant;

use gpui_kit::*;

use super::super::*;

impl TerminalView {
    pub(in crate::gui::main_window::content_area::ssh) fn line_height(&self) -> f32 {
        f32::from(self.font_size) + TERMINAL_LINE_PADDING
    }

    pub(in crate::gui::main_window::content_area::ssh) fn zoom(increase: bool, cx: &mut App) {
        let current_size = TerminalAppearance::font_size(cx);
        let font_size = if increase {
            current_size.saturating_add(1)
        } else {
            current_size.saturating_sub(1)
        };
        TerminalAppearance::set_font_size(font_size, cx);
    }

    pub(in crate::gui::main_window::content_area::ssh) fn set_font_size(
        &mut self,
        font_size: u8,
        cx: &mut Context<Self>,
    ) {
        let font_size = font_size.clamp(MIN_TERMINAL_FONT_SIZE, MAX_TERMINAL_FONT_SIZE);
        if self.font_size != font_size {
            self.font_size = font_size;
            self.list_state.remeasure();
            cx.notify();
        }
    }

    pub(in crate::gui::main_window::content_area::ssh) fn sync_pty_size(
        &mut self,
        workspace_id: &str,
        viewport: Size<Pixels>,
        cell_width: Pixels,
        cx: &mut Context<Self>,
    ) {
        let columns = (f32::from(viewport.width) / f32::from(cell_width)).floor() as u32;
        let rows = (f32::from(viewport.height) / self.line_height()).floor() as u32;
        if columns < 2 || rows == 0 {
            return;
        }
        let pty_size = (workspace_id.to_owned(), columns, rows);
        if self.last_pty_size.as_ref() == Some(&pty_size) {
            return;
        }
        self.last_pty_size = Some(pty_size.clone());

        log::debug!(target: "gpui_remote::terminal_pty",
            "SSH terminal viewport resized: workspace_id={workspace_id}, viewport={viewport:?}, cell_width={cell_width:?}, font_size={}, columns={columns}, rows={rows}", self.font_size);
        let application = crate::application::APPLICATION.clone();
        cx.spawn(async move |this, cx| {
            let (workspace_id, columns, rows) = &pty_size;
            if let Err(error) = application.ssh.resize(workspace_id, *columns, *rows).await {
                log::debug!(target: "gpui_remote::terminal_pty",
                    "SSH PTY resize could not be queued: workspace_id={workspace_id}, error={error}");
                let _ = this.update(cx, |this, _| {
                    if this.last_pty_size.as_ref() == Some(&pty_size) {
                        this.last_pty_size = None;
                    }
                });
            }
        })
        .detach();
    }

    pub(in crate::gui::main_window::content_area::ssh) fn set_selected_workspace(
        &mut self,
        workspace_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.selected_workspace_id == workspace_id {
            return;
        }
        self.selected_workspace_id = workspace_id;
        self.focus_pending = self.selected_workspace_id.is_some();
        self.reset_active_view();
        cx.notify();
    }

    pub(in crate::gui::main_window::content_area::ssh) fn reset_active_view(&mut self) {
        self.listed_workspace_id = None;
        self.last_pty_size = None;
        self.observed_gui_snapshot_version = None;
        self.selection = None;
        self.selection_origin = None;
        self.selecting_text = false;
        self.search = None;
        self.command_menu = None;
    }

    pub(in crate::gui::main_window::content_area::ssh) fn notify_if_model_changed(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        let workspace_ids = self.models.keys().cloned().collect::<Vec<_>>();
        self.refresh_models(workspace_ids, cx);
    }

    pub(in crate::gui::main_window::content_area::ssh) fn refresh_session_from_context(
        &mut self,
        workspace_id: &str,
        cx: &mut Context<Self>,
    ) {
        self.refresh_models(vec![workspace_id.to_owned()], cx);
    }

    fn refresh_models(&mut self, workspace_ids: Vec<String>, cx: &mut Context<Self>) {
        let started = Instant::now();
        let context = &*crate::data_context::DATA_CONTEXT;
        let workspace_count = workspace_ids.len();
        let mut refreshed_count = 0usize;
        for workspace_id in workspace_ids {
            let Some(snapshot) = context.terminal_snapshot(&workspace_id) else {
                continue;
            };
            let gui_snapshot_version = snapshot.gui_snapshot_version;
            let Some(model) = self.models.get(&workspace_id) else {
                continue;
            };
            let previous_gui_snapshot_version = model.gui_snapshot_version();
            if previous_gui_snapshot_version != gui_snapshot_version {
                let mcp_snapshot_version = snapshot.mcp_snapshot_version;
                let previous_mcp_snapshot_version = model.mcp_snapshot_version();
                log::debug!(
                    "SSH GUI terminal projection refreshed: workspace_id={workspace_id}, from_gui_snapshot_version={previous_gui_snapshot_version}, to_gui_snapshot_version={gui_snapshot_version}, from_mcp_snapshot_version={previous_mcp_snapshot_version}, to_mcp_snapshot_version={mcp_snapshot_version}"
                );
                model.replace(
                    snapshot.data.as_ref().clone(),
                    mcp_snapshot_version,
                    gui_snapshot_version,
                );
                refreshed_count += 1;
            }
        }
        let current_gui_snapshot_version =
            self.selected_workspace_id
                .as_deref()
                .and_then(|workspace_id| {
                    self.model(workspace_id)
                        .map(|model| (workspace_id.to_owned(), model.gui_snapshot_version()))
                });
        let previous_observed_gui_snapshot_version = self.observed_gui_snapshot_version.clone();
        let entity_notify_requested =
            current_gui_snapshot_version != previous_observed_gui_snapshot_version;
        if entity_notify_requested {
            self.observed_gui_snapshot_version = current_gui_snapshot_version;
            cx.notify();
        }
        if refreshed_count > 0 || entity_notify_requested {
            log::debug!(
                "SSH GUI terminal state sync completed: selected_workspace_id={}, snapshots_refreshed={refreshed_count}, observed_before={previous_observed_gui_snapshot_version:?}, observed_after={:?}, entity_notify_requested={entity_notify_requested}",
                self.selected_workspace_id.as_deref().unwrap_or("none"),
                self.observed_gui_snapshot_version
            );
        }
        let elapsed = started.elapsed();
        if elapsed.as_millis() >= 16 {
            log::warn!(
                "SSH GUI terminal projection refresh slow: workspaces={workspace_count}, snapshots_refreshed={refreshed_count}, selected_workspace_id={}, elapsed_ms={}",
                self.selected_workspace_id.as_deref().unwrap_or("none"),
                elapsed.as_millis(),
            );
        }
    }
}
