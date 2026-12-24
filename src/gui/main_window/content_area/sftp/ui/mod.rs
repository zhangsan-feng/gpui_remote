mod local;
mod path_dialog_title_bar;
mod remote;
mod rename_dialog;
mod select_path_dialog;
mod selection;

pub(super) use select_path_dialog::PathTarget;
pub(super) use selection::MultiSelection;

use super::{CancelTransfer, RetryTransfer, SftpView};
use gpui_kit::component::{
    ActiveTheme, Icon, IconName, Sizable, h_flex,
    menu::ContextMenuExt,
    resizable::{h_resizable, resizable_panel, v_resizable},
    scroll::{Scrollbar, ScrollbarAxis, ScrollbarMode},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::data_context::{
    SftpEntrySummary, SftpTransferInfo, SftpWorkspaceSnapshot, is_transfer_cancellable,
};

impl SftpView {
    pub(super) fn render_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(snapshot) = self.selected_snapshot() else {
            return div()
                .w_full()
                .flex_1()
                .min_h_0()
                .bg(crate::gui::main_window::content_area::ui::workspace_background(cx))
                .into_any_element();
        };
        let transfers = self.transfers.clone();
        sync_list_state(&self.transfer_list_state, transfers.len());
        self.browser(snapshot, transfers, cx).into_any_element()
    }

    fn browser(
        &self,
        snapshot: SftpWorkspaceSnapshot,
        transfers: Vec<SftpTransferInfo>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors;
        let directories = h_resizable("sftp-directory-panels")
            .with_state(&self.directory_panels)
            .child(
                resizable_panel()
                    .flex_1()
                    .size_range(px(320.)..Pixels::MAX)
                    .child(self.local_panel(self.local.clone(), cx)),
            )
            .child(
                resizable_panel()
                    .flex_1()
                    .size_range(px(320.)..Pixels::MAX)
                    .child(self.remote_panel(snapshot, cx)),
            );
        v_flex()
            .on_action(cx.listener(Self::open_rename_dialog))
            .on_action(cx.listener(Self::delete_local_entry))
            .on_action(cx.listener(Self::delete_remote_entry))
            .on_action(cx.listener(Self::upload_local_entry))
            .on_action(cx.listener(Self::download_remote_entry))
            .on_action(cx.listener(Self::set_upload_ignored))
            .on_action(cx.listener(Self::set_download_ignored))
            .on_action(cx.listener(Self::cancel_transfer))
            .on_action(cx.listener(Self::retry_transfer))
            .on_action(cx.listener(Self::watch_local_path))
            .on_action(cx.listener(Self::stop_watching_local_path))
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .bg(crate::gui::main_window::content_area::ui::workspace_background(cx))
            .text_color(colors.foreground)
            .child(
                v_resizable("sftp-workspace-panels")
                    .with_state(&self.workspace_panels)
                    .child(
                        resizable_panel()
                            .flex_1()
                            .flex_grow(2.)
                            .size_range(px(160.)..Pixels::MAX)
                            .child(directories),
                    )
                    .child(
                        resizable_panel()
                            .flex_1()
                            .size_range(px(112.)..Pixels::MAX)
                            .child(self.transfer_panel(transfers, cx)),
                    ),
            )
    }

    fn path_bar(&self, path: String, target: PathTarget, cx: &Context<Self>) -> impl IntoElement {
        let colors = cx.theme();
        let label = match target {
            PathTarget::Local => local::path_label(&path),
            PathTarget::Remote => path.clone(),
        };
        h_flex()
            .flex_1()
            .min_w_0()
            .h(px(30.))
            .px_3()
            .overflow_hidden()
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .bg(cx.theme().group_box)
            .text_xs()
            .child(label)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    if event.click_count == 2 {
                        this.open_path_dialog(target, path.clone(), cx);
                    }
                }),
            )
    }

    fn file_header(&self, cx: &Context<Self>) -> impl IntoElement {
        let colors = cx.theme();
        h_flex()
            .h(px(32.))
            .flex_shrink_0()
            .px_3()
            .pr(px(28.))
            .gap_2()
            .border_b_1()
            .border_color(colors.border)
            .bg(cx.theme().group_box)
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.muted_foreground)
            .child(div().flex_1().min_w_0().child("名称"))
            .child(Self::size_column().child("大小"))
            .child(Self::modified_column().child("修改时间"))
    }

    fn size_column() -> Div {
        div().w(relative(0.18)).max_w(px(86.)).min_w_0().truncate()
    }

    fn modified_column() -> Div {
        div().w(relative(0.25)).max_w(px(132.)).min_w_0().truncate()
    }

    fn entry_name(
        entry: SftpEntrySummary,
        depth: usize,
        expanded: bool,
        ignored: bool,
        target: PathTarget,
        view: WeakEntity<SftpView>,
        cx: &App,
    ) -> impl IntoElement {
        let colors = cx.theme();
        let chevron = div()
            .size(px(20.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center();
        let chevron = if entry.is_directory {
            let path = entry.path.clone();
            chevron
                .id("file-tree-toggle")
                .cursor_pointer()
                .hover(|style| style.bg(colors.list_hover))
                .child(
                    Icon::new(if expanded {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .small(),
                )
                .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                    cx.stop_propagation();
                    if event.click_count == 1 {
                        let _ = view.update(cx, |view, cx| {
                            view.toggle_tree_branch(target, path.clone(), cx)
                        });
                    }
                })
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .into_any_element()
        } else {
            chevron.into_any_element()
        };
        h_flex()
            .flex_1()
            .h_full()
            .min_w_0()
            .overflow_hidden()
            .gap_1()
            .pl(px(depth.min(8) as f32 * 14.))
            .child(chevron)
            .child(
                Icon::new(match (entry.is_directory, expanded) {
                    (true, true) => IconName::FolderOpen,
                    (true, false) => IconName::Folder,
                    _ => IconName::File,
                })
                .small()
                .text_color(if entry.is_directory {
                    colors.primary
                } else {
                    colors.muted_foreground
                }),
            )
            .child(div().min_w_0().text_sm().child(entry.name).truncate())
            .when(ignored, |row| {
                row.child(
                    div()
                        .flex_shrink_0()
                        .px_1()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child("已忽略"),
                )
            })
    }

    fn tree_status(depth: usize, message: String, failed: bool, cx: &App) -> AnyElement {
        let colors = cx.theme().colors;
        h_flex()
            .h(px(38.))
            .min_w_0()
            .pl(px(34. + depth.min(8) as f32 * 14.))
            .text_xs()
            .text_color(if failed {
                colors.danger
            } else {
                colors.muted_foreground
            })
            .child(div().min_w_0().truncate().child(message))
            .into_any_element()
    }

    fn transfer_panel(
        &self,
        transfers: Vec<SftpTransferInfo>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme();
        let transfer_count = transfers.len();
        let menu_view = cx.entity();
        let row_view = cx.weak_entity();
        let content = if transfers.is_empty() {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_1()
                .text_color(colors.muted_foreground)
                .child(div().text_sm().child("暂无传输记录"))
                .child(div().text_xs().child("上传和下载任务会显示在这里"))
                .into_any_element()
        } else {
            list(self.transfer_list_state.clone(), move |index, _, cx| {
                transfers
                    .get(index)
                    .cloned()
                    .map(|record| {
                        Self::transfer_row(record, row_view.clone(), cx).into_any_element()
                    })
                    .unwrap_or_else(|| div().into_any_element())
            })
            .size_full()
            .into_any_element()
        };
        v_flex()
            .id("sftp-transfer-panel")
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .child(
                h_flex()
                    .h(px(38.))
                    .flex_shrink_0()
                    .px_3()
                    .justify_between()
                    .border_b_1()
                    .border_color(colors.border)
                    .bg(cx.theme().group_box)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("传输记录"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(format!("{transfer_count} 个任务")),
                    ),
            )
            .child(
                h_flex()
                    .h(px(30.))
                    .flex_shrink_0()
                    .px_3()
                    .border_b_1()
                    .border_color(colors.border)
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.muted_foreground)
                    .child(div().w(px(72.)).child("方向"))
                    .child(div().flex_1().min_w_0().child("文件"))
                    .child(div().flex_1().min_w_0().child("目标"))
                    .child(div().w(px(180.)).child("进度"))
                    .child(div().w(px(100.)).child("速度"))
                    .child(div().w(px(86.)).child("状态")),
            )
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
                            Scrollbar::vertical(&self.transfer_list_state)
                                .mode(ScrollbarMode::Always)
                                .axis(ScrollbarAxis::Vertical)
                                .viewport_from_layout(),
                        ),
                    ),
            )
            .context_menu(move |menu, _, menu_cx| {
                let Some(transfer_id) = menu_view.read(menu_cx).transfer_context_id else {
                    return menu;
                };
                let record = menu_view
                    .read(menu_cx)
                    .transfers
                    .iter()
                    .find(|record| record.id == transfer_id)
                    .cloned();
                let _ = menu_view.update(menu_cx, |this, _| {
                    this.transfer_context_id = None;
                });
                let Some(record) = record else {
                    return menu;
                };
                let can_cancel = is_transfer_cancellable(&record.status);
                let can_retry = matches!(record.status.as_str(), "失败" | "已取消");
                let menu = if can_cancel {
                    menu.menu("取消", Box::new(CancelTransfer(transfer_id)))
                } else {
                    menu
                };
                if can_retry {
                    menu.menu("重试", Box::new(RetryTransfer(transfer_id)))
                } else {
                    menu
                }
            })
    }

    fn transfer_row(
        record: SftpTransferInfo,
        view: WeakEntity<SftpView>,
        cx: &App,
    ) -> impl IntoElement {
        let colors = cx.theme();
        let progress = record.progress.clamp(0., 1.);
        let transfer_id = record.id;
        let context_view = view;
        let is_failed = record.status == "失败";
        let error_text = record.error;
        h_flex()
            .id(format!("sftp-transfer-row-{transfer_id}"))
            .h(px(38.))
            .flex_shrink_0()
            .px_3()
            .w_full()
            .border_b_1()
            .border_color(colors.border)
            .text_xs()
            .child(div().w(px(72.)).child(record.direction))
            .child(div().flex_1().min_w_0().pr_2().child(record.name).truncate())
            .child(match error_text {
                Some(error) if is_failed => v_flex()
                    .flex_1()
                    .min_w_0()
                    .pr_2()
                    .overflow_hidden()
                    .justify_center()
                    .child(
                        div()
                            .min_w_0()
                            .text_color(colors.muted_foreground)
                            .truncate()
                            .child(record.target),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .text_color(colors.danger)
                            .truncate()
                            .child(error),
                    )
                    .into_any_element(),
                _ => div()
                    .flex_1()
                    .min_w_0()
                    .pr_2()
                    .text_color(colors.muted_foreground)
                    .child(record.target)
                    .truncate()
                    .into_any_element(),
            })
            .child(
                h_flex()
                    .w(px(180.))
                    .gap_2()
                    .child(
                        div()
                            .w(px(130.))
                            .h(px(6.))
                            .overflow_hidden()
                            .rounded_full()
                            .bg(colors.secondary)
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(progress))
                                    .rounded_full()
                                    .bg(colors.primary),
                            ),
                    )
                    .child(format!("{:.0}%", progress * 100.)),
            )
            .child(
                div()
                    .w(px(100.))
                    .text_color(colors.muted_foreground)
                    .child(Self::format_transfer_speed(record.speed_bytes_per_second)),
            )
            .child(
                div()
                    .w(px(86.))
                    .when(is_failed, |this| this.text_color(colors.danger))
                    .child(record.status),
            )
            .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                let _ = context_view.update(cx, |this, cx| {
                    this.transfer_context_id = Some(transfer_id);
                    cx.notify();
                });
            })
    }

    fn format_transfer_speed(speed: u64) -> String {
        if speed == 0 {
            return "—".to_owned();
        }
        format!("{}/s", Self::format_size(speed))
    }

    fn error_bar(&self, error: String, cx: &Context<Self>) -> impl IntoElement {
        let colors = cx.theme();
        div()
            .flex_shrink_0()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(colors.border)
            .bg(colors.danger)
            .text_xs()
            .text_color(colors.danger_foreground)
            .child(error)
    }

    fn empty_directory(&self, message: &'static str, cx: &Context<Self>) -> impl IntoElement {
        let colors = cx.theme();
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .text_xs()
            .text_color(colors.muted_foreground)
            .child(message)
    }

    fn status_view(
        &self,
        title: &'static str,
        message: Option<&str>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme();
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap_3()
            .child(
                Icon::new(IconName::FolderOpen)
                    .size(px(36.))
                    .text_color(colors.primary),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .when_some(message.map(str::to_owned), |this, message| {
                this.child(
                    div()
                        .max_w(px(480.))
                        .text_xs()
                        .text_center()
                        .text_color(colors.muted_foreground)
                        .child(message),
                )
            })
    }
}

fn sync_list_state(state: &ListState, item_count: usize) {
    if state.item_count() != item_count {
        state.reset_with_uniform_height(item_count, px(38.));
    }
}

fn sync_tree_list(state: &ListState, item_count: usize) {
    let previous = state.item_count();
    if previous < item_count {
        state.splice(previous..previous, item_count - previous);
    } else if previous > item_count {
        state.splice(item_count..previous, 0);
    }
}
