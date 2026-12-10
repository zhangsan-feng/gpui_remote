use gpui_kit::*;

use crate::{
    application::{APPLICATION, run_application},
    domain::session::SessionGroupTarget,
};

use super::{GroupEditWindow, GroupWindow};

impl GroupWindow {
    pub(super) fn move_existing(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.submit(
            SessionGroupTarget::Existing(self.selected.clone()),
            window,
            cx,
        );
    }

    pub(super) fn create_group(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        self.submit(
            SessionGroupTarget::New {
                parent_id: self.selected.clone(),
                name,
            },
            window,
            cx,
        );
    }

    fn submit(&mut self, target: SessionGroupTarget, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let handle = window.window_handle();
        let on_changed = self.on_changed.clone();
        let selected = self.selected.clone();
        let session_id = self.session.as_ref().map(|session| session.id.clone());
        let application = APPLICATION.clone();
        cx.spawn(async move |this, cx| {
            let result = run_application(async move {
                match (session_id, target) {
                    (Some(session_id), target) => {
                        application
                            .sessions
                            .move_session_to_group(session_id, target)
                            .await
                    }
                    (None, SessionGroupTarget::New { parent_id, name }) => application
                        .sessions
                        .create_session_group(parent_id, name)
                        .await
                        .map(Some),
                    (None, SessionGroupTarget::Existing(_)) => Err("请选择新分组名称".to_owned()),
                }
            })
            .await;
            match result {
                Ok(group_id) => {
                    let _ =
                        cx.update(|cx| on_changed(cx, selected.as_deref(), group_id.as_deref()));
                    let _ = cx.update_window(handle, |_, window, _| window.remove_window());
                }
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        this.busy = false;
                        this.error = Some(error);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
        cx.notify();
    }
}

impl GroupEditWindow {
    pub(super) fn can_submit(&self, cx: &App) -> bool {
        !self.busy
            && self.input.as_ref().is_none_or(|input| {
                let value = input.read(cx).value();
                let name = value.trim();
                !name.is_empty() && name != self.group.name
            })
    }

    pub(super) fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_submit(cx) {
            return;
        }
        self.busy = true;
        self.error = None;
        let name = self
            .input
            .as_ref()
            .map(|input| input.read(cx).value().to_string());
        let handle = window.window_handle();
        let on_changed = self.on_changed.clone();
        let id = self.group.id.clone();
        let application = APPLICATION.clone();
        cx.spawn(async move |this, cx| {
            let result = run_application(async move {
                match name {
                    Some(name) => application
                        .sessions
                        .rename_session_group(id, name)
                        .await
                        .map(|()| None),
                    None => application.sessions.delete_session_group(id).await,
                }
            })
            .await;
            match result {
                Ok(parent) => {
                    let _ = cx.update(|cx| on_changed(cx, parent.as_deref()));
                    let _ = cx.update_window(handle, |_, window, _| window.remove_window());
                }
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        this.busy = false;
                        this.error = Some(error);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
        cx.notify();
    }
}
