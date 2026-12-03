use std::ops::Range;

use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, IconName, Sizable,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::Input,
    scroll::{Scrollbar, ScrollbarMode},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{BrowseDirectoryEntry, LoadState, PathInputDialog, TreeRoot};

enum TreeRow<'a> {
    Directory {
        entry: &'a BrowseDirectoryEntry,
        depth: usize,
        expanded: bool,
    },
    Status {
        message: &'a str,
        depth: usize,
        failed: bool,
    },
}

impl PathInputDialog {
    fn tree_rows(&self) -> Vec<TreeRow<'_>> {
        let mut rows = Vec::new();
        match &self.root {
            TreeRoot::Directory(root) => self.push_directory(root, 0, &mut rows),
            #[cfg(windows)]
            TreeRoot::Drives(LoadState::Ready(drives)) => {
                for drive in drives {
                    self.push_directory(drive, 0, &mut rows);
                }
            }
            #[cfg(windows)]
            TreeRoot::Drives(LoadState::Loading) => rows.push(TreeRow::Status {
                message: "正在读取本地磁盘…",
                depth: 0,
                failed: false,
            }),
            #[cfg(windows)]
            TreeRoot::Drives(LoadState::Failed(error)) => rows.push(TreeRow::Status {
                message: error,
                depth: 0,
                failed: true,
            }),
        }
        rows
    }

    fn push_directory<'a>(
        &'a self,
        entry: &'a BrowseDirectoryEntry,
        depth: usize,
        rows: &mut Vec<TreeRow<'a>>,
    ) {
        let expanded = self.expanded.contains(&entry.path);
        rows.push(TreeRow::Directory {
            entry,
            depth,
            expanded,
        });
        if !expanded {
            return;
        }
        let (message, failed) = match self.directories.get(&entry.path) {
            Some(LoadState::Ready(directory)) if !directory.children.is_empty() => {
                for child in &directory.children {
                    self.push_directory(child, depth + 1, rows);
                }
                return;
            }
            Some(LoadState::Ready(_)) => ("没有子目录", false),
            Some(LoadState::Failed(error)) => (error.as_str(), true),
            _ => ("正在读取目录…", false),
        };
        rows.push(TreeRow::Status {
            message,
            depth: depth + 1,
            failed,
        });
    }

    fn directory_tree(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let list = uniform_list(
            "sftp-path-tree",
            self.tree_rows().len(),
            cx.processor(|dialog, visible: Range<usize>, _, cx| {
                let rows = dialog.tree_rows();
                let selected = dialog.input_path(cx);
                visible
                    .filter_map(|index| rows.get(index).map(|row| (index, row)))
                    .map(|(index, row)| match *row {
                        TreeRow::Directory {
                            entry,
                            depth,
                            expanded,
                        } => dialog.directory_row(index, entry, depth, expanded, &selected, cx),
                        TreeRow::Status {
                            message,
                            depth,
                            failed,
                        } => h_flex()
                            .h(px(32.))
                            .min_w_0()
                            .pl(tree_indent(depth))
                            .pr_2()
                            .text_xs()
                            .text_color(if failed {
                                cx.theme().colors.danger
                            } else {
                                cx.theme().colors.muted_foreground
                            })
                            .child(div().min_w_0().truncate().child(message.to_owned()))
                            .into_any_element(),
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();

        h_flex()
            .id("sftp-path-directory-tree")
            .role(Role::Tree)
            .aria_label("目录树")
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .child(div().h_full().flex_1().min_w_0().child(list))
            .child(
                div().h_full().w(px(14.)).flex_shrink_0().child(
                    Scrollbar::vertical(&self.scroll)
                        .mode(ScrollbarMode::Always)
                        .viewport_from_layout(),
                ),
            )
    }

    fn directory_row(
        &self,
        index: usize,
        entry: &BrowseDirectoryEntry,
        depth: usize,
        expanded: bool,
        selected: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors;
        let expand_path = entry.path.clone();
        let select_path = entry.path.clone();
        let selected = selected == entry.path;
        h_flex()
            .id(index)
            .role(Role::TreeItem)
            .aria_label(entry.name.clone())
            .aria_selected(selected)
            .aria_expanded(expanded)
            .h(px(32.))
            .min_w_0()
            .pl(tree_indent(depth))
            .pr_2()
            .gap_1()
            .hover(move |style| style.bg(colors.list_hover))
            .when(selected, |row| row.bg(colors.list_active))
            .child(
                Button::new(("sftp-tree-expand", index))
                    .ghost()
                    .small()
                    .icon(if expanded {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .tooltip(if expanded {
                        "折叠目录"
                    } else {
                        "展开目录"
                    })
                    .on_click(cx.listener(move |dialog, _, _, cx| {
                        dialog.toggle_directory(expand_path.clone(), cx);
                    })),
            )
            .child(
                h_flex()
                    .id("select-directory")
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .gap_2()
                    .cursor_pointer()
                    .child(
                        Icon::new(if expanded {
                            IconName::FolderOpen
                        } else {
                            IconName::Folder
                        })
                        .small(),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .child(entry.name.clone()),
                    )
                    .on_click(cx.listener(move |dialog, _, window, cx| {
                        dialog.select_directory(select_path.clone(), window, cx);
                    })),
            )
            .into_any_element()
    }
}

impl Render for PathInputDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let empty = self.input_path(cx).is_empty();
        let controls = h_flex().gap_2().child(
            Button::new("sftp-path-parent")
                .ghost()
                .small()
                .label("上一级")
                .disabled(self.browse_parent_path().is_none())
                .on_click(cx.listener(Self::browse_parent)),
        );
        #[cfg(windows)]
        let controls = controls.when(
            matches!(self.target, super::PathTarget::Local),
            |controls| {
                controls.child(
                    Button::new("sftp-path-drives")
                        .ghost()
                        .small()
                        .label("磁盘")
                        .on_click(cx.listener(Self::browse_drives)),
                )
            },
        );

        v_flex()
            .size_full()
            .bg(colors.background)
            .text_color(colors.foreground)
            .child(self.title_bar.clone())
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .gap_2()
                    .p_4()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(&self.input).small()),
                            )
                            .child(
                                Button::new("sftp-path-browse")
                                    .outline()
                                    .small()
                                    .label("浏览")
                                    .disabled(empty)
                                    .on_click(
                                        cx.listener(|dialog, _, _, cx| dialog.browse_input(cx)),
                                    ),
                            ),
                    )
                    .child(controls)
                    .child(self.directory_tree(cx))
                    .when_some(self.error.clone(), |body, error| {
                        body.child(div().text_sm().text_color(colors.danger).child(error))
                    })
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("sftp-path-cancel")
                                    .ghost()
                                    .small()
                                    .label("取消")
                                    .on_click(|_, window, _| window.remove_window()),
                            )
                            .child(
                                Button::new("sftp-path-confirm")
                                    .primary()
                                    .small()
                                    .label("确定")
                                    .disabled(empty)
                                    .on_click(cx.listener(Self::confirm)),
                            ),
                    ),
            )
    }
}

fn tree_indent(depth: usize) -> Pixels {
    px(8. + depth.min(12) as f32 * 16.)
}
