mod core;
mod external;
mod internal;
mod ui;

use self::ui::MultiSelection;

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

use gpui_kit::component::{ActiveTheme, Icon, IconName, ResizableState, Sizable, h_flex, v_flex};
use gpui_kit::*;
use serde::Deserialize;

use crate::data_context::{SftpDirectorySummary, SftpTransferInfo, SftpWorkspaceSnapshot};

struct SftpProjection {
    profile_ip: String,
    profile_title: String,
    snapshot: SftpWorkspaceSnapshot,
    local_navigation_tail: Option<tokio::sync::oneshot::Receiver<()>>,
    remote_navigation_tail: Option<tokio::sync::oneshot::Receiver<()>>,
    local_tree: core::DirectoryTree,
    remote_tree: core::DirectoryTree,
}

pub(in crate::gui::main_window::content_area) struct SftpView {
    projections: HashMap<String, SftpProjection>,
    local_restore_requests: HashSet<String>,
    local_back_history: HashMap<String, Vec<PathBuf>>,
    remote_back_history: HashMap<String, Vec<String>>,
    selected_workspace_id: Option<String>,
    local: SftpDirectorySummary,
    local_context_path: Option<PathBuf>,
    local_selection: MultiSelection<PathBuf>,
    drag_started: bool,
    remote_context_entry: Option<(String, bool)>,
    remote_selection: MultiSelection<String>,
    transfers: Vec<SftpTransferInfo>,
    transfer_context_id: Option<u64>,
    directory_panels: Entity<ResizableState>,
    workspace_panels: Entity<ResizableState>,
    local_list_state: ListState,
    remote_list_state: ListState,
    transfer_list_state: ListState,
    observed_sftp_revisions: HashMap<String, u64>,
}

#[derive(Clone)]
struct DragPreviewLocalToRemoteItem {
    paths: Vec<PathBuf>,
}
impl Render for DragPreviewLocalToRemoteItem {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme();
        let label = if self.paths.len() == 1 {
            self.paths[0]
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| self.paths[0].to_string_lossy().into_owned())
        } else {
            format!("{} 个本地项目", self.paths.len())
        };
        h_flex()
            .id("sftp-drag-preview-upload")
            .h(px(44.))
            .min_w(px(220.))
            .max_w(px(360.))
            .px_3()
            .gap_2()
            .items_center()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box)
            .shadow_lg()
            .child(
                Icon::new(IconName::ArrowUp)
                    .small()
                    .text_color(colors.primary),
            )
            .child(
                v_flex()
                    .min_w_0()
                    .gap_0()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.primary)
                            .child("上传"),
                    )
                    .child(div().min_w_0().text_sm().child(label).truncate()),
            )
    }
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
struct RemoteTransferItem {
    path: String,
    name: String,
    size: u64,
    is_directory: bool,
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
struct RemoteDeleteItem {
    path: String,
    is_directory: bool,
}

#[derive(Clone)]
struct DragPreviewRemoteToLocalItem {
    items: Vec<RemoteTransferItem>,
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
enum RenameTarget {
    Local(PathBuf),
    Remote(String),
}

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = sftp, no_json)]
struct RenameEntry(RenameTarget);

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = sftp, no_json)]
struct DeleteLocalEntry(Vec<PathBuf>);

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = sftp, no_json)]
struct DeleteRemoteEntry {
    items: Vec<RemoteDeleteItem>,
}

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = sftp, no_json)]
struct UploadLocalEntry(Vec<PathBuf>);

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = sftp, no_json)]
struct SetUploadIgnored {
    workspace_id: String,
    paths: Vec<PathBuf>,
    ignored: bool,
}

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = sftp, no_json)]
struct SetDownloadIgnored {
    workspace_id: String,
    paths: Vec<String>,
    ignored: bool,
}

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = sftp, no_json)]
struct WatchLocalPath(PathBuf);

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = sftp, no_json)]
struct StopWatchingLocalPath(PathBuf);

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = sftp, no_json)]
struct DownloadRemoteEntry {
    items: Vec<RemoteTransferItem>,
}

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = sftp, no_json)]
struct CancelTransfer(u64);

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = sftp, no_json)]
struct RetryTransfer(u64);
impl Render for DragPreviewRemoteToLocalItem {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme();
        let label = if self.items.len() == 1 {
            self.items[0].name.clone()
        } else {
            format!("{} 个远程项目", self.items.len())
        };
        h_flex()
            .id("sftp-drag-preview-download")
            .h(px(44.))
            .min_w(px(220.))
            .max_w(px(360.))
            .px_3()
            .gap_2()
            .items_center()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box)
            .shadow_lg()
            .child(
                Icon::new(IconName::ArrowDown)
                    .small()
                    .text_color(colors.primary),
            )
            .child(
                v_flex()
                    .min_w_0()
                    .gap_0()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.primary)
                            .child("下载"),
                    )
                    .child(div().min_w_0().text_sm().child(label).truncate()),
            )
    }
}

impl SftpView {
    fn start_subscribe(&self, cx: &mut Context<Self>) {
        let mut refresh = crate::event_bus::EVENT_BUS
            .refresh_gui
            .subscribe(crate::event_bus::refresh_gui::GuiComponent::Sftp);
        cx.spawn(async move |this, cx| {
            while refresh.changed().await.is_ok() {
                let scope = refresh.take_pending();
                if this
                    .update(cx, |this, cx| {
                        if scope.all {
                            let snapshot = crate::data_context::DATA_CONTEXT.workspace_snapshot();
                            this.apply_snapshot(&snapshot, cx);
                        } else {
                            for workspace_id in scope.workspace_ids {
                                this.refresh_session_from_context(&workspace_id, cx);
                            }
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub(in crate::gui::main_window::content_area) fn new(cx: &mut Context<Self>) -> Self {
        let local_list_state =
            ListState::new(0, ListAlignment::Top, px(256.)).with_uniform_item_height(px(38.));
        let remote_list_state =
            ListState::new(0, ListAlignment::Top, px(256.)).with_uniform_item_height(px(38.));
        let transfer_list_state =
            ListState::new(0, ListAlignment::Top, px(256.)).with_uniform_item_height(px(38.));
        let this = Self {
            projections: HashMap::new(),
            local_restore_requests: HashSet::new(),
            local_back_history: HashMap::new(),
            remote_back_history: HashMap::new(),
            selected_workspace_id: None,
            local: SftpDirectorySummary::default(),
            local_context_path: None,
            local_selection: MultiSelection::default(),
            drag_started: false,
            remote_context_entry: None,
            remote_selection: MultiSelection::default(),
            transfers: Vec::new(),
            transfer_context_id: None,
            directory_panels: cx.new(|_| ResizableState::default()),
            workspace_panels: cx.new(|_| ResizableState::default()),
            local_list_state,
            remote_list_state,
            transfer_list_state,
            observed_sftp_revisions: HashMap::new(),
        };
        this.start_subscribe(cx);
        this
    }
}

impl Render for SftpView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_view(cx)
    }
}

impl Drop for SftpView {
    fn drop(&mut self) {
        self.clear_all_local_watch_projections();
    }
}
