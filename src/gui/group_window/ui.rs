use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, IconName, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::Input,
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};

use crate::gui::component::session_tree::{group_rows, indent};

use super::{GroupEditWindow, GroupWindow};

impl GroupWindow {
    pub(super) fn render_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let moving_session = self.session.is_some();
        let tree = v_flex()
            .id("session-group-tree")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .border_1()
            .border_color(colors.border)
            .rounded_md()
            .bg(colors.sidebar)
            .child(self.destination_row(
                None,
                if moving_session {
                    "根目录（未分组）"
                } else {
                    "根目录"
                },
                0,
                cx,
            ))
            .children(group_rows(&self.groups).into_iter().map(|(group, depth)| {
                self.destination_row(Some(&group.id), &group.name, depth + 1, cx)
            }));

        let has_name = !self.name.read(cx).value().trim().is_empty();
        v_flex()
            .size_full()
            .p_4()
            .gap_3()
            .bg(colors.background)
            .text_color(colors.foreground)
            .child(div().text_sm().truncate().child(match &self.session {
                Some(session) if session.name.trim().is_empty() => {
                    format!("会话：{}", session.host)
                }
                Some(session) => format!("会话：{}", session.name),
                None => "选择分组位置".to_owned(),
            }))
            .child(tree)
            .child(
                v_flex()
                    .gap_1()
                    .child(div().text_sm().child(if moving_session {
                        "在所选位置新建分组"
                    } else {
                        "分组名称"
                    }))
                    .child(Input::new(&self.name)),
            )
            .when_some(self.error.clone(), |this, error| {
                this.child(div().text_sm().text_color(colors.danger).child(error))
            })
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("cancel-group-change")
                            .ghost()
                            .label("取消")
                            .disabled(self.busy)
                            .on_click(|_, window, _| window.remove_window()),
                    )
                    .when_some(self.session.as_ref(), |row, session| {
                        row.child(
                            Button::new("move-session-existing")
                                .outline()
                                .label("移动")
                                .disabled(self.busy || self.selected == session.group_id)
                                .on_click(cx.listener(Self::move_existing)),
                        )
                    })
                    .child(
                        Button::new("create-session-group")
                            .primary()
                            .label(if moving_session {
                                "新建并移动"
                            } else {
                                "新建分组"
                            })
                            .disabled(self.busy || !has_name)
                            .on_click(cx.listener(Self::create_group)),
                    ),
            )
    }

    fn destination_row(
        &self,
        id: Option<&str>,
        name: &str,
        depth: usize,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors;
        let id = id.map(str::to_owned);
        let selected = self.selected == id;
        Button::new(format!("group-target-{}", id.as_deref().unwrap_or("root")))
            .ghost()
            .disabled(self.busy)
            .w_full()
            .justify_start()
            .pl(indent(depth))
            .when(selected, |button| button.bg(colors.list_active))
            .child(Icon::new(IconName::Folder).small())
            .child(div().min_w_0().truncate().child(name.to_owned()))
            .when(selected, |button| {
                button.child(Icon::new(IconName::Check).small())
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = id.clone();
                this.error = None;
                cx.notify();
            }))
    }
}

impl GroupEditWindow {
    pub(super) fn render_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let body = if let Some(input) = &self.input {
            v_flex()
                .gap_1()
                .child(div().text_sm().child("分组名称"))
                .child(Input::new(input))
        } else {
            v_flex()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .truncate()
                        .child(format!("删除「{}」？", self.group.name)),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(colors.muted_foreground)
                        .child("其中的会话和子分组会移到上一级。"),
                )
        };
        let submit = Button::new("confirm-group-edit")
            .disabled(!self.can_submit(cx))
            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)));
        v_flex()
            .size_full()
            .p_4()
            .gap_3()
            .bg(colors.background)
            .text_color(colors.foreground)
            .child(body)
            .when_some(self.error.clone(), |view, error| {
                view.child(div().text_sm().text_color(colors.danger).child(error))
            })
            .child(
                h_flex()
                    .mt_auto()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("cancel-group-edit")
                            .ghost()
                            .label("取消")
                            .disabled(self.busy)
                            .on_click(|_, window, _| window.remove_window()),
                    )
                    .child(if self.input.is_some() {
                        submit.primary().label("保存")
                    } else {
                        submit.danger().label("删除")
                    }),
            )
    }
}
