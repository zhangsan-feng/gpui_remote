use super::SessionOperationWindow;
use crate::domain::{
    network_config::NamedConfig,
    session::{ProxyConfig, SshReverseTunnelConfig},
};
use gpui_kit::component::{IndexPath, searchable_list::SearchableListItem, select::SearchableVec};
use gpui_kit::*;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct ConfigChoice<T: Clone + PartialEq + Eq> {
    pub name: String,
    pub id: Option<String>,
    pub config: Option<T>,
}

pub(super) struct TunnelChoices {
    pub items: Vec<ConfigChoice<SshReverseTunnelConfig>>,
    pub selected_index: Option<IndexPath>,
    pub saved_selection: Option<ConfigChoice<SshReverseTunnelConfig>>,
}

impl<T: Clone + PartialEq + Eq + 'static> SearchableListItem for ConfigChoice<T> {
    type Value = Self;
    fn title(&self) -> SharedString {
        self.name.clone().into()
    }
    fn value(&self) -> &Self {
        self
    }
    fn render(&self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div().child(self.name.clone())
    }
}

pub(super) fn proxy_choices(
    configs: &[NamedConfig<ProxyConfig>],
    selected_id: Option<String>,
    selected: Option<ProxyConfig>,
) -> (Vec<ConfigChoice<ProxyConfig>>, usize) {
    choices(
        configs,
        selected_id,
        selected,
        "不使用代理",
        |_, name| name.unwrap_or("当前会话配置（已保存参数）").into(),
    )
}

pub(super) fn tunnel_choices(
    configs: &[NamedConfig<SshReverseTunnelConfig>],
    selected_id: Option<String>,
    selected: Option<SshReverseTunnelConfig>,
    remote_host: &str,
) -> TunnelChoices {
    let remote_host = remote_host.trim();
    let remote_host = if remote_host.is_empty() {
        "远程主机"
    } else {
        remote_host
    };
    let shares_remote_port = selected_id.is_none()
        && selected.as_ref().is_some_and(|saved| {
            configs
                .iter()
                .any(|entry| entry.config.remote_port == saved.remote_port)
        });
    let (mut items, index) = choices(
        configs,
        selected_id,
        selected,
        "不使用 SSH 隧道",
        |tunnel, name| {
            let remote = endpoint(remote_host, tunnel.remote_port);
            let target = endpoint(&tunnel.forward_address, tunnel.forward_port);
            let saved = if name.is_none() {
                "（已保存）"
            } else {
                ""
            };
            format!("{remote} → {target}{saved}")
        },
    );
    if shares_remote_port {
        let saved_selection = items.remove(index);
        TunnelChoices {
            items,
            selected_index: None,
            saved_selection: Some(saved_selection),
        }
    } else {
        TunnelChoices {
            items,
            selected_index: Some(IndexPath::new(index)),
            saved_selection: None,
        }
    }
}

fn endpoint(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

fn choices<T: Clone + PartialEq + Eq>(
    configs: &[NamedConfig<T>],
    selected_id: Option<String>,
    selected: Option<T>,
    none: &str,
    label: impl Fn(&T, Option<&str>) -> String,
) -> (Vec<ConfigChoice<T>>, usize) {
    let mut choices = vec![ConfigChoice {
        name: none.into(),
        id: None,
        config: None,
    }];
    choices.extend(configs.iter().map(|p| ConfigChoice {
        name: label(&p.config, Some(&p.name)),
        id: Some(p.id.clone()),
        config: None,
    }));
    if selected_id.is_none() && selected.is_none() {
        return (choices, 0);
    }
    let index = if let Some(index) = choices
        .iter()
        .position(|p| p.id.is_some() && p.id == selected_id)
    {
        index
    } else {
        choices.push(ConfigChoice {
            name: match (selected_id.as_ref(), selected.as_ref()) {
                (None, Some(config)) => label(config, None),
                _ => "配置已删除，请重新选择".into(),
            },
            id: selected_id,
            config: selected,
        });
        choices.len() - 1
    };
    (choices, index)
}

impl SessionOperationWindow {
    pub(super) fn selected_tunnel<'a>(
        &'a self,
        cx: &'a App,
    ) -> Option<&'a ConfigChoice<SshReverseTunnelConfig>> {
        self.tunnel_select
            .read(cx)
            .selected_value()
            .or(self.saved_tunnel_selection.as_ref())
    }

    pub(super) fn sync_network_choices(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let configs = crate::data_context::DATA_CONTEXT.network_configs();
        let proxy = self.proxy_select.read(cx).selected_value().cloned();
        let tunnel = self.selected_tunnel(cx).cloned();
        let (proxies, proxy_index) = proxy_choices(
            &configs.proxies,
            proxy.as_ref().and_then(|p| p.id.clone()),
            proxy.and_then(|p| p.config),
        );
        let tunnels = tunnel_choices(
            &configs.tunnels,
            tunnel.as_ref().and_then(|p| p.id.clone()),
            tunnel.and_then(|p| p.config),
            self.host.read(cx).value().as_ref(),
        );
        if self.proxy_choices != proxies {
            self.proxy_choices = proxies.clone();
            self.proxy_select.update(cx, |select, cx| {
                select.set_items(SearchableVec::new(proxies), window, cx);
                select.set_selected_index(Some(IndexPath::new(proxy_index)), window, cx);
            });
        }
        self.saved_tunnel_selection = tunnels.saved_selection;
        if self.tunnel_choices != tunnels.items {
            self.tunnel_choices = tunnels.items.clone();
            self.tunnel_select.update(cx, |select, cx| {
                select.set_items(SearchableVec::new(tunnels.items), window, cx);
                select.set_selected_index(tunnels.selected_index, window, cx);
            });
        }
    }
}
