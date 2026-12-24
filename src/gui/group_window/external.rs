use std::rc::Rc;

use gpui_kit::{component::Root, *};

use crate::{
    application::session::model::SessionSummary, domain::session::SessionGroup,
    gui::component::window::window_center_options,
};

use super::{GroupEditKind, GroupEditWindow, GroupWindow};

pub(in crate::gui) fn open(
    session: Option<SessionSummary>,
    groups: Vec<SessionGroup>,
    on_changed: impl Fn(&mut App, Option<&str>, Option<&str>) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Task<anyhow::Result<WindowHandle<Root>>> {
    let mut options = window_center_options(window, size(px(480.), px(510.)), size(px(400.), px(360.)));
    options.titlebar = Some(TitlebarOptions {
        title: Some(
            if session.is_some() {
                "移动到分组"
            } else {
                "新建分组"
            }
            .into(),
        ),
        ..Default::default()
    });
    options.is_minimizable = false;
    cx.open_window(options, move |window, cx| {
        window.on_window_should_close(cx, |window, _| {
            window.remove_window();
            false
        });
        let form = cx.new(|cx| GroupWindow::new(session, groups, Rc::new(on_changed), window, cx));
        cx.new(|cx| Root::new(form, window, cx))
    })
}

pub(in crate::gui) fn open_edit(
    group: SessionGroup,
    kind: GroupEditKind,
    on_changed: impl Fn(&mut App, Option<&str>) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Task<anyhow::Result<WindowHandle<Root>>> {
    let mut options = window_center_options(window, size(px(450.), px(245.)), size(px(380.), px(220.)));
    options.titlebar = Some(TitlebarOptions {
        title: Some(
            match kind {
                GroupEditKind::Rename => "重命名分组",
                GroupEditKind::Delete => "删除分组",
            }
            .into(),
        ),
        ..Default::default()
    });
    options.is_minimizable = false;
    cx.open_window(options, move |window, cx| {
        let form = cx.new(|cx| GroupEditWindow::new(group, kind, on_changed, window, cx));
        let dialog = form.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            if dialog.upgrade().is_none_or(|dialog| !dialog.read(cx).busy) {
                window.remove_window();
            }
            false
        });
        cx.new(|cx| Root::new(form, window, cx))
    })
}
