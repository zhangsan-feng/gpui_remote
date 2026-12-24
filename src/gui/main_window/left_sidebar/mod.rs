mod core;
mod external;
mod internal;
mod tree;
mod ui;

use std::collections::BTreeSet;

use anyhow::Error;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use serde::Deserialize;

use crate::{
    application::session::model::SessionSummary,
    domain::session::{SessionGroup, SessionGroupPlacement},
};

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = left_session, no_json)]
struct ConnectSession(String);

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = left_session, no_json)]
struct ConnectSftpSession(String);

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = left_session, no_json)]
struct OpenSshTunnel(String);

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = left_session, no_json)]
struct CloseSshTunnel(String);

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = left_session, no_json)]
struct CopySessionName(String);

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = left_session, no_json)]
struct EditSession(String);

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = left_session, no_json)]
struct MoveToGroup(String);

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = left_session, no_json)]
struct RenameGroup(String);

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = left_session, no_json)]
struct DeleteGroup(String);

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = left_session, no_json)]
struct DeleteSession(String);

pub struct SessionComponent {
    gui_event_task: Option<Task<()>>,
    gui_scope: EntityId,
    scroll: ScrollHandle,
    selected_id: Option<String>,
    drop_target: Option<SessionDropTarget>,
    drag_source: Option<DragSource>,
    move_pending: bool,
    sessions: Vec<SessionSummary>,
    groups: Vec<SessionGroup>,
    collapsed_groups: BTreeSet<String>,
    core_err: Option<Error>,
    search_input: Entity<InputState>,
    refresh_generation: u64,
}

#[derive(Debug, PartialEq, Eq)]
enum SessionDropTarget {
    Reorder(String, bool),
    Ungrouped,
    Group(SessionGroupPlacement),
}

#[derive(Clone, Debug)]
enum DragSource {
    Session(String),
    Group(String),
}

impl SessionComponent {
    pub fn new(gui_scope: EntityId, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = SessionComponent {
            gui_event_task: None,
            gui_scope,
            scroll: ScrollHandle::new(),
            selected_id: None,
            drop_target: None,
            drag_source: None,
            move_pending: false,
            sessions: Vec::new(),
            groups: Vec::new(),
            collapsed_groups: crate::application::APPLICATION.window.collapsed_session_groups(),
            core_err: None,
            search_input: cx.new(|cx| InputState::new(window, cx).placeholder("搜索会话")),
            refresh_generation: 0,
        };
        cx.subscribe(&this.search_input, |_this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        this.start_subscribe(cx);
        this.refresh_sessions(cx);
        this
    }
}

impl Render for SessionComponent {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_view(cx)
    }
}

impl SessionComponent {
    fn start_subscribe(&mut self, cx: &mut Context<Self>) {
        use crate::event_bus::{
            EVENT_BUS,
            gui_event::{GuiEvent, GuiTarget},
        };
        let mut events = EVENT_BUS
            .gui_event
            .subscribe(self.gui_scope, GuiTarget::SidebarSession);
        self.gui_event_task = Some(cx.spawn(async move |this, cx| {
            while let Some(event) = events.receiver.recv().await {
                if this
                    .update(cx, |this, cx| match event {
                        GuiEvent::CreateSession | GuiEvent::UpdateSession => {
                            this.refresh_sessions(cx)
                        }
                        GuiEvent::ThemeColorChanged => {
                            cx.notify();
                        }
                        GuiEvent::ReloadTheme => {
                            let application = crate::application::APPLICATION.clone();
                            cx.spawn(async move |_, cx| {
                                let settings = crate::application::run_application(async move {
                                    Ok(application.theme.load_settings().await)
                                })
                                .await;
                                if let Ok(settings) = settings {
                                    let _ = cx.update(|cx| {
                                        crate::gui::component::theme::reload_from_settings(
                                            cx, settings,
                                        );
                                    });
                                }
                            })
                            .detach();
                        }
                        _ => {}
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }
}

#[derive(Clone)]
struct DraggedSidebarItem {
    owner: EntityId,
    source: DragSource,
    name: String,
    subtitle: Option<String>,
}

impl Render for DraggedSidebarItem {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_preview(cx)
    }
}
