use std::collections::HashMap;

use gpui_kit::*;

use crate::{
    application::{APPLICATION, run_application},
    data_context::SftpEntrySummary,
};

use super::super::{SftpView, ui::PathTarget};

#[derive(Default)]
pub(in crate::gui::main_window::content_area::sftp) struct DirectoryTree {
    branches: HashMap<String, Branch>,
    sequence: u64,
}

enum Branch {
    Loading(u64),
    Ready(Vec<SftpEntrySummary>),
    Failed(String),
}

#[derive(Clone)]
pub(in crate::gui::main_window::content_area::sftp) enum TreeRow {
    Entry {
        entry: SftpEntrySummary,
        depth: usize,
        expanded: bool,
    },
    Status {
        depth: usize,
        message: String,
        failed: bool,
    },
}

impl DirectoryTree {
    pub(in crate::gui::main_window::content_area::sftp) fn clear(&mut self) {
        self.branches.clear();
    }

    fn collapse(&mut self, path: &str) {
        let mut pending = vec![path.to_owned()];
        while let Some(path) = pending.pop() {
            if let Some(Branch::Ready(entries)) = self.branches.remove(&path) {
                pending.extend(
                    entries
                        .into_iter()
                        .filter(|entry| entry.is_directory)
                        .map(|entry| entry.path),
                );
            }
        }
    }

    pub(in crate::gui::main_window::content_area::sftp) fn rows(
        &self,
        entries: &[SftpEntrySummary],
    ) -> Vec<TreeRow> {
        let mut pending: Vec<_> = entries.iter().rev().map(|entry| (entry, 0)).collect();
        let mut rows = Vec::new();
        while let Some((entry, depth)) = pending.pop() {
            let branch = entry
                .is_directory
                .then(|| self.branches.get(&entry.path))
                .flatten();
            rows.push(TreeRow::Entry {
                entry: entry.clone(),
                depth,
                expanded: branch.is_some(),
            });
            match branch {
                Some(Branch::Ready(entries)) if !entries.is_empty() => {
                    pending.extend(entries.iter().rev().map(|entry| (entry, depth + 1)));
                }
                Some(Branch::Ready(_)) => rows.push(TreeRow::Status {
                    depth: depth + 1,
                    message: "空文件夹".into(),
                    failed: false,
                }),
                Some(Branch::Loading(_)) => rows.push(TreeRow::Status {
                    depth: depth + 1,
                    message: "读取中…".into(),
                    failed: false,
                }),
                Some(Branch::Failed(message)) => rows.push(TreeRow::Status {
                    depth: depth + 1,
                    message: message.clone(),
                    failed: true,
                }),
                None => {}
            }
        }
        rows
    }
}

impl SftpView {
    pub(in crate::gui::main_window::content_area::sftp) fn directory_rows(
        &self,
        target: PathTarget,
        entries: &[SftpEntrySummary],
    ) -> Vec<TreeRow> {
        self.selected_workspace_id
            .as_deref()
            .and_then(|id| self.projections.get(id))
            .map_or_else(
                || DirectoryTree::default().rows(entries),
                |projection| {
                    match target {
                        PathTarget::Local => &projection.local_tree,
                        PathTarget::Remote => &projection.remote_tree,
                    }
                    .rows(entries)
                },
            )
    }

    pub(in crate::gui::main_window::content_area::sftp) fn toggle_tree_branch(
        &mut self,
        target: PathTarget,
        path: String,
        cx: &mut Context<Self>,
    ) {
        let Some(workspace_id) = self.selected_workspace_id.clone() else {
            return;
        };
        let Some(tree) = self.tree_for_workspace(&workspace_id, target) else {
            return;
        };
        if tree.branches.contains_key(&path) {
            tree.collapse(&path);
            match target {
                PathTarget::Local => self.local_selection.clear(),
                PathTarget::Remote => self.remote_selection.clear(),
            }
            cx.notify();
        } else {
            self.load_tree_branch(workspace_id, target, path, cx);
        }
    }

    pub(in crate::gui::main_window::content_area::sftp) fn refresh_tree_branches(
        &mut self,
        workspace_id: &str,
        target: PathTarget,
        parents: Option<&[String]>,
        cx: &mut Context<Self>,
    ) {
        let Some(tree) = self.tree_for_workspace(workspace_id, target) else {
            return;
        };
        let paths = tree
            .branches
            .keys()
            .filter(|path| parents.is_none_or(|parents| parents.contains(path)))
            .cloned()
            .collect::<Vec<_>>();
        for path in paths {
            self.load_tree_branch(workspace_id.to_owned(), target, path, cx);
        }
    }

    pub(in crate::gui::main_window::content_area::sftp) fn finish_rename(
        &mut self,
        workspace_id: &str,
        target: &super::super::RenameTarget,
        cx: &mut Context<Self>,
    ) {
        let (side, path, parent) = match target {
            super::super::RenameTarget::Local(path) => (
                PathTarget::Local,
                path.to_string_lossy().into_owned(),
                path.parent().map(|parent| parent.to_string_lossy().into_owned()),
            ),
            super::super::RenameTarget::Remote(path) => (
                PathTarget::Remote,
                path.clone(),
                Some(super::super::internal::parent_path(path)),
            ),
        };
        if let Some(tree) = self.tree_for_workspace(workspace_id, side) {
            tree.collapse(&path);
        }
        if let Some(parent) = parent {
            self.refresh_tree_branches(workspace_id, side, Some(&[parent]), cx);
        }
        if self.selected_workspace_id.as_deref() == Some(workspace_id) {
            match side {
                PathTarget::Local => self.local_selection.clear(),
                PathTarget::Remote => self.remote_selection.clear(),
            }
            self.refresh_from_context(cx);
        }
        cx.notify();
    }

    fn tree_for_workspace(&mut self, id: &str, target: PathTarget) -> Option<&mut DirectoryTree> {
        let projection = self.projections.get_mut(id)?;
        Some(match target {
            PathTarget::Local => &mut projection.local_tree,
            PathTarget::Remote => &mut projection.remote_tree,
        })
    }

    fn load_tree_branch(
        &mut self,
        workspace_id: String,
        target: PathTarget,
        path: String,
        cx: &mut Context<Self>,
    ) {
        let Some(tree) = self.tree_for_workspace(&workspace_id, target) else {
            return;
        };
        tree.sequence = tree.sequence.wrapping_add(1);
        let request = tree.sequence;
        tree.branches.insert(path.clone(), Branch::Loading(request));
        cx.notify();
        cx.spawn(async move |view, cx| {
            let read_path = path.clone();
            let read_workspace = workspace_id.clone();
            let result = run_application(async move {
                match target {
                    PathTarget::Local => APPLICATION.sftp.browse_local_entries(read_path).await,
                    PathTarget::Remote => APPLICATION.sftp.browse_remote_entries(&read_workspace, read_path).await,
                }
            }).await;
            let _ = view.update(cx, |view, cx| {
                let Some(tree) = view.tree_for_workspace(&workspace_id, target) else { return };
                if matches!(tree.branches.get(&path), Some(Branch::Loading(current)) if *current == request) {
                    let branch = match result {
                        Ok(directory) => Branch::Ready(directory.entries),
                        Err(error) => {
                            log::debug!("读取文件树目录失败: workspace_id={workspace_id}, path={path}, error={error}");
                            Branch::Failed(error)
                        }
                    };
                    tree.branches.insert(path, branch);
                    if view.selected_workspace_id.as_deref() == Some(workspace_id.as_str()) {
                        cx.notify();
                    }
                }
            });
        }).detach();
    }
}
