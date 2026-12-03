use std::path::Path;

use gpui_kit::*;

use crate::application::{APPLICATION, run_application};
use crate::gui::main_window::content_area::sftp::internal::parent_path;

use super::super::local::path_label;
use super::{BrowseDirectoryEntry, LoadState, PathInputDialog, PathTarget, TreeRoot};

impl PathTarget {
    pub(super) fn format_path(self, path: &str) -> String {
        match self {
            Self::Local => path_label(path),
            Self::Remote => path.to_owned(),
        }
    }
}

impl PathInputDialog {
    pub(super) fn input_path(&self, cx: &App) -> String {
        let value = self.input.read(cx).value();
        if value.as_ref() == self.target.format_path(&self.selected_path) {
            self.selected_path.clone()
        } else {
            value.trim().to_owned()
        }
    }

    pub(super) fn select_directory(
        &mut self,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.target.format_path(&path);
        self.selected_path = path;
        self.input
            .update(cx, |input, cx| input.set_value(text, window, cx));
        self.error = None;
        cx.notify();
    }

    pub(super) fn confirm(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.input_path(cx);
        if path.is_empty() {
            return;
        }
        let applied = self.parent.update(cx, |view, cx| {
            if view.selected_workspace_id.as_deref() != Some(self.workspace_id.as_str()) {
                return false;
            }
            match self.target {
                PathTarget::Local => view.save_local_directory_from_dialog(path.into(), cx),
                PathTarget::Remote => view.save_remote_directory_from_dialog(path, cx),
            }
            true
        });
        if let Ok(true) = applied {
            window.remove_window();
        } else {
            self.error = Some("当前会话已切换或关闭，请重新打开路径选择器。".to_owned());
            cx.notify();
        }
    }

    pub(super) fn browse_input(&mut self, cx: &mut Context<Self>) {
        let path = self.input_path(cx);
        if !path.is_empty() {
            self.browse_root(path, cx);
        }
    }

    pub(super) fn browse_parent_path(&self) -> Option<String> {
        let root = match &self.root {
            TreeRoot::Directory(root) => root,
            #[cfg(windows)]
            TreeRoot::Drives(_) => return None,
        };
        let path = match self.directories.get(&root.path) {
            Some(LoadState::Ready(directory)) => &directory.path,
            _ => &root.path,
        };
        match self.target {
            PathTarget::Local => Path::new(path)
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(|parent| parent.to_string_lossy().into_owned()),
            PathTarget::Remote => {
                let parent = parent_path(path);
                (parent != *path).then_some(parent)
            }
        }
    }

    pub(super) fn browse_parent(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(path) = self.browse_parent_path() {
            self.select_directory(path.clone(), window, cx);
            self.browse_root(path, cx);
        }
    }

    fn reset_tree(&mut self, root: TreeRoot) {
        self.root = root;
        self.tree_generation += 1;
        self.expanded.clear();
        self.directories.clear();
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    fn browse_root(&mut self, path: String, cx: &mut Context<Self>) {
        self.reset_tree(TreeRoot::Directory(BrowseDirectoryEntry {
            name: self.target.format_path(&path),
            path: path.clone(),
        }));
        self.toggle_directory(path, cx);
    }

    pub(super) fn toggle_directory(&mut self, path: String, cx: &mut Context<Self>) {
        if self.expanded.remove(&path) {
            cx.notify();
            return;
        }
        self.expanded.insert(path.clone());
        cx.notify();
        if matches!(
            self.directories.get(&path),
            Some(LoadState::Ready(_) | LoadState::Loading)
        ) {
            return;
        }

        self.directories.insert(path.clone(), LoadState::Loading);
        let generation = self.tree_generation;
        let workspace_id = self.workspace_id.clone();
        let target = self.target;
        cx.spawn(async move |dialog, cx| {
            let requested_path = path.clone();
            let result = run_application(async move {
                match target {
                    PathTarget::Local => APPLICATION.sftp.browse_local_path(requested_path).await,
                    PathTarget::Remote => {
                        APPLICATION
                            .sftp
                            .browse_remote_path(&workspace_id, requested_path)
                            .await
                    }
                }
            })
            .await;
            let _ = dialog.update(cx, |this, cx| {
                if this.tree_generation == generation {
                    let state = match result {
                        Ok(directory) => LoadState::Ready(directory),
                        Err(error) => LoadState::Failed(error),
                    };
                    this.directories.insert(path, state);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    #[cfg(windows)]
    pub(super) fn browse_drives(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.reset_tree(TreeRoot::Drives(LoadState::Loading));
        let generation = self.tree_generation;
        cx.notify();
        cx.spawn(async move |dialog, cx| {
            let result = run_application(APPLICATION.sftp.browse_local_drives()).await;
            let _ = dialog.update(cx, |this, cx| {
                if this.tree_generation == generation {
                    let state = match result {
                        Ok(paths) => LoadState::Ready(
                            paths
                                .into_iter()
                                .map(|path| BrowseDirectoryEntry {
                                    name: path.clone(),
                                    path,
                                })
                                .collect(),
                        ),
                        Err(error) => LoadState::Failed(error),
                    };
                    this.root = TreeRoot::Drives(state);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
