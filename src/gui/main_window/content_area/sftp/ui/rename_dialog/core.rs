use gpui_kit::*;

use crate::application::{APPLICATION, run_application};

use super::{RenameDialog, RenameTarget};

impl RenameDialog {
    pub(super) fn can_submit(&self, cx: &App) -> bool {
        let name = self.input.read(cx).value();
        !self.busy && !name.trim().is_empty() && &*name != self.original_name.as_str()
    }

    pub(super) fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_submit(cx) {
            return;
        }
        self.busy = true;
        self.error = None;
        let name = self.input.read(cx).value().to_string();
        let workspace_id = self.workspace_id.clone();
        let target = self.target.clone();
        let request_workspace = workspace_id.clone();
        let request_target = target.clone();
        let parent = self.parent.clone();
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let result = run_application(async move {
                match request_target {
                    RenameTarget::Local(path) => {
                        APPLICATION
                            .sftp
                            .rename_local_path_checked(request_workspace, path, name)
                            .await
                    }
                    RenameTarget::Remote(path) => {
                        APPLICATION
                            .sftp
                            .rename_remote_path_checked(request_workspace, path, name)
                            .await
                    }
                }
            })
            .await;
            match result {
                Ok(()) => {
                    let _ = parent.update(cx, |view, cx| {
                        view.finish_rename(&workspace_id, &target, cx)
                    });
                    let _ = cx.update_window(handle, |_, window, _| window.remove_window());
                }
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        this.busy = false;
                        this.error = Some(error);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
        cx.notify();
    }
}
