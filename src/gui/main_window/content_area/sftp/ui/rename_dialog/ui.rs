use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        h_flex,
        input::Input,
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};

use super::RenameDialog;

impl RenameDialog {
    pub(super) fn render_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        v_flex()
            .size_full()
            .p_4()
            .gap_3()
            .bg(colors.background)
            .text_color(colors.foreground)
            .child(
                v_flex()
                    .gap_1()
                    .child(div().text_sm().child("新名称"))
                    .child(Input::new(&self.input).disabled(self.busy)),
            )
            .when_some(self.error.clone(), |view, error| {
                view.child(div().text_sm().text_color(colors.danger).child(error))
            })
            .child(
                h_flex()
                    .mt_auto()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("sftp-rename-cancel")
                            .ghost()
                            .label("取消")
                            .disabled(self.busy)
                            .on_click(|_, window, _| window.remove_window()),
                    )
                    .child(
                        Button::new("sftp-rename-confirm")
                            .primary()
                            .label(if self.busy {
                                "重命名中…"
                            } else {
                                "重命名"
                            })
                            .disabled(!self.can_submit(cx))
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
    }
}
