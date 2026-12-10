mod core;
mod external;
mod ui;

use std::rc::Rc;

use gpui_kit::{
    component::input::{InputEvent, InputState},
    *,
};

use crate::{application::session::model::SessionSummary, domain::session::SessionGroup};

pub(super) use external::{open, open_edit};

type GroupChangeCallback = dyn Fn(&mut App, Option<&str>, Option<&str>);

struct GroupWindow {
    session: Option<SessionSummary>,
    groups: Vec<SessionGroup>,
    on_changed: Rc<GroupChangeCallback>,
    selected: Option<String>,
    name: Entity<InputState>,
    busy: bool,
    error: Option<String>,
}

impl GroupWindow {
    fn new(
        session: Option<SessionSummary>,
        groups: Vec<SessionGroup>,
        on_changed: Rc<GroupChangeCallback>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let selected = session
            .as_ref()
            .and_then(|session| session.group_id.clone());
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("新分组名称"));
        cx.subscribe(&name, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        Self {
            session,
            groups,
            on_changed,
            selected,
            name,
            busy: false,
            error: None,
        }
    }
}

impl Render for GroupWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_view(cx)
    }
}

#[derive(Clone, Copy)]
pub(in crate::gui) enum GroupEditKind {
    Rename,
    Delete,
}

struct GroupEditWindow {
    group: SessionGroup,
    input: Option<Entity<InputState>>,
    on_changed: Rc<dyn Fn(&mut App, Option<&str>)>,
    busy: bool,
    error: Option<String>,
}

impl GroupEditWindow {
    fn new(
        group: SessionGroup,
        kind: GroupEditKind,
        on_changed: impl Fn(&mut App, Option<&str>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = match kind {
            GroupEditKind::Rename => {
                let input =
                    cx.new(|cx| InputState::new(window, cx).default_value(group.name.clone()));
                cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
                    InputEvent::Change => {
                        this.error = None;
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => this.submit(window, cx),
                    _ => {}
                })
                .detach();
                input.update(cx, |input, cx| {
                    input.select_all(window, cx);
                    input.focus(window, cx);
                });
                Some(input)
            }
            GroupEditKind::Delete => None,
        };
        Self {
            group,
            input,
            on_changed: Rc::new(on_changed),
            busy: false,
            error: None,
        }
    }
}

impl Render for GroupEditWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_view(cx)
    }
}
