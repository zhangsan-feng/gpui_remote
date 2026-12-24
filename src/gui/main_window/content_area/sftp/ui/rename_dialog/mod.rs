mod core;
mod ui;

use gpui_kit::{
    component::{
        Root,
        input::{InputEvent, InputState},
    },
    *,
};

use super::super::{RenameEntry, RenameTarget, SftpView};
use crate::gui::component::window::window_center_options;

struct RenameDialog {
    parent: WeakEntity<SftpView>,
    workspace_id: String,
    target: RenameTarget,
    original_name: String,
    input: Entity<InputState>,
    busy: bool,
    error: Option<String>,
}

impl RenameDialog {
    fn new(
        parent: WeakEntity<SftpView>,
        workspace_id: String,
        target: RenameTarget,
        original_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(original_name.clone()));
        cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Change => {
                this.error = None;
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.submit(window, cx),
            _ => {}
        })
        .detach();
        input.update(cx, |input, cx| {
            input.select_all(window, cx);
            input.focus(window, cx);
        });
        Self {
            parent,
            workspace_id,
            target,
            original_name,
            input,
            busy: false,
            error: None,
        }
    }
}

impl Render for RenameDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_view(cx)
    }
}

impl SftpView {
    pub(in crate::gui::main_window::content_area::sftp) fn open_rename_dialog(
        &mut self,
        action: &RenameEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(workspace_id) = self.selected_workspace_id.clone() else {
            return;
        };
        let target = action.0.clone();
        let name = match &target {
            RenameTarget::Local(path) => path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned()),
            RenameTarget::Remote(path) => path.rsplit('/').next().map(str::to_owned),
        };
        let Some(name) = name.filter(|name| !name.is_empty()) else {
            return;
        };
        let mut options = window_center_options(
            window,
            size(px(450.), px(245.)),
            size(px(380.), px(220.)),
        );
        options.titlebar = Some(TitlebarOptions {
            title: Some(
                match &target {
                    RenameTarget::Local(_) => "重命名本地项目",
                    RenameTarget::Remote(_) => "重命名远程项目",
                }
                .into(),
            ),
            ..Default::default()
        });
        options.is_minimizable = false;
        let parent = cx.weak_entity();
        cx.open_window(options, move |window, cx| {
            let form =
                cx.new(|cx| RenameDialog::new(parent, workspace_id, target, name, window, cx));
            let dialog = form.downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                if dialog.upgrade().is_none_or(|dialog| !dialog.read(cx).busy) {
                    window.remove_window();
                }
                false
            });
            cx.new(|cx| Root::new(form, window, cx))
        })
        .detach_and_log_err(cx);
    }
}
