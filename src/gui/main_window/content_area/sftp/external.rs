use gpui_kit::*;

use crate::data_context::{DATA_CONTEXT, DataContext, DataSnapshot};

use super::SftpView;

impl SftpView {
    pub(super) fn refresh_session_from_context(
        &mut self,
        workspace_id: &str,
        cx: &mut Context<Self>,
    ) {
        if !self.projections.contains_key(workspace_id) {
            return;
        }
        self.refresh_workspace_from_context(&DATA_CONTEXT, workspace_id, cx);
        if self.selected_workspace_id.as_deref() == Some(workspace_id) {
            cx.notify();
        }
    }

    pub(super) fn refresh_from_context(&mut self, cx: &mut Context<Self>) {
        if let Some(workspace_id) = self.selected_workspace_id.clone() {
            self.refresh_session_from_context(&workspace_id, cx);
        }
    }

    fn refresh_workspace_from_context(
        &mut self,
        context: &DataContext,
        workspace_id: &str,
        cx: &mut Context<Self>,
    ) {
        let snapshot = match context.sftp_workspace_snapshot(workspace_id) {
            Some(snapshot) => snapshot,
            None => {
                log::debug!("SFTP GUI projection refresh skipped: workspace_id={workspace_id}");
                return;
            }
        };
        let is_selected = self.selected_workspace_id.as_deref() == Some(workspace_id);
        if is_selected {
            self.local = snapshot.local.clone();
            self.transfers = snapshot.transfers.clone();
        }
        let mut completed_remote_parents = Vec::new();
        let mut completed_local_parents = Vec::new();
        if let Some(projection) = self.projections.get_mut(workspace_id) {
            for transfer in &snapshot.transfers {
                if transfer.status != "已完成" {
                    continue;
                }
                let was_completed = projection
                    .snapshot
                    .transfers
                    .iter()
                    .find(|previous| previous.id == transfer.id)
                    .is_some_and(|previous| previous.status == "已完成");
                if was_completed {
                    continue;
                }
                if transfer.direction == "上传" {
                    let parent = super::internal::parent_path(&transfer.target);
                    if !completed_remote_parents.contains(&parent) {
                        completed_remote_parents.push(parent);
                    }
                } else if transfer.direction == "下载"
                    && let Some(parent) = std::path::Path::new(&transfer.target).parent()
                {
                    let parent = parent.to_string_lossy().into_owned();
                    if !completed_local_parents.contains(&parent) {
                        completed_local_parents.push(parent);
                    }
                }
            }
            if projection.snapshot.local.path != snapshot.local.path {
                projection.local_tree.clear();
            }
            if projection.snapshot.remote.path != snapshot.remote.path {
                projection.remote_tree.clear();
                if is_selected {
                    self.remote_selection.clear();
                    self.remote_context_entry = None;
                    self.remote_list_state.reset_with_uniform_height(0, px(38.));
                }
            }
            projection.snapshot = snapshot;
        }
        if !completed_remote_parents.is_empty() {
            self.refresh_tree_branches(
                workspace_id,
                super::ui::PathTarget::Remote,
                Some(&completed_remote_parents),
                cx,
            );
        }
        if !completed_local_parents.is_empty() {
            self.refresh_tree_branches(
                workspace_id,
                super::ui::PathTarget::Local,
                Some(&completed_local_parents),
                cx,
            );
        }
    }

    pub(in crate::gui::main_window::content_area) fn apply_snapshot(
        &mut self,
        snapshot: &DataSnapshot,
        cx: &mut Context<Self>,
    ) {
        let existing = self.projections.keys().cloned().collect::<Vec<_>>();
        for workspace_id in existing {
            if !snapshot.workspaces.iter().any(|workspace| {
                workspace.workspace_id == workspace_id && workspace.protocol.is_file_transfer()
            }) {
                self.close(&workspace_id);
            }
        }
        let context = &*DATA_CONTEXT;
        let mut refresh_workspaces = Vec::new();
        for workspace in snapshot
            .workspaces
            .iter()
            .filter(|workspace| workspace.protocol.is_file_transfer())
        {
            let is_new = !self.projections.contains_key(&workspace.workspace_id);
            if is_new {
                self.initialize_projection(workspace.workspace_id.clone(), workspace.clone());
            }
            let previous_revision = self
                .observed_sftp_revisions
                .insert(workspace.workspace_id.clone(), workspace.sftp_revision);
            if is_new || previous_revision != Some(workspace.sftp_revision) {
                refresh_workspaces.push(workspace.workspace_id.as_str());
            }
        }
        let selected = snapshot
            .selected_workspace_id
            .as_ref()
            .filter(|workspace_id| self.projections.contains_key(workspace_id.as_str()));
        let selection_changed = self.selected_workspace_id != selected.cloned();
        if selection_changed {
            if let Some(previous_workspace_id) = self.selected_workspace_id.as_deref() {
                self.local_restore_requests.remove(previous_workspace_id);
            }
            self.selected_workspace_id = selected.cloned();
            self.remote_selection.clear();
            self.remote_context_entry = None;
            self.local_context_path = None;
            self.remote_list_state.reset_with_uniform_height(0, px(38.));
            if let Some(workspace_id) = selected {
                self.restore_local_path(workspace_id, cx);
            }
        }
        let has_refresh = !refresh_workspaces.is_empty();
        for workspace_id in refresh_workspaces {
            self.refresh_workspace_from_context(context, workspace_id, cx);
        }
        if selection_changed || has_refresh {
            cx.notify();
        }
    }
}
