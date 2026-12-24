use super::super::core::TreeRow;
use super::super::{
    DeleteRemoteEntry, DownloadRemoteEntry, DragPreviewLocalToRemoteItem,
    DragPreviewRemoteToLocalItem, RemoteDeleteItem, RemoteTransferItem, RenameEntry, RenameTarget, SetDownloadIgnored,
    SftpView,
};
use super::{PathTarget, sync_tree_list};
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

use crate::data_context::{SftpEntrySummary, SftpWorkspaceSnapshot};

impl SftpView {
    pub(super) fn remote_panel(
        &self,
        snapshot: SftpWorkspaceSnapshot,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme();
        let menu_view = cx.entity();
        let workspace_id = self.selected_workspace_id.clone();
        let ignore_rules = snapshot.ignore_rules.clone();
        let remote = snapshot.remote.clone();
        let connected = snapshot.status == "connected";
        let can_upload_drop = connected && !remote.loading && !remote.path.is_empty();
        let rows = self.directory_rows(PathTarget::Remote, &remote.entries);
        let items = rows
            .iter()
            .filter_map(|row| match row {
                TreeRow::Entry { entry, .. } => Some(RemoteTransferItem {
                    path: entry.path.clone(),
                    name: entry.name.clone(),
                    size: entry.size,
                    is_directory: entry.is_directory,
                }),
                _ => None,
            })
            .collect::<Vec<_>>();
        sync_tree_list(&self.remote_list_state, rows.len());
        let content = if remote.entries.is_empty() && !remote.loading {
            self.empty_directory("远程目录为空", cx).into_any_element()
        } else {
            let selection = self.remote_selection.clone();
            let selected_items = items
                .iter()
                .filter(|entry| selection.contains(&entry.path))
                .cloned()
                .collect::<Vec<_>>();
            let view = cx.weak_entity();
            let row_ignore_rules = ignore_rules.clone();
            let row_workspace_id = workspace_id.clone();
            let row_remote_path = remote.path.clone();
            list(
                self.remote_list_state.clone(),
                move |index, _, cx| match rows.get(index).cloned() {
                    Some(TreeRow::Entry {
                        entry,
                        depth,
                        expanded,
                    }) => {
                        let selected = selection.contains(&entry.path);
                        let ignored = row_ignore_rules.ignores_download(&entry.path);
                        Self::remote_row(
                            entry,
                            depth,
                            expanded,
                            view.clone(),
                            selected,
                            ignored,
                            selected_items.clone(),
                            can_upload_drop,
                            row_workspace_id.clone(),
                            row_remote_path.clone(),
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
            .id("sftp-remote-panel")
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
                        Button::new("sftp-remote-back")
                            .ghost()
                            .small()
                            .icon(IconName::ArrowLeft)
                            .disabled(!connected || remote.loading || !self.can_go_remote_back())
                            .on_click(cx.listener(Self::go_remote_back)),
                    )
                    .child(
                        Button::new("sftp-remote-parent")
                            .outline()
                            .small()
                            .label("上级")
                            .disabled(!connected)
                            .on_click(cx.listener(Self::go_parent)),
                    )
                    .child(
                        Button::new("sftp-remote-refresh")
                            .ghost()
                            .small()
                            .label("刷新")
                            .disabled(!connected)
                            .on_click(cx.listener(Self::refresh)),
                    )
                    .child(self.path_bar(remote.path.clone(), PathTarget::Remote, cx))
                    .when(remote.loading, |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child("读取中…"),
                        )
                    }),
            )
            .when(can_upload_drop, |this| {
                let destination = remote.path.clone();
                let drop_workspace_id = workspace_id.clone();
                let panel_highlight = colors.primary.opacity(0.06);
                let external_highlight = colors.primary.opacity(0.10);
                this.drag_over::<DragPreviewLocalToRemoteItem>(move |style, _, _, _| {
                    style.bg(panel_highlight)
                })
                .on_drop(
                    cx.listener(|this, dragged: &DragPreviewLocalToRemoteItem, window, cx| {
                        this.upload_paths(&dragged.paths, None, window, cx);
                    }),
                )
                .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(external_highlight))
                .on_drop(cx.listener(move |this, paths: &ExternalPaths, window, cx| {
                    if this.selected_workspace_id == drop_workspace_id {
                        this.upload_paths(paths.paths(), Some(destination.clone()), window, cx);
                    }
                }))
            })
            .when_some(remote.error.clone(), |this, error| {
                this.child(self.error_bar(error, cx))
            })
            .when(connected, |this| {
                this.child(self.file_header(cx)).child(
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
                                Scrollbar::vertical(&self.remote_list_state)
                                    .mode(ScrollbarMode::Always)
                                    .axis(ScrollbarAxis::Vertical)
                                    .viewport_from_layout(),
                            ),
                        ),
                )
            })
            .when(!connected, |this| {
                let (title, message) = match snapshot.status.as_str() {
                    "failed" => ("远程文件连接失败", remote.error.as_deref()),
                    "disconnected" => ("远程文件连接已断开", remote.error.as_deref()),
                    "connected" => unreachable!(),
                    _ => ("正在连接远程文件服务…", None),
                };
                this.child(self.status_view(title, message, cx))
            })
            .context_menu(move |menu, _, menu_cx| {
                let Some((path, _)) = menu_view.read(menu_cx).remote_context_entry.clone() else {
                    return menu;
                };
                let _ = menu_view.update(menu_cx, |this, _| {
                    this.remote_context_entry = None;
                });
                let Some(current_item) = items.iter().find(|item| item.path == path) else {
                    return menu;
                };
                let items = {
                    let view = menu_view.read(menu_cx);
                    if view.remote_selection.contains(&path) {
                        items
                            .iter()
                            .filter(|item| view.remote_selection.contains(&item.path))
                            .cloned()
                            .collect()
                    } else {
                        vec![current_item.clone()]
                    }
                };
                let delete_items = items
                    .iter()
                    .map(|item| RemoteDeleteItem {
                        path: item.path.clone(),
                        is_directory: item.is_directory,
                    })
                    .collect();
                let mut menu = menu.menu(
                    "下载",
                    Box::new(DownloadRemoteEntry {
                        items: items.clone(),
                    }),
                );
                if items.len() == 1 {
                    menu = menu.menu("重命名", Box::new(RenameEntry(RenameTarget::Remote(path.clone()))));
                }
                if let Some(workspace_id) = &workspace_id {
                    let ignored = !items
                        .iter()
                        .all(|item| ignore_rules.downloads.contains(&item.path));
                    menu = menu.menu(
                        if ignored {
                            "下载时忽略"
                        } else {
                            "取消下载忽略"
                        },
                        Box::new(SetDownloadIgnored {
                            workspace_id: workspace_id.clone(),
                            paths: items.into_iter().map(|item| item.path).collect(),
                            ignored,
                        }),
                    );
                }
                menu.menu(
                    "删除",
                    Box::new(DeleteRemoteEntry {
                        items: delete_items,
                    }),
                )
            })
    }

    #[allow(clippy::too_many_arguments)]
    fn remote_row(
        entry: SftpEntrySummary,
        depth: usize,
        expanded: bool,
        view: WeakEntity<SftpView>,
        selected: bool,
        ignored: bool,
        selected_items: Vec<RemoteTransferItem>,
        can_upload_drop: bool,
        workspace_id: Option<String>,
        current_remote_path: String,
        cx: &mut App,
    ) -> AnyElement {
        let colors = cx.theme();
        let ui_colors = cx.theme().colors;
        let path = entry.path.clone();
        let is_directory = entry.is_directory;
        let context_path = path.clone();
        let context_view = view.clone();
        let drag_view = view.clone();
        let click_view = view.clone();
        let release_view = view.clone();
        let release_out_view = view.clone();
        let release_path = path.clone();
        let drop_upload_view = view.clone();
        let drop_external_view = view.clone();
        let drop_target_path = path.clone();
        let drop_external_target_path = path.clone();
        let drop_bg = colors.primary.opacity(0.18);
        let drop_border = colors.primary;
        let drag_items = if selected {
            selected_items
        } else {
            vec![RemoteTransferItem {
                path: entry.path.clone(),
                name: entry.name.clone(),
                size: entry.size,
                is_directory,
            }]
        };
        let drag_item = DragPreviewRemoteToLocalItem { items: drag_items };
        h_flex()
            .id(format!("sftp-remote-{}", entry.path))
            .h(px(38.))
            .w_full()
            .gap_2()
            .px_3()
            .border_b_1()
            .border_color(colors.border)
            .hover(|style| style.bg(ui_colors.list_hover))
            .when(selected, |this| this.bg(ui_colors.list_active))
            .when(is_directory && can_upload_drop, |this| {
                this.drag_over::<DragPreviewLocalToRemoteItem>(move |style, _, _, _| {
                    style.bg(drop_bg).border_1().border_color(drop_border)
                })
                .on_drop(move |dragged: &DragPreviewLocalToRemoteItem, window, cx| {
                    let _ = drop_upload_view.update(cx, |this, cx| {
                        this.upload_paths_to(
                            &dragged.paths,
                            Some(drop_target_path.clone()),
                            None,
                            window,
                            cx,
                        );
                    });
                })
                .drag_over::<ExternalPaths>(move |style, _, _, _| {
                    style.bg(drop_bg).border_1().border_color(drop_border)
                })
                .on_drop(move |paths: &ExternalPaths, window, cx| {
                    let _ = drop_external_view.update(cx, |this, cx| {
                        if this.selected_workspace_id == workspace_id {
                            this.upload_paths_to(
                                paths.paths(),
                                Some(drop_external_target_path.clone()),
                                Some(current_remote_path.clone()),
                                window,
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
                PathTarget::Remote,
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
                    .child(Self::format_modified(entry.modified_at)),
            )
            .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                let _ = context_view.update(cx, |this, cx| {
                    this.remote_context_entry = Some((context_path.clone(), is_directory));
                    cx.notify();
                });
            })
            .on_drag(drag_item, move |dragged, _, _, cx| {
                let _ = drag_view.update(cx, |this, _| {
                    this.mark_drag_started();
                });
                let items = dragged.items.clone();
                cx.new(move |_| DragPreviewRemoteToLocalItem { items })
            })
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                if event.click_count == 2 {
                    if is_directory && !event.modifiers.control {
                        let _ = click_view.update(cx, |this, cx| {
                            this.open_directory(path.clone(), cx);
                        });
                    }
                } else if event.modifiers.control || !selected {
                    let _ = click_view.update(cx, |this, cx| {
                        this.select_remote_path(path.clone(), event.modifiers.control, cx);
                    });
                }
            })
            .on_mouse_up(MouseButton::Left, move |event, _, cx| {
                let _ = release_view.update(cx, |this, cx| {
                    this.finish_remote_click(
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
}
