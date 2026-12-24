use super::super::core::TreeRow;
use super::super::{
    DeleteLocalEntry, DragPreviewRemoteToLocalItem, RenameEntry, RenameTarget, SetUploadIgnored, SftpView,
    StopWatchingLocalPath, UploadLocalEntry, WatchLocalPath,
};
use super::{PathTarget, sync_tree_list};
use std::path::PathBuf;

use gpui_kit::component::{
    ActiveTheme, Disableable, IconName, Sizable,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::ContextMenuExt,
    scroll::{Scrollbar, ScrollbarAxis, ScrollbarMode},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::data_context::{SftpDirectorySummary, SftpEntrySummary};

pub(super) fn path_label(path: &str) -> String {
    #[cfg(windows)]
    {
        use std::path::{Component, Path, Prefix};

        if let Some(Component::Prefix(prefix)) = Path::new(path).components().next() {
            match prefix.kind() {
                Prefix::VerbatimDisk(_) => return path[4..].to_owned(),
                Prefix::VerbatimUNC(..) => return format!(r"\\{}", &path[8..]),
                _ => {}
            }
        }
    }
    path.to_owned()
}

impl SftpView {
    pub(super) fn local_panel(
        &self,
        snapshot: SftpDirectorySummary,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme();
        let menu_view = cx.entity();
        let workspace_id = self.selected_workspace_id.clone();
        let ignore_rules = workspace_id
            .as_deref()
            .and_then(|id| self.projections.get(id))
            .map(|projection| projection.snapshot.ignore_rules.clone())
            .unwrap_or_default();
        let rows = self.directory_rows(PathTarget::Local, &snapshot.entries);
        let selected_paths = rows
            .iter()
            .filter_map(|row| match row {
                TreeRow::Entry { entry, .. } => {
                    let path = PathBuf::from(&entry.path);
                    self.local_selection.contains(&path).then_some(path)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        sync_tree_list(&self.local_list_state, rows.len());
        let content = if snapshot.entries.is_empty() && !snapshot.loading {
            self.empty_directory("桌面目录为空", cx).into_any_element()
        } else {
            let selection = self.local_selection.clone();
            let selected_paths = selected_paths.clone();
            let watched_paths = self.local_watched_paths();
            let view = cx.weak_entity();
            let row_ignore_rules = ignore_rules.clone();
            list(
                self.local_list_state.clone(),
                move |index, _, cx| match rows.get(index).cloned() {
                    Some(TreeRow::Entry {
                        entry,
                        depth,
                        expanded,
                    }) => {
                        let path = PathBuf::from(&entry.path);
                        let selected = selection.contains(&path);
                        let watched = watched_paths.contains(&path);
                        let ignored = row_ignore_rules.ignores_upload(&path);
                        Self::local_row(
                            entry,
                            depth,
                            expanded,
                            view.clone(),
                            selected,
                            watched,
                            ignored,
                            selected_paths.clone(),
                            cx,
                        )
                    }
                    Some(TreeRow::Status {
                        depth,
                        message,
                        failed,
                    }) => Self::tree_status(depth, message, failed, cx),
                    None => div().into_any_element(),
                },
            )
            .size_full()
            .into_any_element()
        };
        v_flex()
            .id("sftp-local-panel")
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(
                h_flex()
                    .h(px(44.))
                    .flex_shrink_0()
                    .px_3()
                    .gap_2()
                    .border_b_1()
                    .border_color(colors.border)
                    .bg(cx.theme().group_box)
                    .child(
                        Button::new("sftp-local-back")
                            .ghost()
                            .small()
                            .icon(IconName::ArrowLeft)
                            .disabled(snapshot.loading || !self.can_go_local_back())
                            .on_click(cx.listener(Self::go_local_back)),
                    )
                    .child(
                        Button::new("sftp-local-parent")
                            .outline()
                            .small()
                            .label("上级")
                            .on_click(cx.listener(Self::go_local_parent)),
                    )
                    .child(
                        Button::new("sftp-local-refresh")
                            .ghost()
                            .small()
                            .label("刷新")
                            .on_click(cx.listener(Self::refresh_local)),
                    )
                    .child(self.path_bar(snapshot.path.clone(), PathTarget::Local, cx))
                    .when(snapshot.loading, |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child("读取中…"),
                        )
                    }),
            )
            .when_some(snapshot.error, |this, error| {
                this.child(self.error_bar(error, cx))
            })
            .child(self.file_header(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .child(content),
                    )
                    .child(
                        div().h_full().w(px(16.)).flex_shrink_0().child(
                            Scrollbar::vertical(&self.local_list_state)
                                .mode(ScrollbarMode::Always)
                                .axis(ScrollbarAxis::Vertical)
                                .viewport_from_layout(),
                        ),
                    ),
            )
            .drag_over::<DragPreviewRemoteToLocalItem>({
                let panel_highlight = colors.primary.opacity(0.06);
                move |style, _, _, _| style.bg(panel_highlight)
            })
            .on_drop(
                cx.listener(|this, dragged: &DragPreviewRemoteToLocalItem, _, cx| {
                    for item in &dragged.items {
                        this.download_file(
                            item.path.clone(),
                            item.name.clone(),
                            item.size,
                            item.is_directory,
                            cx,
                        );
                    }
                }),
            )
            .context_menu(move |menu, _, menu_cx| {
                let Some(path) = menu_view.read(menu_cx).local_context_path.clone() else {
                    return menu;
                };
                let _ = menu_view.update(menu_cx, |this, _| {
                    this.local_context_path = None;
                });
                let paths = {
                    let view = menu_view.read(menu_cx);
                    if view.local_selection.contains(&path) && selected_paths.contains(&path) {
                        selected_paths.clone()
                    } else {
                        vec![path.clone()]
                    }
                };
                let is_watching = menu_view
                    .read(menu_cx)
                    .selected_workspace_id
                    .as_deref()
                    .is_some_and(|workspace_id| {
                        menu_view
                            .read(menu_cx)
                            .is_local_path_watched(workspace_id, &path)
                    });
                let mut menu = menu.menu("上传", Box::new(UploadLocalEntry(paths.clone())));
                if let Some(workspace_id) = &workspace_id {
                    let ignored = !paths.iter().all(|path| ignore_rules.uploads.contains(path));
                    menu = menu.menu(
                        if ignored {
                            "上传时忽略"
                        } else {
                            "取消上传忽略"
                        },
                        Box::new(SetUploadIgnored {
                            workspace_id: workspace_id.clone(),
                            paths: paths.clone(),
                            ignored,
                        }),
                    );
                }
                if paths.len() == 1 {
                    menu = menu.menu("重命名", Box::new(RenameEntry(RenameTarget::Local(path.clone()))));
                }
                let menu = menu.menu("删除", Box::new(DeleteLocalEntry(paths)));
                if is_watching {
                    menu.menu("停止监听", Box::new(StopWatchingLocalPath(path)))
                } else {
                    menu.menu("监听目录", Box::new(WatchLocalPath(path)))
                }
            })
    }

    fn local_row(
        entry: SftpEntrySummary,
        depth: usize,
        expanded: bool,
        view: WeakEntity<SftpView>,
        selected: bool,
        watched: bool,
        ignored: bool,
        selected_paths: Vec<PathBuf>,
        cx: &mut App,
    ) -> AnyElement {
        let colors = cx.theme();
        let ui_colors = cx.theme().colors;
        let watched_background = Self::watched_row_background(cx);
        let path = PathBuf::from(&entry.path);
        let is_directory = entry.is_directory;
        let drag_paths = if selected {
            selected_paths
        } else {
            vec![path.clone()]
        };
        let context_path = path.clone();
        let context_view = view.clone();
        let drag_view = view.clone();
        let click_view = view.clone();
        let release_view = view.clone();
        let release_out_view = view.clone();
        let release_path = path.clone();
        let drop_download_view = view.clone();
        let drop_target_dir = path.clone();
        let drop_bg = colors.primary.opacity(0.18);
        let drop_border = colors.primary;
        h_flex()
            .id(format!("sftp-local-{}", entry.path))
            .h(px(38.))
            .px_3()
            .gap_2()
            .w_full()
            .border_b_1()
            .border_color(if watched {
                colors.primary
            } else {
                colors.border
            })
            .when(watched, |this| this.border_1())
            .hover(|style| style.bg(ui_colors.list_hover))
            .when(watched, move |this| this.bg(watched_background))
            .when(selected, |this| this.bg(ui_colors.list_active))
            .when(is_directory, |this| {
                this.drag_over::<DragPreviewRemoteToLocalItem>(move |style, _, _, _| {
                    style.bg(drop_bg).border_1().border_color(drop_border)
                })
                .on_drop(move |dragged: &DragPreviewRemoteToLocalItem, _, cx| {
                    let _ = drop_download_view.update(cx, |this, cx| {
                        for item in &dragged.items {
                            this.download_file_to(
                                item.path.clone(),
                                item.name.clone(),
                                item.size,
                                item.is_directory,
                                Some(drop_target_dir.clone()),
                                cx,
                            );
                        }
                    });
                })
            })
            .cursor_pointer()
            .child(Self::entry_name(
                entry.clone(),
                depth,
                expanded,
                ignored,
                PathTarget::Local,
                view,
                cx,
            ))
            .child(
                Self::size_column()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(if is_directory {
                        "—".to_owned()
                    } else {
                        Self::format_size(entry.size)
                    }),
            )
            .child(
                Self::modified_column()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(Self::format_local_modified(entry.modified_at)),
            )
            .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                let _ = context_view.update(cx, |this, cx| {
                    this.local_context_path = Some(context_path.clone());
                    cx.notify();
                });
            })
            .on_drag(
                super::super::DragPreviewLocalToRemoteItem { paths: drag_paths },
                move |dragged, _, _, cx| {
                    let _ = drag_view.update(cx, |this, _| {
                        this.mark_drag_started();
                    });
                    let paths = dragged.paths.clone();
                    cx.new(move |_| super::super::DragPreviewLocalToRemoteItem { paths })
                },
            )
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                if event.click_count == 2 {
                    if is_directory && !event.modifiers.control {
                        let _ = click_view.update(cx, |this, cx| {
                            this.open_local_directory(path.clone(), cx);
                        });
                    }
                } else if event.modifiers.control || !selected {
                    let _ = click_view.update(cx, |this, cx| {
                        this.select_local_path(path.clone(), event.modifiers.control, cx);
                    });
                }
            })
            .on_mouse_up(MouseButton::Left, move |event, _, cx| {
                let _ = release_view.update(cx, |this, cx| {
                    this.finish_local_click(
                        release_path.clone(),
                        selected,
                        event.modifiers.control,
                        cx,
                    );
                });
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                let _ = release_out_view.update(cx, |this, _| {
                    this.finish_drag();
                });
            })
            .into_any_element()
    }

    fn watched_row_background(cx: &App) -> Hsla {
        let mut background = cx.theme().group_box;
        background.l = if background.l >= 0.5 {
            (background.l - 0.06).clamp(0.08, 0.92)
        } else {
            (background.l + 0.06).clamp(0.08, 0.92)
        };
        background
    }
}
