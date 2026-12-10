mod core;
mod ui;

use std::collections::{HashMap, HashSet};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;

use crate::application::sftp::{BrowseDirectory, BrowseDirectoryEntry};

use super::super::SftpView;
use super::path_dialog_title_bar::PathDialogTitleBar;

#[derive(Clone, Copy)]
pub enum PathTarget {
    Local,
    Remote,
}

struct PathInputDialog {
    parent: WeakEntity<SftpView>,
    workspace_id: String,
    target: PathTarget,
    selected_path: String,
    input: Entity<InputState>,
    title_bar: Entity<PathDialogTitleBar>,
    root: TreeRoot,
    expanded: HashSet<String>,
    directories: HashMap<String, LoadState<BrowseDirectory>>,
    tree_generation: u64,
    scroll: UniformListScrollHandle,
    error: Option<String>,
}

enum TreeRoot {
    Directory(BrowseDirectoryEntry),
    #[cfg(windows)]
    Drives(LoadState<Vec<BrowseDirectoryEntry>>),
}

enum LoadState<T> {
    Loading,
    Ready(T),
    Failed(String),
}

impl PathInputDialog {
    fn new(
        parent: WeakEntity<SftpView>,
        workspace_id: String,
        target: PathTarget,
        path: String,
        title: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input_path = target.format_path(&path);
        let input = cx.new(|cx| InputState::new(window, cx).default_value(input_path.clone()));
        let title_bar = cx.new(|cx| PathDialogTitleBar::new(title, window, cx));
        cx.subscribe_in(&input, window, |dialog, _, event, _, cx| match event {
            InputEvent::Change => {
                dialog.error = None;
                cx.notify();
            }
            InputEvent::PressEnter { .. } => dialog.browse_input(cx),
            _ => {}
        })
        .detach();
        input.update(cx, |input, cx| {
            input.select_all(window, cx);
            input.focus(window, cx);
        });
        let mut dialog = Self {
            parent,
            workspace_id,
            target,
            selected_path: path.clone(),
            input,
            title_bar,
            root: TreeRoot::Directory(BrowseDirectoryEntry {
                name: input_path,
                path: path.clone(),
            }),
            expanded: HashSet::new(),
            directories: HashMap::new(),
            tree_generation: 0,
            scroll: UniformListScrollHandle::default(),
            error: None,
        };
        dialog.toggle_directory(path, cx);
        dialog
    }
}

impl SftpView {
    pub(super) fn open_path_dialog(
        &self,
        target: PathTarget,
        path: String,
        cx: &mut Context<Self>,
    ) {
        let Some(workspace_id) = self.selected_workspace_id.clone() else {
            return;
        };
        let window_size = size(px(620.), px(500.));
        let title = match target {
            PathTarget::Local => "打开本地路径",
            PathTarget::Remote => "打开远程路径",
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, window_size, cx)),
            window_min_size: Some(size(px(460.), px(340.))),
            titlebar: Some(TitlebarOptions {
                title: None,
                appears_transparent: true,
                traffic_light_position: None,
            }),
            kind: WindowKind::Dialog,
            is_resizable: true,
            is_minimizable: false,
            window_decorations: Some(WindowDecorations::Client),
            ..Default::default()
        };
        let parent = cx.weak_entity();
        cx.open_window(options, move |window, cx| {
            window.on_window_should_close(cx, |window, _| {
                window.remove_window();
                false
            });
            let dialog = cx.new(|cx| {
                PathInputDialog::new(parent, workspace_id, target, path, title, window, cx)
            });
            cx.new(|cx| gpui_kit::component::Root::new(dialog, window, cx))
        })
        .detach_and_log_err(cx);
    }
}
