use super::{
    CloseSshTunnel, ConnectSession, ConnectSftpSession, CopySessionName, DeleteGroup,
    DeleteSession, DragSource, DraggedSidebarItem, EditSession, MoveToGroup, OpenSshTunnel,
    RenameGroup, SessionComponent, SessionDropTarget, tree::SidebarRow,
};
use crate::domain::session::{ConnectionProtocol, SessionGroup, SessionGroupPlacement};
use crate::gui::component::session_tree::indent;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::ContextMenuExt;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

impl SessionComponent {
    pub(super) fn render_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let component_colors = cx.theme().colors;
        let ui_colors = cx.theme().colors;
        let rows = self.visible_rows(cx);
        let dragging_group = matches!(self.drag_source, Some(DragSource::Group(_)));
        let root_drop_active = self.drop_target
            == Some(SessionDropTarget::Group(SessionGroupPlacement::Inside(
                None,
            )));
        let session_content = if self.sessions.is_empty() && self.groups.is_empty() {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_2()
                .px_4()
                .text_center()
                .child(
                    Icon::new(IconName::SquareTerminal)
                        .large()
                        .text_color(component_colors.muted_foreground),
                )
                .into_any_element()
        } else if rows.is_empty() {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_2()
                .px_4()
                .text_center()
                .child(
                    Icon::new(IconName::Search)
                        .large()
                        .text_color(component_colors.muted_foreground),
                )
                .child(
                    div()
                        .mt_1()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child("没有匹配的会话"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(component_colors.muted_foreground)
                        .child("试试其他分组名、主机名或用户名。"),
                )
                .into_any_element()
        } else {
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .child(
                    v_flex()
                        .id("session-list")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .children(rows.into_iter().map(|row| match row {
                            SidebarRow::Group(group, depth, expanded) => {
                                self.group_row(group, depth, expanded, cx)
                            }
                            SidebarRow::Session(session, depth) => {
                                self.session_row(session, depth, cx)
                            }
                        }))
                        .child(
                            div()
                                .h(if dragging_group { px(32.) } else { px(12.) })
                                .w_full()
                                .flex_shrink_0()
                                .when(
                                    self.drop_target == Some(SessionDropTarget::Ungrouped),
                                    |row| {
                                        row.child(
                                            div().h(px(3.)).w_full().bg(component_colors.primary),
                                        )
                                    },
                                )
                                .when(dragging_group, |row| {
                                    row.flex()
                                        .items_center()
                                        .px_3()
                                        .text_xs()
                                        .text_color(component_colors.muted_foreground)
                                        .when(root_drop_active, |row| {
                                            row.bg(component_colors.primary.opacity(0.16))
                                                .text_color(component_colors.primary)
                                        })
                                        .child("拖到这里移至顶层末尾")
                                }),
                        ),
                )
                .child(Scrollbar::vertical(&self.scroll).viewport_from_layout())
                .into_any_element()
        };
        v_flex()
            .relative()
            .on_action(cx.listener(Self::create_active_session))
            .on_action(cx.listener(Self::create_active_sftp_session))
            .on_action(cx.listener(Self::open_ssh_tunnel))
            .on_action(cx.listener(Self::close_ssh_tunnel))
            .on_action(cx.listener(Self::copy_session_name))
            .on_action(cx.listener(Self::edit_session))
            .on_action(cx.listener(Self::move_to_group))
            .on_action(cx.listener(Self::rename_group))
            .on_action(cx.listener(Self::delete_group))
            .on_action(cx.listener(Self::delete_session))
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<DraggedSidebarItem>, _, cx| {
                    if !event.bounds.contains(&event.event.position)
                        || !this.scroll.bounds().contains(&event.event.position)
                    {
                        this.set_drop_target(None, cx);
                    } else if event.drag(cx).owner == cx.entity_id() {
                        let target = this.trailing_drop_target(
                            &event.drag(cx).source,
                            event.event.position,
                            cx,
                        );
                        if target.is_some()
                            || this.drop_target == Some(SessionDropTarget::Ungrouped)
                            || this.drop_target
                                == Some(SessionDropTarget::Group(SessionGroupPlacement::Inside(
                                    None,
                                )))
                        {
                            this.set_drop_target(target, cx);
                        }
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.clear_drag(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.clear_drag(cx)),
            )
            .h_full()
            .w_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().sidebar)
            .text_color(ui_colors.foreground)
            .child(
                h_flex()
                    .h(px(48.))
                    .px_4()
                    .justify_between()
                    .border_b_1()
                    .border_color(component_colors.sidebar_border)
                    .bg(cx.theme().group_box)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("会话"),
                    )
                    .child(
                        Button::new("new-sidebar-session-group")
                            .ghost()
                            .small()
                            .icon(IconName::Folder)
                            .label("新建分组")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_group_window(None, window, cx);
                            })),
                    ),
            )
            .child(
                h_flex()
                    .h(px(42.))
                    .px_3()
                    .py_2()
                    .child(Input::new(&self.search_input).small().cleanable(true)),
            )
            .when_some(self.core_err.as_ref(), |this, error| {
                this.child(
                    div()
                        .m_2()
                        .p_2()
                        .rounded_md()
                        .bg(component_colors.danger)
                        .text_xs()
                        .text_color(component_colors.danger_foreground)
                        .child(error.to_string()),
                )
            })
            .child(session_content)
            .child(self.container_drop_surface(cx))
    }

    fn container_drop_surface(&self, cx: &Context<Self>) -> impl IntoElement {
        let owner = cx.entity();
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                        return;
                    }
                    let this = owner.read(cx);
                    if this.drag_source.is_some() {
                        let rows = this.sessions.iter().map(|session| session.id.as_str()).collect::<Vec<_>>();
                        log::debug!("session_drag_release_container source={:?} target={:?} active={} position={:?} bounds={bounds:?} inside={} scroll={:?} order={rows:?}", this.drag_source, this.drop_target, cx.has_active_drag(), event.position, bounds.contains(&event.position), this.scroll.offset());
                        log::debug!("session_drag_release_projection scroll_bounds={:?} item_bounds={:?}", this.scroll.bounds(), (0..this.scroll.children_count()).filter_map(|index| this.scroll.bounds_for_item(index)).collect::<Vec<_>>());
                    }
                    owner.update(cx, |this, cx| this.finish_drag_in_blank(event.position, window, cx));
                });
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    fn drop_surface(
        &self,
        target_id: String,
        finish_drag: impl Fn(
            &mut Self,
            &str,
            Point<Pixels>,
            Bounds<Pixels>,
            &mut Window,
            &mut Context<Self>,
        ) + Copy
        + 'static,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let owner = cx.entity();
        // Match release against the same visible rectangle used while dragging.
        // Capture runs before child controls can consume the mouse-up event.
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let raw_bounds = bounds;
                let clip = window.content_mask().bounds;
                let bounds = bounds.intersect(&clip);
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        let this = owner.read(cx);
                        if this.drag_source.is_some() {
                            log::debug!("session_drag_release_row source={:?} target={} position={:?} raw_bounds={raw_bounds:?} clip={clip:?} visible_bounds={bounds:?} hit={} active={}", this.drag_source, target_id, event.position, bounds.contains(&event.position), cx.has_active_drag());
                        }
                    }
                    if phase == DispatchPhase::Capture
                        && event.button == MouseButton::Left
                        && bounds.contains(&event.position)
                    {
                        owner.update(cx, |this, cx| {
                            finish_drag(this, &target_id, event.position, raw_bounds, window, cx)
                        });
                    }
                });
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    fn group_row(
        &self,
        group: &SessionGroup,
        depth: usize,
        expanded: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = group.id.clone();
        let click_id = id.clone();
        let hover_id = id.clone();
        let drop_id = id.clone();
        let menu_id = id.clone();
        let sidebar = cx.entity();
        let drag_owner = sidebar.clone();
        let colors = cx.theme().colors;
        let nested_drop = matches!(
            &self.drop_target,
            Some(SessionDropTarget::Group(SessionGroupPlacement::Inside(Some(target)))) if target == &id
        );
        let drop_side = match &self.drop_target {
            Some(SessionDropTarget::Group(SessionGroupPlacement::Beside { id: target, after }))
                if target == &id =>
            {
                Some(*after)
            }
            _ => None,
        };
        let drag = DraggedSidebarItem {
            owner: cx.entity_id(),
            source: DragSource::Group(id.clone()),
            name: group.name.clone(),
            subtitle: None,
        };
        h_flex()
            .id(format!("session-group-{id}"))
            .relative()
            .h(px(34.))
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .pl(indent(depth))
            .pr_3()
            .gap_2()
            .cursor_grab()
            .hover(move |style| style.bg(colors.list_hover))
            .when(nested_drop, |row| {
                row.bg(colors.primary.opacity(0.16))
                    .hover(move |style| style.bg(colors.primary.opacity(0.16)))
            })
            .when_some(drop_side, |row, after| {
                row.child(
                    div()
                        .absolute()
                        .left(indent(depth))
                        .right_0()
                        .h(px(3.))
                        .bg(colors.primary)
                        .when(after, |line| line.bottom_0())
                        .when(!after, |line| line.top_0()),
                )
            })
            .can_drop(move |drag, _, cx| {
                drag.downcast_ref::<DraggedSidebarItem>()
                    .is_some_and(|drag| {
                        drag.owner == sidebar.entity_id()
                            && matches!(&drag.source, DragSource::Session(id)
                            if sidebar.read(cx).can_drop_in_group(id, Some(&drop_id)))
                    })
            })
            .drag_over::<DraggedSidebarItem>(move |style, _, _, _| {
                style.bg(colors.primary.opacity(0.16))
            })
            .on_drag_move(cx.listener(
                move |this, event: &DragMoveEvent<DraggedSidebarItem>, _, cx| {
                    let drag = event.drag(cx);
                    let position = event.event.position;
                    if drag.owner == cx.entity_id()
                        && event
                            .bounds
                            .intersect(&this.scroll.bounds())
                            .contains(&position)
                    {
                        let target = match &drag.source {
                            DragSource::Group(from) => this
                                .group_placement_at(from, &hover_id, position, event.bounds)
                                .map(SessionDropTarget::Group),
                            DragSource::Session(_) => None,
                        };
                        this.set_drop_target(target, cx);
                    }
                },
            ))
            .child(
                Icon::new(if expanded {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .small(),
            )
            .child(
                Icon::new(if expanded {
                    IconName::FolderOpen
                } else {
                    IconName::Folder
                })
                .small(),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .child(group.name.clone()),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_group(&click_id, cx);
            }))
            .on_drag(drag, move |drag, _, _, cx| {
                drag_owner.update(cx, |this, cx| {
                    this.drag_source = Some(drag.source.clone());
                    cx.notify();
                });
                cx.new(|_| drag.clone())
            })
            .child(self.drop_surface(id, Self::finish_drag_on_group, cx))
            .context_menu(move |menu, _, _| {
                menu.menu_with_icon(
                    "重命名",
                    IconName::Settings2,
                    Box::new(RenameGroup(menu_id.clone())),
                )
                .menu_with_icon(
                    "删除分组",
                    IconName::CircleX,
                    Box::new(DeleteGroup(menu_id.clone())),
                )
            })
            .into_any_element()
    }

    fn session_row(
        &self,
        session: &crate::application::session::model::SessionSummary,
        depth: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors;
        let display_name = Self::session_display_name(session);
        let session_id = session.id.clone();
        let drag_owner = cx.entity();
        let hover_id = session.id.clone();
        let drop_side = match &self.drop_target {
            Some(SessionDropTarget::Reorder(id, after)) if id == &session.id => Some(*after),
            _ => None,
        };
        let accent = cx.theme().primary;
        let menu_id = session.id.clone();
        let protocol = session.connection_protocol;
        let configured = session.ssh_tunnel_configured;
        let active = session.ssh_tunnel_active;
        let drag = DraggedSidebarItem {
            owner: cx.entity_id(),
            source: DragSource::Session(session.id.clone()),
            name: display_name.clone(),
            subtitle: Some(format!(
                "{}@{}:{}",
                session.username, session.host, session.port
            )),
        };
        h_flex()
            .id(format!("session-row-{}", session.id))
            .relative()
            .h(px(58.))
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .pl(indent(depth) + if depth > 0 { px(8.) } else { px(0.) })
            .pr_3()
            .gap_3()
            .cursor_grab()
            .bg(if self.selected_id.as_ref() == Some(&session.id) {
                colors.list_active
            } else {
                Hsla::transparent_black()
            })
            .hover(move |style| style.bg(colors.list_hover))
            .child(
                div()
                    .size(px(30.))
                    .flex_shrink_0()
                    .rounded_lg()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(cx.theme().sidebar_accent)
                    .text_color(cx.theme().sidebar_accent_foreground)
                    .child(IconName::SquareTerminal),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .overflow_hidden()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.foreground)
                            .truncate()
                            .child(display_name),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(format!(
                                "{}@{}:{}",
                                session.username, session.host, session.port
                            )),
                    ),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.selected_id = Some(session_id.clone());
                    if event.click_count == 2 {
                        this.create_active_session_by_id(&session_id, cx);
                    }
                    cx.notify();
                }),
            )
            .when_some(drop_side, |row, after| {
                row.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .h(px(3.))
                        .bg(accent)
                        .when(after, |line| line.bottom_0())
                        .when(!after, |line| line.top_0()),
                )
            })
            .on_drag_move(cx.listener(
                move |this, event: &DragMoveEvent<DraggedSidebarItem>, _, cx| {
                    let drag = event.drag(cx);
                    if drag.owner == cx.entity_id() && event.bounds.contains(&event.event.position)
                    {
                        let target = match &drag.source {
                            DragSource::Session(id) => this.reorder_drop_target(id, &hover_id),
                            DragSource::Group(_) => None,
                        };
                        this.set_drop_target(target, cx);
                    }
                },
            ))
            .on_drag(drag, move |drag, offset, window, cx| {
                log::debug!(
                    "session_drag_start source={:?} position={:?} offset={offset:?} scale={}",
                    drag.source,
                    window.mouse_position(),
                    window.scale_factor()
                );
                drag_owner.update(cx, |this, cx| {
                    this.drag_source = Some(drag.source.clone());
                    cx.notify();
                });
                cx.new(|_| drag.clone())
            })
            .child(self.drop_surface(
                session.id.clone(),
                |this, id, _, _, window, cx| this.finish_drag_on(id, window, cx),
                cx,
            ))
            .context_menu(move |menu, _, _| {
                let session_id = menu_id.clone();
                let menu = match Some((protocol, configured, active)) {
                    Some((ConnectionProtocol::SshAndSftp, configured, active)) => {
                        let menu = menu
                            .menu_with_icon(
                                "打开 SSH",
                                IconName::SquareTerminal,
                                Box::new(ConnectSession(session_id.clone())),
                            )
                            .menu_with_icon(
                                "打开 SFTP",
                                IconName::FolderOpen,
                                Box::new(ConnectSftpSession(session_id.clone())),
                            );
                        if configured && active {
                            menu.menu_with_icon(
                                "关闭 SSH 隧道",
                                IconName::Settings2,
                                Box::new(CloseSshTunnel(session_id.clone())),
                            )
                        } else if configured {
                            menu.menu_with_icon(
                                "打开 SSH 隧道",
                                IconName::Settings2,
                                Box::new(OpenSshTunnel(session_id.clone())),
                            )
                        } else {
                            menu
                        }
                    }
                    Some((ConnectionProtocol::Ftp | ConnectionProtocol::Ftps, _, _)) => menu
                        .menu_with_icon(
                            format!("打开 {}", protocol.as_str()),
                            IconName::FolderOpen,
                            Box::new(ConnectSftpSession(session_id.clone())),
                        ),
                    Some((
                        ConnectionProtocol::Mysql
                        | ConnectionProtocol::Pgsql
                        | ConnectionProtocol::Redis,
                        _,
                        _,
                    ))
                    | None => menu,
                };
                menu.menu_with_icon(
                    "复制会话名称",
                    IconName::Copy,
                    Box::new(CopySessionName(session_id.clone())),
                )
                .menu_with_icon(
                    "编辑",
                    IconName::Settings2,
                    Box::new(EditSession(session_id.clone())),
                )
                .menu_with_icon(
                    "移动到分组",
                    IconName::Folder,
                    Box::new(MoveToGroup(session_id.clone())),
                )
                .menu_with_icon(
                    "删除",
                    IconName::CircleX,
                    Box::new(DeleteSession(session_id)),
                )
            })
            .into_any_element()
    }
}

impl DraggedSidebarItem {
    pub(super) fn render_preview(&self, cx: &mut Context<Self>) -> AnyElement {
        h_flex()
            .h(if self.subtitle.is_some() {
                px(58.)
            } else {
                px(38.)
            })
            .px_3()
            .gap_3()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().sidebar)
            .shadow_lg()
            .opacity(0.85)
            .child(
                div()
                    .size(px(30.))
                    .rounded_lg()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(cx.theme().sidebar_accent)
                    .text_color(cx.theme().sidebar_accent_foreground)
                    .child(match self.source {
                        DragSource::Session(_) => IconName::SquareTerminal,
                        DragSource::Group(_) => IconName::Folder,
                    }),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().colors.foreground)
                            .child(self.name.clone()),
                    )
                    .when_some(self.subtitle.clone(), |content, subtitle| {
                        content.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(subtitle),
                        )
                    }),
            )
            .into_any_element()
    }
}
