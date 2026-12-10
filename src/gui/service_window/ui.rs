use gpui_kit::component::{
    ActiveTheme, Disableable, ThemeColor,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputState},
    switch::Switch,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{ServicesOperationWindow, ServicesSection};

impl ServicesOperationWindow {
    pub(super) fn render_view(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        match self.active_section {
            ServicesSection::Mcp => self.mcp_section(cx).into_any_element(),
            ServicesSection::PortForward => self.port_forward_section(cx).into_any_element(),
            ServicesSection::HttpProxy => self.http_proxy_section(cx).into_any_element(),
            ServicesSection::PortTest => self.port_test_section(cx).into_any_element(),
            ServicesSection::SshServer => self.ssh_server_section(cx).into_any_element(),
            ServicesSection::Socks5Proxy => self.socks5_proxy_section(cx).into_any_element(),
        }
    }

    fn mcp_section(&self, cx: &Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_5()
            .child(self.section_heading(
                "MCP 服务",
                "MCP 服务监听本机所有网络接口；局域网客户端需使用本机 IP，建议启用 Token 验证。",
                cx,
            ))
            .child(self.mcp_panel(cx))
    }

    fn mcp_panel(&self, cx: &Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let service = cx.weak_entity();
        let token_service = cx.weak_entity();
        v_flex()
            .p_4()
            .gap_4()
            .rounded_xl()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box)
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("服务状态"),
                            )
                            .child(div().text_xs().text_color(colors.muted_foreground).child(
                                if self.mcp_busy {
                                    "重启中…"
                                } else if self.mcp_enabled {
                                    "应用启动时自动运行，开关会立即启停服务"
                                } else {
                                    "服务已关闭，开关会立即启停服务"
                                },
                            )),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded_full()
                                    .bg(if self.mcp_busy {
                                        colors.primary.opacity(0.12)
                                    } else if self.mcp_enabled {
                                        colors.success.opacity(0.12)
                                    } else {
                                        colors.muted.opacity(0.5)
                                    })
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if self.mcp_busy {
                                        colors.primary
                                    } else if self.mcp_enabled {
                                        colors.success
                                    } else {
                                        colors.muted_foreground
                                    })
                                    .child(if self.mcp_busy {
                                        "正在重启"
                                    } else if self.mcp_enabled {
                                        "运行中"
                                    } else {
                                        "已停止"
                                    }),
                            )
                            .child(
                                Switch::new("toggle-mcp-enabled")
                                    .checked(self.mcp_enabled)
                                    .disabled(self.mcp_busy)
                                    .accessibility_label("启用 MCP 服务")
                                    .on_click(move |enabled: &bool, _, app: &mut App| {
                                        let _ = service.update(app, |this, cx| {
                                            this.set_mcp_enabled(*enabled, cx);
                                        });
                                    }),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Token 验证"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child("开启后，访问 MCP 必须携带 Authorization Bearer Token"),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded_full()
                                    .bg(if self.mcp_token_enabled {
                                        colors.success.opacity(0.12)
                                    } else {
                                        colors.muted.opacity(0.5)
                                    })
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if self.mcp_token_enabled {
                                        colors.success
                                    } else {
                                        colors.muted_foreground
                                    })
                                    .child(if self.mcp_token_enabled {
                                        "已启用"
                                    } else {
                                        "未启用"
                                    }),
                            )
                            .child(
                                Switch::new("toggle-mcp-token-enabled")
                                    .checked(self.mcp_token_enabled)
                                    .disabled(self.mcp_busy)
                                    .accessibility_label("启用 Token 验证")
                                    .on_click(move |enabled: &bool, _, app: &mut App| {
                                        let _ = token_service.update(app, |this, cx| {
                                            this.set_mcp_token_enabled(*enabled, cx);
                                        });
                                    }),
                            ),
                    ),
            )
            .child(Self::fixed_listener_field("监听范围", colors))
            .child(Self::mcp_field("Port", &self.mcp_port, colors))
            .child(self.mcp_token_field(cx))
            .when(!self.mcp_token_enabled, |this| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(colors.danger_foreground)
                        .child("Token 验证未启用，局域网内可访问本机的设备能够调用 MCP 服务。"),
                )
            })
            .child(
                h_flex().justify_end().pt_2().child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("copy-mcp-config")
                                .outline()
                                .label("复制 MCP 配置")
                                .disabled(self.mcp_busy)
                                .on_click(cx.listener(Self::copy_mcp_config)),
                        )
                        .child(
                            Button::new("apply-mcp-settings")
                                .primary()
                                .label(if self.mcp_busy {
                                    "重启中…"
                                } else {
                                    "保存并重启服务"
                                })
                                .disabled(self.mcp_busy)
                                .on_click(cx.listener(Self::apply_mcp_settings)),
                        ),
                ),
            )
            .when_some(self.mcp_error.clone(), |this, error| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(colors.danger_foreground)
                        .child(error),
                )
            })
    }

    pub(super) fn mcp_field(
        label: &'static str,
        input: &Entity<InputState>,
        colors: ThemeColor,
    ) -> Div {
        h_flex()
            .w_full()
            .h(px(38.))
            .gap_2()
            .items_center()
            .child(
                div()
                    .w(px(80.))
                    .flex_shrink_0()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.muted_foreground)
                    .child(label),
            )
            .child(div().flex_1().child(Input::new(input)))
    }

    pub(super) fn fixed_listener_field(label: &'static str, colors: ThemeColor) -> Div {
        h_flex()
            .w_full()
            .h(px(34.))
            .gap_2()
            .items_center()
            .child(
                div()
                    .w(px(80.))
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
                    .text_color(colors.muted_foreground)
                    .child("所有网络接口（0.0.0.0）"),
            )
    }

    fn mcp_token_field(&self, cx: &Context<Self>) -> Div {
        let colors = cx.theme().colors;
        h_flex()
            .w_full()
            .h(px(38.))
            .gap_2()
            .items_center()
            .child(
                div()
                    .w(px(80.))
                    .flex_shrink_0()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.muted_foreground)
                    .child("Token"),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(30.))
                    .px_2()
                    .flex()
                    .items_center()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().group_box)
                    .text_xs()
                    .text_color(colors.foreground)
                    .truncate()
                    .child(self.mcp_token.clone()),
            )
            .child(
                Button::new("generate-mcp-token")
                    .outline()
                    .label("随机生成")
                    .disabled(self.mcp_busy)
                    .on_click(cx.listener(Self::generate_mcp_token)),
            )
            .child(
                Button::new("copy-mcp-token")
                    .outline()
                    .label("复制")
                    .on_click(cx.listener(Self::copy_mcp_token)),
            )
    }

    pub(super) fn section_heading(
        &self,
        title: &'static str,
        description: &'static str,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        v_flex()
            .gap_1()
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(description),
            )
    }
}
