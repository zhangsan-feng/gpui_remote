use anyhow::{Context as _, Result, anyhow};
use gpui_kit::{Context, Pixels, Point, Window};

use crate::{
    application::{APPLICATION, run_application, session::model::SessionSummary},
    domain::session::SessionGroupTarget,
};

use super::{SessionComponent, SessionDropTarget, tree::SidebarRow};

impl SessionComponent {
    pub(super) fn refresh_sessions(&mut self, cx: &mut Context<Self>) {
        self.refresh_generation = self.refresh_generation.wrapping_add(1);
        let refresh_generation = self.refresh_generation;
        let application = crate::application::APPLICATION.clone();
        cx.spawn(async move |this, cx| {
            let result = crate::application::run_application(async move {
                application.sessions.session_sidebar().await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                if this.refresh_generation != refresh_generation {
                    return;
                }
                match result {
                    Ok(sidebar) => {
                        this.sessions = sidebar.sessions;
                        this.groups = sidebar.groups;
                        this.core_err = None;
                        cx.notify();
                    }
                    Err(error) => this.set_error(anyhow!(error), cx),
                }
            });
        })
        .detach();
    }

    pub(super) fn reveal_group(&mut self, group_id: Option<&str>) {
        let mut current = group_id;
        while let Some(id) = current {
            self.collapsed_groups.remove(id);
            current = self
                .groups
                .iter()
                .find(|group| group.id == id)
                .and_then(|group| group.parent_id.as_deref());
        }
    }

    pub(super) fn find_session_in_projection(&self, id: &str) -> Result<SessionSummary> {
        self.sessions
            .iter()
            .into_iter()
            .find(|session| session.id == id)
            .with_context(|| format!("top_session not found: {id}"))
            .cloned()
    }
}

impl SessionComponent {
    fn move_session(&mut self, from: &str, target: &str, cx: &mut Context<Self>) {
        let drop_target = self.reorder_drop_target(from, target);
        self.set_drop_target(None, cx);
        let Some(SessionDropTarget::Reorder(target_id, after)) = drop_target else {
            return;
        };
        let group_id = self
            .sessions
            .iter()
            .find(|session| session.id == from)
            .and_then(|session| session.group_id.clone());
        let session_id = from.to_owned();
        let application = APPLICATION.clone();
        self.session_move_pending = true;
        cx.spawn(async move |this, cx| {
            let result = run_application(async move {
                application
                    .sessions
                    .reorder_sidebar_session(group_id, session_id, target_id, after)
                    .await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.session_move_pending = false;
                match result {
                    Ok(()) => this.refresh_sessions(cx),
                    Err(error) => {
                        log::warn!("{error}");
                        this.set_error(anyhow!(error), cx);
                    }
                }
            });
        })
        .detach();
    }
}

impl SessionComponent {
    pub(super) fn set_drop_target_for(&mut self, from: &str, target: &str, cx: &mut Context<Self>) {
        self.set_drop_target(self.reorder_drop_target(from, target), cx);
    }

    fn reorder_drop_target(&self, from: &str, target: &str) -> Option<SessionDropTarget> {
        if self.session_move_pending {
            return None;
        }
        let from_index = self.sessions.iter().position(|session| session.id == from);
        let target_index = self
            .sessions
            .iter()
            .position(|session| session.id == target);
        // The whole row is a target: moving down inserts after it, moving up before it.
        from_index.zip(target_index).and_then(|(from, to)| {
            (from != to && self.sessions[from].group_id == self.sessions[to].group_id)
                .then(|| SessionDropTarget::Reorder(target.to_owned(), from < to))
        })
    }

    pub(super) fn set_drop_target(
        &mut self,
        target: Option<SessionDropTarget>,
        cx: &mut Context<Self>,
    ) {
        if self.drop_target != target {
            log::debug!("Session drag target changed: target={target:?}");
            self.drop_target = target;
            cx.notify();
        }
    }
}

impl SessionComponent {
    pub(super) fn can_drop_in_group(&self, session_id: &str, group_id: Option<&str>) -> bool {
        !self.session_move_pending
            && self
                .sessions
                .iter()
                .any(|session| session.id == session_id && session.group_id.as_deref() != group_id)
            && group_id.is_none_or(|group_id| self.groups.iter().any(|group| group.id == group_id))
    }

