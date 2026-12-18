use std::{collections::BTreeMap, fmt};

use serde::{Deserialize, Serialize};

use crate::domain::{
    http_proxy::HttpProxySettings, network_config::NetworkConfigs, port_forward::PortForwardRule,
    socks5_proxy::Socks5ProxySettings, ssh_server::SshServerSettings, theme::ThemeSettings,
    window::MainWindowSettings,
};

pub const DEFAULT_LAN_SYNC_PORT: u16 = 29_580;
pub const LAN_SYNC_DISCOVERY_PORT: u16 = 29_581;
pub const LAN_SYNC_PROTOCOL_VERSION: u32 = 1;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LanSyncSettings {
    pub enabled: bool,
    pub port: u16,
    pub device_id: String,
    pub device_name: String,
    pub sync_password: String,
    pub last_peer_address: String,
}

impl fmt::Debug for LanSyncSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LanSyncSettings")
            .field("enabled", &self.enabled)
            .field("port", &self.port)
            .field("device_id", &self.device_id)
            .field("device_name", &self.device_name)
            .field(
                "sync_password",
                &if self.sync_password.is_empty() {
                    ""
                } else {
                    "[REDACTED]"
                },
            )
            .field("last_peer_address", &self.last_peer_address)
            .finish()
    }
}

impl Default for LanSyncSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            port: DEFAULT_LAN_SYNC_PORT,
            device_id: uuid::Uuid::new_v4().to_string(),
            device_name: default_device_name(),
            sync_password: String::new(),
            last_peer_address: String::new(),
        }
    }
}

pub fn default_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "GPUI Remote".to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanPeerInfo {
    pub device_id: String,
    pub device_name: String,
    pub host: String,
    pub port: u16,
    pub protocol_version: u32,
    pub last_seen_epoch_ms: u64,
}

impl LanPeerInfo {
    pub fn endpoint(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LanSyncStatus {
    pub running: bool,
    pub port: u16,
    pub local_ips: Vec<String>,
    pub peers: Vec<LanPeerInfo>,
    pub last_sync_at: Option<String>,
    pub last_sync_summary: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyncedSessionGroup {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar_position: Option<i64>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SyncedSessionRow {
    pub id: String,
    pub protocol: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub private_key_path: Option<String>,
    pub proxy_host: Option<String>,
    pub proxy_port: Option<u16>,
    pub proxy_username: Option<String>,
    pub proxy_password: Option<String>,
    pub proxy_protocol: String,
    pub proxy_config_id: Option<String>,
    pub ssh_tunnel_config_id: Option<String>,
    pub ssh_tunnel_remote_port: Option<u16>,
    pub ssh_tunnel_forward_address: Option<String>,
    pub ssh_tunnel_forward_port: Option<u16>,
    pub sftp_local_path: Option<String>,
    pub sftp_remote_path: Option<String>,
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    pub group_id: Option<String>,
    pub sidebar_position: i64,
}

impl fmt::Debug for SyncedSessionRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyncedSessionRow")
            .field("id", &self.id)
            .field("protocol", &self.protocol)
            .field("name", &self.name)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &"[REDACTED]")
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyncedTransferIgnore {
    pub session_id: String,
    pub is_upload: bool,
    pub path: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyncedMcpSettings {
    #[serde(default)]
    pub id: String,
    pub enabled: bool,
    pub token_enabled: bool,
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SyncedWallpaperFile {
    pub filename: String,
    pub content_base64: String,
}

impl fmt::Debug for SyncedWallpaperFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyncedWallpaperFile")
            .field("filename", &self.filename)
            .field("bytes_b64_len", &self.content_base64.len())
            .finish()
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct FullConfigSnapshot {
    pub version: u32,
    pub exported_at: String,
    pub source_device_name: String,
    pub session_groups: Vec<SyncedSessionGroup>,
    pub sessions: Vec<SyncedSessionRow>,
    pub transfer_ignores: Vec<SyncedTransferIgnore>,
    pub network_configs: NetworkConfigs,
    pub theme: ThemeSettings,
    pub wallpaper_file: Option<SyncedWallpaperFile>,
    pub window: MainWindowSettings,
    pub mcp: SyncedMcpSettings,
    pub port_forward_rules: Vec<PortForwardRule>,
    pub ssh_server: SshServerSettings,
    pub socks5_proxy: Socks5ProxySettings,
    pub http_proxy: HttpProxySettings,
    pub known_hosts: BTreeMap<String, String>,
}

impl fmt::Debug for FullConfigSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FullConfigSnapshot")
            .field("version", &self.version)
            .field("exported_at", &self.exported_at)
            .field("source_device_name", &self.source_device_name)
            .field("groups", &self.session_groups.len())
            .field("sessions", &self.sessions.len())
            .field("port_forward_rules", &self.port_forward_rules.len())
            .finish()
    }
}
