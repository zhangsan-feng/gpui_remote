use anyhow::Error;
use gpui_kit::{AppContext, Context, Window};

use crate::{
    application::session::model::SessionSummary,
    domain::session::Protocol,
    gui::{
        group_window::{self, GroupEditKind},
        session_window::open_edit_session_window,
    },
};

use super::{
    CloseSshTunnel, ConnectSession, ConnectSftpSession, CopySessionName, DeleteGroup,
    DeleteSession, EditSession, MoveToGroup, OpenSshTunnel, RenameGroup, SessionComponent,
};

impl SessionComponent {
    pub(super) fn create_active_session(
        &mut self,
        action: &ConnectSession,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_session_with_protocol(&action.0, Protocol::Ssh, cx);
    }

    pub(super) fn create_active_sftp_session(
        &mut self,
        action: &ConnectSftpSession,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_sidebar_session(&action.0, Protocol::Sftp, cx);
    }

    pub(super) fn open_ssh_tunnel(
        &mut self,
        action: &OpenSshTunnel,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_ssh_tunnel_state(&action.0, true, cx);
    }

    pub(super) fn close_ssh_tunnel(
        &mut self,
        action: &CloseSshTunnel,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_ssh_tunnel_state(&action.0, false, cx);
    }

    pub(super) fn create_active_session_by_id(&mut self, session_id: &str, cx: &mut Context<Self>) {
        self.open_sidebar_session(session_id, Protocol::Ssh, cx);
    }

    fn open_sidebar_session(
        &mut self,
        session_id: &str,
        ssh_protocol: Protocol,
        cx: &mut Context<Self>,
    ) {
        match self.find_session_in_projection(session_id) {
            Ok(session) => {
                let protocol = if session.connection_protocol.is_ftp() {
                    session.connection_protocol.default_workspace_protocol()
                } else {
                    ssh_protocol
                };
                self.open_workspace(session, protocol, cx);
            }
            Err(error) => self.set_error(error, cx),
        }
    }

    pub(super) fn copy_session_name(
        &mut self,
        action: &CopySessionName,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.find_session_in_projection(&action.0) {
            Ok(session) => {
                let name = Self::session_display_name(&session);
                log::debug!(
                    "sidebar_copy_session_name session_id={} bytes={}",
                    session.id,
                    name.len()
                );
                crate::gui::component::clipboard::write_text(name, cx);
            }
            Err(error) => self.set_error(error, cx),
        }
    }

    pub(super) fn edit_session(
        &mut self,
        action: &EditSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(error) = self.find_session_in_projection(&action.0) {
            self.set_error(error, cx);
            return;
        }
        let application = crate::application::APPLICATION.clone();
        let session_id = action.0.clone();
        let window_handle = window.window_handle();
        let session_list = cx.entity();
        cx.spawn(async move |this, cx| {
            let result = crate::application::run_application(async move {
                application.sessions.find_profile(session_id).await
            })
            .await;
            match result {
                Ok(profile) => {
                    let _ = cx.update_window(window_handle, |_, window, cx| {
                        open_edit_session_window(profile, session_list, window, cx);
                    });
                }
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        this.set_error(Error::msg(error), cx);
                    });
                }
            }
        })
        .detach();
    }

    pub(super) fn delete_session(
        &mut self,
        action: &DeleteSession,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let application = crate::application::APPLICATION.clone();
        let session_id = action.0.clone();
        cx.spawn(async move |this, cx| {
            let result = crate::application::run_application(async move {
                application.sessions.delete_profile(session_id).await
            })
            .await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(()) => this.refresh_sessions(cx),
                Err(error) => this.set_error(Error::msg(error), cx),
            });
        })
        .detach();
    }

    pub(super) fn move_to_group(
        &mut self,
        action: &MoveToGroup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.find_session_in_projection(&action.0) {
            Ok(session) => self.open_group_window(Some(session), window, cx),
            Err(error) => self.set_error(error, cx),
        }
    }

    pub(super) fn rename_group(
        &mut self,
        action: &RenameGroup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_group_edit(&action.0, GroupEditKind::Rename, window, cx);
    }

    pub(super) fn delete_group(
        &mut self,
        action: &DeleteGroup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_group_edit(&action.0, GroupEditKind::Delete, window, cx);
    }

    fn open_group_edit(
        &mut self,
        id: &str,
        kind: GroupEditKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(group) = self.groups.iter().find(|group| group.id == id).cloned() else {
            self.set_error(Error::msg("分组已不存在"), cx);
            return;
        };
        let sidebar = cx.weak_entity();
        let on_changed = move |cx: &mut gpui_kit::App, parent: Option<&str>| {
            let _ = sidebar.update(cx, |sidebar, cx| {
                if matches!(kind, GroupEditKind::Delete) {
                    sidebar.reveal_group(parent, cx);
                }
                sidebar.refresh_sessions(cx);
            });
        };
        let opening = group_window::open_edit(group, kind, on_changed, window, cx);
        cx.spawn(async move |this, cx| {
            if let Err(error) = opening.await {
                let _ = this.update(cx, |this, cx| this.set_error(error, cx));
            }
        })
        .detach();
    }

    pub(super) fn open_group_window(
        &mut self,
        session: Option<SessionSummary>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sidebar = cx.weak_entity();
        let on_changed =
            move |cx: &mut gpui_kit::App, parent: Option<&str>, group_id: Option<&str>| {
                let _ = sidebar.update(cx, |sidebar, cx| {
                    sidebar.reveal_group(parent, cx);
                    sidebar.reveal_group(group_id, cx);
                    sidebar.refresh_sessions(cx);
                });
            };
        let opening = group_window::open(session, self.groups.clone(), on_changed, window, cx);
        cx.spawn(async move |this, cx| {
            if let Err(error) = opening.await {
                let _ = this.update(cx, |this, cx| this.set_error(error, cx));
            }
        })
        .detach();
    }

    pub(super) fn set_error(&mut self, error: Error, cx: &mut Context<Self>) {
        self.core_err = Some(error);
        cx.notify();
    }

    fn open_session_with_protocol(
        &mut self,
        session_id: &str,
        protocol: Protocol,
        cx: &mut Context<Self>,
    ) {
        match self.find_session_in_projection(session_id) {
            Ok(session) => self.open_workspace(session, protocol, cx),
            Err(error) => self.set_error(error, cx),
        }
    }

    fn set_ssh_tunnel_state(&mut self, session_id: &str, open: bool, cx: &mut Context<Self>) {
        if let Err(error) = self.find_session_in_projection(session_id) {
            self.set_error(error, cx);
            return;
        }
        let application = crate::application::APPLICATION.clone();
        let session_id = session_id.to_owned();
        cx.spawn(async move |this, cx| {
            let result = crate::application::run_application(async move {
                if open {
                    application.open_ssh_tunnel_workspace(session_id).await
                } else {
                    application.close_ssh_tunnel(session_id).await
                }
            })
            .await;
            if let Err(error) = result {
                let _ = this.update(cx, |this, cx| this.set_error(Error::msg(error), cx));
            }
        })
        .detach();
    }
}
