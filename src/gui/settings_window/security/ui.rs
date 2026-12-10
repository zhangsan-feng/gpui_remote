use gpui_kit::component::{
    ActiveTheme, Disableable, ThemeColor,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputContentType, InputState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::domain::security::VaultProtectionMode;

use super::SecuritySettingsPanel;

impl SecuritySettingsPanel {
    pub(super) fn render_view(&self, cx: &Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        v_flex()
            .gap_5()
            .child(self.heading(cx))
            .child(self.status_card(cx))
            .when_some(self.notice.clone(), |this, notice| {
                this.child(
                    div()
                        .p_3()
                        .rounded_lg()
                        .border_1()
                        .border_color(colors.success.opacity(0.35))
                        .bg(colors.success.opacity(0.08))
                        .text_xs()
                        .text_color(colors.success)
                        .child(notice),
                )
            })
            .when_some(self.error.clone(), |this, error| {
                this.child(
                    div()
                        .p_3()
                        .rounded_lg()
                        .border_1()
                        .border_color(colors.danger.opacity(0.35))
                        .bg(colors.danger.opacity(0.08))
                        .text_xs()
                        .text_color(colors.danger_foreground)
                        .child(error),
                )
            })
            .when(
                self.status.mode == VaultProtectionMode::MasterPassword && self.status.locked,
                |this| this.child(self.unlock_card(cx)),
            )
            .when(self.status.mode == VaultProtectionMode::OsKeyStore, |this| {
                this.child(self.enable_master_card(cx))
            })
            .when(
                self.status.mode == VaultProtectionMode::MasterPassword && !self.status.locked,
                |this| {
                    this.child(self.change_master_card(cx))
                        .child(self.disable_master_card(cx))
                },
            )
    }

    fn heading(&self, cx: &Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_1()
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("凭据与安全"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("采用信封加密（AES-256-GCM 字段加密）保护所有会话、代理与本地服务密码；默认使用系统凭据隔离，可选开启主密码锁。"),
            )
    }

    fn status_card(&self, cx: &Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let locked = self.status.locked;
        v_flex()
            .p_4()
            .gap_3()
            .rounded_xl()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box)
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("凭据库保护状态"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(self.status.mode.label()),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded_full()
                                    .bg(if locked {
                                        colors.danger.opacity(0.12)
                                    } else {
                                        colors.success.opacity(0.12)
                                    })
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if locked {
                                        colors.danger_foreground
                                    } else {
                                        colors.success
                                    })
                                    .child(if locked { "已锁定" } else { "已解锁" }),
                            )
                            .when(
                                self.status.mode == VaultProtectionMode::MasterPassword && !locked,
                                |this| {
                                    this.child(
                                        Button::new("vault-lock-now")
                                            .outline()
                                            .label("立即锁定")
                                            .disabled(self.busy)
                                            .on_click(cx.listener(Self::lock)),
                                    )
                                },
                            ),
                    ),
            )
            .child(Self::info_row("数据加密算法", "AES-256-GCM（随机 96-bit Nonce，字段级加密）", colors))
            .child(Self::info_row("系统密钥后端", self.status.protection_backend, colors))
    }

    fn unlock_card(&self, cx: &Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        v_flex()
            .p_4()
            .gap_3()
            .rounded_xl()
            .border_1()
            .border_color(colors.primary.opacity(0.45))
            .bg(cx.theme().group_box)
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("解锁凭据库"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child("当前处于主密码锁定状态，请输入主密码以解密会话、代理与同步凭据。"),
            )
            .child(Self::password_row("主密码", &self.unlock_password, self.busy, colors))
            .child(
                h_flex().justify_end().pt_1().child(
                    Button::new("vault-unlock-btn")
                        .primary()
                        .label(if self.busy { "解锁中…" } else { "解锁凭据库" })
                        .disabled(self.busy)
                        .on_click(cx.listener(Self::unlock)),
                ),
            )
    }

    fn enable_master_card(&self, cx: &Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        v_flex()
            .p_4()
            .gap_3()
            .rounded_xl()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box)
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("启用主密码保护（可选）"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child("开启后将使用 Argon2id 从主密码派生保护密钥（KEK）包裹数据密钥，进一步防止同系统恶意软件静默读取；请妥善保管主密码，忘记无法找回。"),
            )
            .child(Self::password_row("新主密码", &self.new_password, self.busy, colors))
            .child(Self::password_row("确认密码", &self.confirm_password, self.busy, colors))
            .child(
                h_flex().justify_end().pt_1().child(
                    Button::new("vault-enable-master-btn")
                        .primary()
                        .label(if self.busy { "处理中…" } else { "启用主密码保护" })
                        .disabled(self.busy)
                        .on_click(cx.listener(Self::enable_master_password)),
                ),
            )
    }

    fn change_master_card(&self, cx: &Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        v_flex()
            .p_4()
            .gap_3()
            .rounded_xl()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box)
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("修改主密码"),
            )
            .child(Self::password_row(
                "当前密码",
                &self.current_password,
                self.busy,
                colors,
            ))
            .child(Self::password_row("新主密码", &self.new_password, self.busy, colors))
            .child(Self::password_row("确认密码", &self.confirm_password, self.busy, colors))
            .child(
                h_flex().justify_end().pt_1().child(
                    Button::new("vault-change-master-btn")
                        .primary()
                        .label(if self.busy { "保存中…" } else { "更新主密码" })
                        .disabled(self.busy)
                        .on_click(cx.listener(Self::change_master_password)),
                ),
            )
    }

    fn disable_master_card(&self, cx: &Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        v_flex()
            .p_4()
            .gap_3()
            .rounded_xl()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box)
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("关闭主密码保护"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child("关闭后所有凭据仍保持 AES-256-GCM 加密落盘，数据密钥交回系统凭据库无感托管。"),
            )
            .child(Self::password_row(
                "当前密码",
                &self.disable_password,
                self.busy,
                colors,
            ))
            .child(
                h_flex().justify_end().pt_1().child(
                    Button::new("vault-disable-master-btn")
                        .outline()
                        .label(if self.busy { "切换中…" } else { "切换回系统凭据保护" })
                        .disabled(self.busy)
                        .on_click(cx.listener(Self::disable_master_password)),
                ),
            )
    }

    fn info_row(label: &'static str, value: &'static str, colors: ThemeColor) -> Div {
        h_flex()
            .w_full()
            .h(px(28.))
            .gap_2()
            .items_center()
            .child(
                div()
                    .w(px(96.))
                    .flex_shrink_0()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.muted_foreground)
                    .child(label),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(colors.foreground)
                    .child(value),
            )
    }

    fn password_row(
        label: &'static str,
        input: &Entity<InputState>,
        disabled: bool,
        colors: ThemeColor,
    ) -> Div {
        h_flex()
            .w_full()
            .h(px(38.))
            .gap_2()
            .items_center()
            .child(
                div()
                    .w(px(96.))
                    .flex_shrink_0()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.muted_foreground)
                    .child(label),
            )
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(input)
                        .disabled(disabled)
                        .content_type(InputContentType::Password),
                ),
            )
    }
}
