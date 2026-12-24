use std::collections::HashSet;

use anyhow::{Context as _, Result, anyhow};
use gpui_kit::{Bounds, Context, Pixels, Point, Window};

use crate::{
    application::{APPLICATION, run_application, session::model::SessionSummary},
    domain::session::{SessionGroupPlacement, SessionGroupTarget},
};

use super::{DragSource, SessionComponent, SessionDropTarget, tree::SidebarRow};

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
                        let group_ids: HashSet<_> =
                            this.groups.iter().map(|group| group.id.as_str()).collect();
                        this.collapsed_groups.retain(|id| group_ids.contains(id.as_str()));
                        this.save_group_visibility(cx);
                        this.core_err = None;
                        cx.notify();
                    }
                    Err(error) => this.set_error(anyhow!(error), cx),
                }
            });
        })
        .detach();
    }

    pub(super) fn toggle_group(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.search_input.read(cx).value().trim().is_empty() {
            return;
        }
        if !self.collapsed_groups.remove(id) {
            self.collapsed_groups.insert(id.to_owned());
        }
        self.save_group_visibility(cx);
        cx.notify();
    }

    pub(super) fn reveal_group(&mut self, group_id: Option<&str>, cx: &mut Context<Self>) {
        let mut current = group_id;
        while let Some(id) = current {
            self.collapsed_groups.remove(id);
            current = self
                .groups
                .iter()
                .find(|group| group.id == id)
                .and_then(|group| group.parent_id.as_deref());
        }
        self.save_group_visibility(cx);
    }

    fn save_group_visibility(&self, cx: &mut Context<Self>) {
        let application = APPLICATION.clone();
        if !application.window.record_collapsed_session_groups(&self.collapsed_groups) {
            return;
        }
        cx.spawn(async move |_, _| {
            if let Err(error) = run_application(async move {
                application.window.save_sidebar_settings().await
            })
            .await
            {
                tracing::warn!("保存侧栏文件夹状态失败: {error}");
            }
        })
        .detach();
    }

    pub(super) fn find_session_in_projection(&self, id: &str) -> Result<SessionSummary> {
        self.sessions
            .iter()
            .into_iter()
            .find(|session| session.id == id)
            .with_context(|| format!("top_session not found: {id}"))
            .cloned()
    }

    pub(super) fn session_display_name(session: &SessionSummary) -> String {
        if session.name.trim().is_empty() {
            session.host.clone()
        } else {
            session.name.clone()
        }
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
        self.move_pending = true;
        cx.spawn(async move |this, cx| {
            let result = run_application(async move {
                application
                    .sessions
                    .reorder_sidebar_session(group_id, session_id, target_id, after)
                    .await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.move_pending = false;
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
    pub(super) fn reorder_drop_target(&self, from: &str, target: &str) -> Option<SessionDropTarget> {
        if self.move_pending {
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
        !self.move_pending
            && self
                .sessions
                .iter()
                .any(|session| session.id == session_id && session.group_id.as_deref() != group_id)
            && group_id.is_none_or(|group_id| self.groups.iter().any(|group| group.id == group_id))
    }

    pub(super) fn finish_drag_on_group(
        &mut self,
        target: &str,
        position: Point<Pixels>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.take_drag(window, cx) else {
            return;
        };
        match source {
            DragSource::Session(id) => self.move_session_to_folder(id, Some(target), cx),
            DragSource::Group(id) => {
                if let Some(placement) = self.group_placement_at(&id, target, position, bounds) {
                    self.move_group(id, placement, cx);
                }
            }
        }
    }

    fn move_session_to_folder(
        &mut self,
        session_id: String,
        target: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if !self.can_drop_in_group(&session_id, target) {
            return;
        }

        log::debug!("session_drag_group_drop session_id={session_id} group_id={target:?}");
        self.move_pending = true;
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
                this.move_pending = false;
                match result {
                    Ok(group_id) => {
                        this.reveal_group(group_id.as_deref(), cx);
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
        if let Some(DragSource::Session(from)) = self.take_drag(window, cx) {
            self.move_session(&from, target, cx);
        }
    }

    fn take_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<DragSource> {
        if !cx.has_active_drag() {
            return None;
        }
        let source = self.drag_source.take()?;
        self.set_drop_target(None, cx);
        cx.stop_active_drag(window);
        cx.stop_propagation();
        cx.notify();
        Some(source)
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
        source: &DragSource,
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
        let from = match source {
            DragSource::Group(id) => {
                let final_root = self.groups.iter().rfind(|group| group.parent_id.is_none());
                return (!self.move_pending && final_root.is_none_or(|group| group.id != *id))
                    .then_some(SessionDropTarget::Group(SessionGroupPlacement::Inside(
                        None,
                    )));
            }
            DragSource::Session(id) => id,
        };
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
        let Some(source) = self.drag_source.as_ref() else {
            return;
        };
        if !cx.has_active_drag() {
            return;
        }
        if let Some(target) = self.trailing_drop_target(source, position, cx) {
            log::debug!(
                "sidebar_drag_release_blank source={source:?} target={target:?} position={position:?}"
            );
            match (self.take_drag(window, cx), target) {
                (Some(DragSource::Session(id)), SessionDropTarget::Ungrouped) => {
                    self.move_session_to_folder(id, None, cx);
                }
                (Some(DragSource::Session(from)), SessionDropTarget::Reorder(id, _)) => {
                    self.move_session(&from, &id, cx);
                }
                (Some(DragSource::Group(id)), SessionDropTarget::Group(placement)) => {
                    self.move_group(id, placement, cx);
                }
                _ => {}
            }
        }
    }
}

impl SessionComponent {
    pub(super) fn group_placement_at(
        &self,
        from: &str,
        target_id: &str,
        position: Point<Pixels>,
        bounds: Bounds<Pixels>,
    ) -> Option<SessionGroupPlacement> {
        if self.move_pending || from == target_id {
            return None;
        }
        let target = self.groups.iter().find(|group| group.id == target_id)?;
        let edge = bounds.size.height / 4.;
        let placement = if position.y < bounds.top() + edge {
            SessionGroupPlacement::Beside {
                id: target_id.to_owned(),
                after: false,
            }
        } else if position.y >= bounds.bottom() - edge {
            SessionGroupPlacement::Beside {
                id: target_id.to_owned(),
                after: true,
            }
        } else {
            SessionGroupPlacement::Inside(Some(target_id.to_owned()))
        };
        let mut ancestor = match placement {
            SessionGroupPlacement::Inside(_) => Some(target_id),
            SessionGroupPlacement::Beside { .. } => target.parent_id.as_deref(),
        };
        for _ in 0..=self.groups.len() {
            let Some(id) = ancestor else {
                return Some(placement);
            };
            if id == from {
                break;
            }
            ancestor = self
                .groups
                .iter()
                .find(|group| group.id == id)?
                .parent_id
                .as_deref();
        }
        None
    }

    fn move_group(&mut self, id: String, placement: SessionGroupPlacement, cx: &mut Context<Self>) {
        self.move_pending = true;
        let application = APPLICATION.clone();
        cx.spawn(async move |this, cx| {
            let result = run_application(async move {
                application
                    .sessions
                    .place_session_group(id, placement)
                    .await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.move_pending = false;
                match result {
                    Ok(parent) => {
                        this.reveal_group(parent.as_deref(), cx);
                        this.refresh_sessions(cx);
                        cx.notify();
                    }
                    Err(error) => {
                        log::warn!("sidebar_group_move_failed error={error}");
                        this.set_error(anyhow!(error), cx);
                    }
                }
            });
        })
        .detach();
    }
}
