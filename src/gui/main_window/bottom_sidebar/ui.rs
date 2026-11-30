use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme, Icon, Sizable, h_flex, tooltip::Tooltip},
    prelude::FluentBuilder,
    *,
};

use crate::{
    data_context::DATA_CONTEXT,
    domain::{
        host_info::{HostInfoState, HostMemory, RemoteHostInfo},
        terminal::TerminalStatus,
    },
};

pub(super) fn render(cx: &App) -> Div {
    let colors = &cx.theme().colors;
    h_flex()
        .w_full()
        .h(px(32.))
        .flex_none()
        .px_3()
        .gap_4()
        .items_center()
        .justify_between()
        .overflow_hidden()
        .text_xs()
        .text_color(colors.foreground)
        .border_t_1()
        .border_color(colors.status_bar_border)
        .bg(colors.status_bar)
        .when_some(
            DATA_CONTEXT.selected_ssh_host(),
            |bar, (workspace, state)| {
                let host = metric("主机", IconName::Monitor, workspace.host, px(220.), false, cx);
                match (workspace.status, state) {
                    (TerminalStatus::Connected, HostInfoState::Available(info)) => {
                        render_metrics(bar, host, info, cx)
                    }
                    (TerminalStatus::Connected, HostInfoState::Pending)
                    | (TerminalStatus::Connecting, _) => bar.child(
                        left_group()
                            .child(host)
                            .child(status("正在获取主机信息…", cx)),
                    ),
                    (TerminalStatus::Connected, HostInfoState::Unavailable) => bar.child(
                        left_group()
                            .child(host)
                            .child(status("主机信息暂不可用", cx)),
                    ),
                    (TerminalStatus::Failed | TerminalStatus::Disconnected, _) => bar.child(
                        left_group()
                            .child(host)
                            .child(status("SSH 未连接", cx)),
                    ),
                }
            },
        )
}

fn left_group() -> Div {
    h_flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap_4()
        .overflow_hidden()
}

fn render_metrics(
    bar: Div,
    host: impl IntoElement,
    info: RemoteHostInfo,
    cx: &App,
) -> Div {
    let cpu = match (info.cpu, info.logical_cpus) {
        (Some(model), Some(cores)) => format!("{model} · {cores} 逻辑核"),
        (None, Some(cores)) => format!("{cores} 逻辑核"),
        (Some(model), None) => model,
        (None, None) => "—".into(),
    };
    let cpu_usage = info
        .cpu_usage_percent
        .map_or_else(|| "—".into(), format_cpu_usage);
    let memory = info.memory.map_or_else(|| "—".into(), format_memory);
    let refreshed_at = info.refreshed_at.unwrap_or_else(|| "—".into());

    let left = left_group()
        .child(host)
        .child(metric("CPU", IconName::Cpu, cpu, px(260.), false, cx))
        .when_some(info.system, |group, system| {
            group.child(metric("系统", IconName::Server, system, px(240.), false, cx))
        });

    let right = h_flex()
        .flex_none()
        .items_center()
        .gap_4()
        .child(metric(
            "CPU 使用率",
            IconName::Activity,
            cpu_usage,
            px(160.),
            false,
            cx,
        ))
        .child(metric(
            "内存使用率",
            IconName::MemoryStick,
            memory,
            px(240.),
            false,
            cx,
        ))
        .child(metric(
            "刷新时间",
            IconName::Clock,
            refreshed_at,
            px(140.),
            true,
            cx,
        ));

    bar.child(left).child(right)
}

fn status(text: &'static str, cx: &App) -> Div {
    div()
        .truncate()
        .text_color(cx.theme().colors.muted_foreground)
        .child(text)
}

fn metric(
    label: &'static str,
    icon: IconName,
    value: String,
    max_width: Pixels,
    muted_value: bool,
    cx: &App,
) -> impl IntoElement {
    let muted = cx.theme().colors.muted_foreground;
    let tooltip = format!("{label}  {value}");
    let value_el = div()
        .min_w_0()
        .truncate()
        .when(muted_value, |this| this.text_color(muted))
        .child(value);
    h_flex()
        .id(label)
        .min_w_0()
        .max_w(max_width)
        .gap_1()
        .items_center()
        .child(
            div()
                .flex_none()
                .text_color(muted)
                .child(Icon::new(icon).xsmall()),
        )
        .child(div().flex_none().text_color(muted).child(label))
        .child(value_el)
        .tooltip(move |window, cx| {
            Tooltip::new(tooltip.clone())
                .max_w(px(460.))
                .build(window, cx)
        })
}

fn format_cpu_usage(usage_percent: f32) -> String {
    format!("{:.1}%", usage_percent.clamp(0.0, 100.0))
}

fn format_memory(memory: HostMemory) -> String {
    let used = memory.total_kib - memory.available_kib;
    let (scale, unit) = if memory.total_kib >= 1024 * 1024 {
        (1024. * 1024., "GiB")
    } else {
        (1024., "MiB")
    };
    let used_percent = (used as f64 / memory.total_kib as f64) * 100.;
    format!(
        "{:.1} / {:.1} {unit} ({used_percent:.0}%)",
        used as f64 / scale,
        memory.total_kib as f64 / scale,
    )
}
