use super::session::{ProxyConfig, SshReverseTunnelConfig};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct NamedConfig<T> {
    pub id: String,
    pub name: String,
    pub config: T,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct NetworkConfigs {
    pub proxies: Vec<NamedConfig<ProxyConfig>>,
    pub tunnels: Vec<NamedConfig<SshReverseTunnelConfig>>,
}

impl NetworkConfigs {
    pub(crate) fn proxy(&self, id: &str) -> Result<&ProxyConfig, String> {
        self.proxies
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| &entry.config)
            .ok_or_else(|| "关联的代理配置已删除，请重新选择".into())
    }

    pub(crate) fn tunnel(&self, id: &str) -> Result<&SshReverseTunnelConfig, String> {
        self.tunnels
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| &entry.config)
            .ok_or_else(|| "关联的 SSH 隧道配置已删除，请重新选择".into())
    }
}
