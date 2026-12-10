use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, IconName, Sizable, ThemeColor,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputContentType, InputState},
    switch::Switch,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::LanSyncSettingsPanel;

impl LanSyncSettingsPanel {
    pub(super) fn render_view(&self, cx: &Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let status = crate::data_context::DATA_CONTEXT.lan_sync();
        v_flex()
            .gap_5()
            .child(self.heading(cx))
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
            .when_some(
                self.error.clone().or_else(|| status.error.clone()),
                |this, error| {
                    this.child(
                        div()
                            .p_3()
                            .rounded_lg()
                            .border_1()
                            .border_color(colors.danger.opacity(0.35))
                            .bg(colors.danger.opacity(0.08))
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.foreground)
                            .child(error),
                    )
                },
            )
            .child(self.local_server_card(&status, cx))
            .child(self.peer_sync_card(&status, cx))
    }

    fn heading(&self, cx: &Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_1()
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("配置同步（局域网）"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("在局域网内端到端加密增量合并同步配置（所有配置均以 UUID 标识，仅新增缺失项或更新同 UUID 的较新记录，不删除、不盲目覆盖双方已有配置）。"),
            )
    }

    fn local_server_card(
        &self,
        status: &crate::domain::lan_sync::LanSyncStatus,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors;
        let panel_entity = cx.weak_entity();
        let port = if status.port > 0 {
            status.port
        } else {
            crate::domain::lan_sync::DEFAULT_LAN_SYNC_PORT
        };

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
                    .gap_2()
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("本机局域网同步服务"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(if self.busy {
                                        "正在更新监听状态…"
                                    } else if status.running {
                                        "已开启局域网监听与自动发现广播，可被其他设备拉取或推送配置"
                                    } else {
                                        "未开启监听；作为发起端仍可主动连接其他已开启同步服务的设备"
                                    }),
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
                                    .bg(if status.running {
                                        colors.success.opacity(0.12)
                                    } else {
                                        colors.muted.opacity(0.5)
                                    })
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if status.running {
                                        colors.success
                                    } else {
                                        colors.muted_foreground
                                    })
                                    .child(if status.running { "运行中" } else { "已停止" }),
                            )
                            .child(
                                Switch::new("toggle-lan-sync-enabled")
                                    .checked(self.enabled)
                                    .disabled(self.loading || self.busy)
                                    .accessibility_label("启用局域网同步服务")
                                    .on_click(move |enabled: &bool, _, app: &mut App| {
                                        let _ = panel_entity.update(app, |this, cx| {
                                            this.set_enabled(*enabled, cx);
                                        });
                                    }),
                            ),
                    ),
            )
            .when(!status.local_ips.is_empty(), |this| {
                this.child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .w(px(88.))
                                .flex_shrink_0()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(colors.muted_foreground)
                                .child("本机地址"),
                        )
                        .child(
                            h_flex().flex_1().flex_wrap().gap_2().children(
                                status.local_ips.iter().enumerate().map(|(index, ip)| {
                                    let endpoint = format!("{ip}:{port}");
                                    let copy_endpoint = endpoint.clone();
                                    Button::new(("copy-local-lan-ip", index))
                                        .outline()
                                        .xsmall()
                                        .label(format!("{endpoint} · 复制"))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.copy_local_endpoint(copy_endpoint.clone(), cx);
                                        }))
                                }),
                            ),
                        ),
                )
            })
            .child(Self::text_field(
                "设备名称",
                &self.device_name,
                self.loading || self.busy,
                colors,
            ))
            .child(Self::text_field(
                "监听端口",
                &self.port,
                self.loading || self.busy,
                colors,
            ))
            .child(
                h_flex()
                    .w_full()
                    .h(px(38.))
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .w(px(88.))
                            .flex_shrink_0()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.muted_foreground)
                            .child("同步密码"),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.sync_password)
                                .disabled(self.loading || self.busy)
                                .content_type(InputContentType::Password),
                        ),
                    )
                    .child(
                        Button::new("generate-lan-sync-password")
                            .outline()
                            .label("随机生成")
                            .disabled(self.loading || self.busy)
                            .on_click(cx.listener(Self::generate_sync_password)),
                    )
                    .child(
                        Button::new("copy-lan-sync-password")
                            .outline()
                            .label("复制")
                            .disabled(self.loading || self.busy)
                            .on_click(cx.listener(Self::copy_sync_password)),
                    ),
            )
            .child(
                h_flex().justify_end().pt_1().child(
                    Button::new("apply-lan-sync-server")
                        .primary()
                        .label(if self.busy { "保存中…" } else { "保存服务设置" })
                        .disabled(self.loading || self.busy)
                        .on_click(cx.listener(Self::apply_server_settings)),
                ),
            )
    }

    fn peer_sync_card(
        &self,
        status: &crate::domain::lan_sync::LanSyncStatus,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors;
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
                    .gap_2()
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("与其他局域网设备同步"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child("自动发现同网段已开启同步服务的设备，或手动输入对方 IP:端口 进行拉取/推送。"),
                            ),
                    )
                    .child(
                        Button::new("scan-lan-sync-peers")
                            .outline()
                            .small()
                            .label("扫描设备")
                            .disabled(self.busy || self.sync_busy)
                            .on_click(cx.listener(Self::scan_peers)),
                    ),
            )
            .child(self.discovered_peers_list(status, cx))
            .child(
                h_flex()
                    .w_full()
                    .h(px(38.))
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .w(px(88.))
                            .flex_shrink_0()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.muted_foreground)
                            .child("对方地址"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.peer_address).disabled(self.sync_busy)),
                    )
                    .child(
                        Button::new("probe-lan-sync-peer")
                            .outline()
                            .label("测试连接")
                            .disabled(self.sync_busy)
                            .on_click(cx.listener(Self::probe_peer)),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .h(px(38.))
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .w(px(88.))
                            .flex_shrink_0()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.muted_foreground)
                            .child("对方密码"),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.peer_password)
                                .disabled(self.sync_busy)
                                .content_type(InputContentType::Password),
                        ),
                    ),
            )
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .pt_2()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child("提示：拉取与推送均按 UUID 增量合并，保留双方已有配置不覆盖。"),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("lan-sync-push")
                                    .outline()
                                    .label(if self.sync_busy {
                                        "同步中…"
                                    } else {
                                        "增量推送到对方"
                                    })
                                    .disabled(self.sync_busy)
                                    .on_click(cx.listener(Self::push_to_peer)),
                            )
                            .child(
                                Button::new("lan-sync-pull")
                                    .primary()
                                    .label(if self.sync_busy {
                                        "同步中…"
                                    } else {
                                        "从对方增量拉取"
                                    })
                                    .disabled(self.sync_busy)
                                    .on_click(cx.listener(Self::pull_from_peer)),
                            ),
                    ),
            )
            .when_some(status.last_sync_summary.clone(), |this, summary| {
                let time = status.last_sync_at.clone().unwrap_or_default();
                this.child(
                    div()
                        .pt_2()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(format!("最近同步（{time}）：{summary}")),
                )
            })
    }

    fn discovered_peers_list(
        &self,
        status: &crate::domain::lan_sync::LanSyncStatus,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors;
        if status.peers.is_empty() {
            return div()
                .p_3()
                .rounded_lg()
                .border_1()
                .border_color(cx.theme().border)
                .text_xs()
                .text_color(colors.muted_foreground)
                .child("暂未自动发现局域网内其他开启同步服务的设备，可点击「扫描设备」或直接手动输入对方 IP:端口。")
                .into_any_element();
        }
        v_flex()
            .gap_2()
            .children(status.peers.iter().enumerate().map(|(index, peer)| {
                let endpoint = peer.endpoint();
                let click_endpoint = endpoint.clone();
                h_flex()
                    .id(("lan-peer-row", index))
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .border_1()
                    .border_color(cx.theme().border)
                    .hover(|style| style.bg(colors.list_hover))
                    .cursor_pointer()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_peer(click_endpoint.clone(), window, cx);
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(Icon::new(IconName::Network).small())
                            .child(
                                v_flex()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(peer.device_name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(colors.muted_foreground)
                                            .child(endpoint),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.primary)
                            .child("点击选择"),
                    )
            }))
            .into_any_element()
    }

    fn text_field(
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
                    .w(px(88.))
                    .flex_shrink_0()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.muted_foreground)
                    .child(label),
            )
            .child(div().flex_1().min_w_0().child(Input::new(input).disabled(disabled)))
    }
}