    pub(super) fn finish_drag_on_group(
        &mut self,
        target: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !cx.has_active_drag() {
            return;
        }
        let Some(session_id) = self.drag_source.take() else {
            return;
        };
        self.set_drop_target(None, cx);
        cx.stop_active_drag(window);
        cx.stop_propagation();
        cx.notify();
        if !self.can_drop_in_group(&session_id, target) {
            return;
        }

        log::debug!("session_drag_group_drop session_id={session_id} group_id={target:?}");
        self.session_move_pending = true;
        let application = APPLICATION.clone();
        let target = SessionGroupTarget::Existing(target.map(str::to_owned));
        cx.spawn(async move |this, cx| {
            let moved_session_id = session_id.clone();
            let result = run_application(async move {
                application
                    .sessions
                    .move_session_to_group(moved_session_id, target)
                    .await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.session_move_pending = false;
                match result {
                    Ok(group_id) => {
                        this.reveal_group(group_id.as_deref());
                        this.refresh_sessions(cx);
                        cx.notify();
                    }
                    Err(error) => {
                        log::warn!(
                            "session_drag_group_move_failed session_id={session_id} error={error}"
                        );
                        this.set_error(anyhow!(error), cx);
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn finish_drag_on(
        &mut self,
        target: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !cx.has_active_drag() {
            return;
        }
        let Some(from) = self.drag_source.take() else {
            return;
        };
        log::debug!(
            "Reorder release captured: source={from}, target={target}, position={:?}",
            window.mouse_position()
        );
        self.move_session(&from, target, cx);
        cx.stop_active_drag(window);
        cx.stop_propagation();
    }

    pub(super) fn clear_drag(&mut self, cx: &mut Context<Self>) {
        log::debug!(
            "session_drag_clear_scheduled source={:?} target={:?} active={}",
            self.drag_source,
            self.drop_target,
            cx.has_active_drag()
        );
        self.set_drop_target(None, cx);
        // Outside-release handlers run in capture too; retain the source until
        // the target's capture handler has had a chance to finish this event.
        let owner = cx.entity();
        cx.defer(move |cx| {
            owner.update(cx, |this, cx| {
                log::debug!(
                    "session_drag_clear_deferred source={:?} target={:?}",
                    this.drag_source,
                    this.drop_target
                );
                if this.drag_source.take().is_some() {
                    cx.notify();
                }
            })
        });
    }
}

impl SessionComponent {
    pub(super) fn trailing_drop_target(
        &self,
        from: &str,
        position: Point<Pixels>,
        cx: &Context<Self>,
    ) -> Option<SessionDropTarget> {
        if !self.scroll.bounds().contains(&position) {
            return None;
        }
        // The last child leaves room to drop below the final row even in a full viewport.
        let spacer_index = self.scroll.children_count().checked_sub(1)?;
        let spacer_bounds = self.scroll.bounds_for_item(spacer_index)?;
        if position.y < spacer_bounds.top() + self.scroll.offset().y {
            return None;
        }
        let rows = self.visible_rows(cx);
        let last_row = rows.last()?;
        if self.can_drop_in_group(from, None) {
            return Some(SessionDropTarget::Ungrouped);
        }
        match last_row {
            SidebarRow::Session(session, _) => self.reorder_drop_target(from, &session.id),
            SidebarRow::Group(..) => None,
        }
    }

    pub(super) fn finish_drag_in_blank(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(from) = self.drag_source.as_deref() else {
            return;
        };
        if !cx.has_active_drag() {
            return;
        }
        if let Some(target) = self.trailing_drop_target(from, position, cx) {
            log::debug!(
                "session_drag_release_blank source={from} target={target:?} position={position:?}"
            );
            match target {
                SessionDropTarget::Ungrouped => self.finish_drag_on_group(None, window, cx),
                SessionDropTarget::Reorder(id, _) => self.finish_drag_on(&id, window, cx),
            }
        }
    }
}
