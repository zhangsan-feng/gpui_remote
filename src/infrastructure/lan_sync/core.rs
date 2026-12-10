use std::{
    collections::BTreeSet,
    net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs},
    sync::atomic::Ordering,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use chrono::Local;
use serde::{Deserialize, Serialize};
use tokio::{
    net::{TcpListener, UdpSocket},
    sync::oneshot,
    time::{interval, timeout},
};

use crate::{
    application::Application,
    domain::lan_sync::{
        FullConfigSnapshot, LAN_SYNC_DISCOVERY_PORT, LAN_SYNC_PROTOCOL_VERSION, LanPeerInfo,
        LanSyncSettings, LanSyncStatus, default_device_name,
    },
    infrastructure::security,
};

use super::{LanSyncController, RunningServer, client, server};

const DISCOVERY_MAGIC: &str = "gpui_remote_lan_sync_v1";
const PEER_TTL_MS: u64 = 18_000;
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Serialize, Deserialize)]
struct DiscoveryPacket {
    magic: String,
    kind: String,
    device_id: String,
    device_name: String,
    port: u16,
    protocol_version: u32,
}

fn settings_path() -> std::path::PathBuf {
    crate::infrastructure::paths::get()
        .data
        .join("lan_sync.json")
}

impl LanSyncController {
    pub(crate) fn subscribe_status(&self) -> tokio::sync::watch::Receiver<LanSyncStatus> {
        self.status.subscribe()
    }

    pub(crate) fn current_status(&self) -> LanSyncStatus {
        self.status.borrow().clone()
    }

    pub(crate) async fn load_settings(&self) -> Result<LanSyncSettings, String> {
        match tokio::fs::read(settings_path()).await {
            Ok(bytes) => {
                let mut settings: LanSyncSettings = serde_json::from_slice(&bytes)
                    .map_err(|error| format!("读取局域网同步配置失败: {error}"))?;
                if settings.device_id.trim().is_empty() {
                    settings.device_id = uuid::Uuid::new_v4().to_string();
                }
                if settings.device_name.trim().is_empty() {
                    settings.device_name = default_device_name();
                }
                let vault = security::vault()?;
                let needs_migrate = !settings.sync_password.is_empty()
                    && !security::cipher::is_encrypted(&settings.sync_password)
                    && vault.is_unlocked();
                settings.sync_password =
                    vault.decrypt_secret_or_empty_if_locked(&settings.sync_password)?;
                if needs_migrate {
                    let _ = save_settings(&settings).await;
                }
                Ok(settings)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let defaults = LanSyncSettings::default();
                let _ = save_settings(&defaults).await;
                Ok(defaults)
            }
            Err(error) => Err(format!("读取局域网同步配置失败: {error}")),
        }
    }

    pub(crate) async fn initialize(&self, application: Application) -> Result<LanSyncStatus, String> {
        let settings = self.load_settings().await?;
        self.start_discovery_loop();
        self.apply(settings, application, false).await
    }

    pub(crate) async fn update(
        &self,
        settings: LanSyncSettings,
        application: Application,
    ) -> Result<LanSyncStatus, String> {
        self.apply(settings, application, true).await
    }

    pub(crate) async fn save_last_peer_address(&self, peer_address: String) -> Result<(), String> {
        let _operation = self.operation.lock().await;
        let mut settings = {
            let mut state = self.state.lock().await;
            state.settings.last_peer_address = peer_address.clone();
            state.settings.clone()
        };
        if settings.device_id.trim().is_empty() {
            settings.device_id = uuid::Uuid::new_v4().to_string();
        }
        save_settings(&settings).await
    }

    pub(crate) async fn record_sync_event(&self, summary: String) {
        let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        {
            let mut state = self.state.lock().await;
            state.last_sync_at = Some(now);
            state.last_sync_summary = Some(summary);
        }
        self.publish_status(None).await;
    }

    pub(crate) async fn scan_peers(&self) -> Result<LanSyncStatus, String> {
        let (device_id, device_name, port) = {
            let state = self.state.lock().await;
            (
                state.settings.device_id.clone(),
                state.settings.device_name.clone(),
                state.settings.port,
            )
        };
        send_udp_packet(DiscoveryPacket {
            magic: DISCOVERY_MAGIC.to_owned(),
            kind: "probe".to_owned(),
            device_id,
            device_name,
            port,
            protocol_version: LAN_SYNC_PROTOCOL_VERSION,
        })
        .await;
        self.publish_status(None).await;
        Ok(self.current_status())
    }

    pub(crate) async fn probe_peer(&self, endpoint: &str) -> Result<String, String> {
        let info = client::probe_peer(endpoint).await?;
        Ok(format!(
            "连接成功：{}（协议 v{}）",
            info.device_name, info.protocol_version
        ))
    }

    pub(crate) async fn pull_from_peer(
        &self,
        endpoint: &str,
        sync_password: &str,
    ) -> Result<(String, FullConfigSnapshot), String> {
        client::pull_snapshot(endpoint, sync_password).await
    }

    pub(crate) async fn push_to_peer(
        &self,
        endpoint: &str,
        sync_password: &str,
        snapshot: &FullConfigSnapshot,
    ) -> Result<String, String> {
        let source_name = self.state.lock().await.settings.device_name.clone();
        client::push_snapshot(endpoint, sync_password, source_name, snapshot).await
    }

    pub(crate) async fn shutdown(&self) {
        let _operation = self.operation.lock().await;
        self.generation.fetch_add(1, Ordering::SeqCst);
        let (running, discovery) = {
            let mut state = self.state.lock().await;
            (state.running.take(), state.discovery_task.take())
        };
        if let Some(task) = discovery {
            task.abort();
        }
        if let Some(running) = running {
            stop_running(running).await;
        }
        self.publish_status(None).await;
    }

    async fn apply(
        &self,
        mut settings: LanSyncSettings,
        application: Application,
        persist: bool,
    ) -> Result<LanSyncStatus, String> {
        let _operation = self.operation.lock().await;
        if settings.device_id.trim().is_empty() {
            settings.device_id = uuid::Uuid::new_v4().to_string();
        }
        settings.device_name = settings.device_name.trim().to_owned();
        if settings.device_name.is_empty() {
            settings.device_name = default_device_name();
        }
        if settings.port == 0 {
            return Err("局域网同步监听端口必须大于 0".to_owned());
        }
        if settings.enabled && settings.sync_password.trim().len() < 4 {
            return Err("启用局域网同步服务前，请设置至少 4 位同步密码".to_owned());
        }

        self.generation.fetch_add(1, Ordering::SeqCst);
        let old = self.state.lock().await.running.take();
        if let Some(running) = old {
            stop_running(running).await;
        }

        let launch_result = if settings.enabled {
            launch_server(&settings, application).await.map(Some)
        } else {
            Ok(None)
        };

        if persist {
            save_settings(&settings).await?;
        }

        match launch_result {
            Ok(running) => {
                {
                    let mut state = self.state.lock().await;
                    state.settings = settings.clone();
                    state.running = running;
                }
                if settings.enabled {
                    send_udp_packet(DiscoveryPacket {
                        magic: DISCOVERY_MAGIC.to_owned(),
                        kind: "announce".to_owned(),
                        device_id: settings.device_id.clone(),
                        device_name: settings.device_name.clone(),
                        port: settings.port,
                        protocol_version: LAN_SYNC_PROTOCOL_VERSION,
                    })
                    .await;
                }
                self.publish_status(None).await;
                Ok(self.current_status())
            }
            Err(error) => {
                self.state.lock().await.settings = settings;
                self.publish_status(Some(error.clone())).await;
                Err(error)
            }
        }
    }

    fn start_discovery_loop(&self) {
        let state = self.state.clone();
        let status_tx = self.status.clone();
        tokio::spawn(async move {
            let mut guard = state.lock().await;
            if guard.discovery_task.is_some() {
                return;
            }
            let state_clone = state.clone();
            let task = tokio::spawn(run_discovery_service(state_clone, status_tx));
            guard.discovery_task = Some(task);
        });
    }

    async fn publish_status(&self, error: Option<String>) {
        let local_ips = detect_local_ipv4s();
        let status = {
            let mut state = self.state.lock().await;
            let now = now_epoch_ms();
            state
                .peers
                .retain(|peer| now.saturating_sub(peer.last_seen_epoch_ms) <= PEER_TTL_MS);
            LanSyncStatus {
                running: state.running.is_some(),
                port: state.settings.port,
                local_ips,
                peers: state.peers.clone(),
                last_sync_at: state.last_sync_at.clone(),
                last_sync_summary: state.last_sync_summary.clone(),
                error,
            }
        };
        self.status.send_replace(status);
    }
}

async fn launch_server(
    settings: &LanSyncSettings,
    application: Application,
) -> Result<RunningServer, String> {
    let bind_addr = SocketAddr::from(([0, 0, 0, 0], settings.port));
    let listener = TcpListener::bind(bind_addr)
        .await
        .map_err(|error| format!("监听局域网同步端口 {} 失败: {error}", settings.port))?;
    let (stop_tx, stop_rx) = oneshot::channel();
    let server_state = server::SyncServerState {
        application,
        device_id: settings.device_id.clone().into(),
        device_name: settings.device_name.clone().into(),
        sync_password: settings.sync_password.clone().into(),
    };
    log::info!(
        "lan_sync_server_started: addr={bind_addr}, device={}",
        settings.device_name
    );
    let task = tokio::spawn(server::serve(listener, server_state, stop_rx));
    Ok(RunningServer {
        stop: stop_tx,
        task,
    })
}

async fn run_discovery_service(
    state: std::sync::Arc<tokio::sync::Mutex<super::RuntimeState>>,
    status_tx: tokio::sync::watch::Sender<LanSyncStatus>,
) {
    let socket = match UdpSocket::bind(SocketAddr::from(([0, 0, 0, 0], LAN_SYNC_DISCOVERY_PORT)))
        .await
    {
        Ok(socket) => {
            let _ = socket.set_broadcast(true);
            socket
        }
        Err(error) => {
            log::warn!(
                "绑定局域网发现 UDP 端口 {LAN_SYNC_DISCOVERY_PORT} 失败（仍可手动输入 IP 同步）: {error}"
            );
            return;
        }
    };

    let mut ticker = interval(Duration::from_secs(5));
    let mut buffer = [0u8; 2048];
    let broadcast_addr = SocketAddr::from((Ipv4Addr::BROADCAST, LAN_SYNC_DISCOVERY_PORT));

    loop {
        tokio::select! {
            received = socket.recv_from(&mut buffer) => {
                let Ok((size, sender)) = received else {
                    continue;
                };
                let Ok(packet) = serde_json::from_slice::<DiscoveryPacket>(&buffer[..size]) else {
                    continue;
                };
                if packet.magic != DISCOVERY_MAGIC {
                    continue;
                }
                let local_snapshot = {
                    let guard = state.lock().await;
                    (
                        guard.settings.device_id.clone(),
                        guard.settings.device_name.clone(),
                        guard.settings.port,
                        guard.running.is_some(),
                    )
                };
                if packet.device_id == local_snapshot.0 {
                    continue;
                }
                if packet.kind == "probe" && local_snapshot.3 {
                    let reply = DiscoveryPacket {
                        magic: DISCOVERY_MAGIC.to_owned(),
                        kind: "announce".to_owned(),
                        device_id: local_snapshot.0,
                        device_name: local_snapshot.1,
                        port: local_snapshot.2,
                        protocol_version: LAN_SYNC_PROTOCOL_VERSION,
                    };
                    if let Ok(bytes) = serde_json::to_vec(&reply) {
                        let _ = socket.send_to(&bytes, sender).await;
                    }
                    continue;
                }
                if packet.kind == "announce" {
                    let host = sender.ip().to_string();
                    let now = now_epoch_ms();
                    let peer = LanPeerInfo {
                        device_id: packet.device_id,
                        device_name: packet.device_name,
                        host,
                        port: packet.port,
                        protocol_version: packet.protocol_version,
                        last_seen_epoch_ms: now,
                    };
                    let mut changed = false;
                    let status = {
                        let mut guard = state.lock().await;
                        if let Some(existing) = guard
                            .peers
                            .iter_mut()
                            .find(|item| item.device_id == peer.device_id)
                        {
                            if existing.device_name != peer.device_name
                                || existing.host != peer.host
                                || existing.port != peer.port
                            {
                                changed = true;
                            }
                            *existing = peer;
                        } else {
                            guard.peers.push(peer);
                            changed = true;
                        }
                        let prev_len = guard.peers.len();
                        guard
                            .peers
                            .retain(|item| now.saturating_sub(item.last_seen_epoch_ms) <= PEER_TTL_MS);
                        if guard.peers.len() != prev_len {
                            changed = true;
                        }
                        LanSyncStatus {
                            running: guard.running.is_some(),
                            port: guard.settings.port,
                            local_ips: detect_local_ipv4s(),
                            peers: guard.peers.clone(),
                            last_sync_at: guard.last_sync_at.clone(),
                            last_sync_summary: guard.last_sync_summary.clone(),
                            error: status_tx.borrow().error.clone(),
                        }
                    };
                    if changed {
                        status_tx.send_replace(status);
                    }
                }
            }
            _ = ticker.tick() => {
                let now = now_epoch_ms();
                let (maybe_announce, pruned_status) = {
                    let mut guard = state.lock().await;
                    let prev_len = guard.peers.len();
                    guard
                        .peers
                        .retain(|item| now.saturating_sub(item.last_seen_epoch_ms) <= PEER_TTL_MS);
                    let pruned = if guard.peers.len() != prev_len {
                        Some(LanSyncStatus {
                            running: guard.running.is_some(),
                            port: guard.settings.port,
                            local_ips: detect_local_ipv4s(),
                            peers: guard.peers.clone(),
                            last_sync_at: guard.last_sync_at.clone(),
                            last_sync_summary: guard.last_sync_summary.clone(),
                            error: status_tx.borrow().error.clone(),
                        })
                    } else {
                        None
                    };
                    let announce = guard.running.is_some().then(|| DiscoveryPacket {
                        magic: DISCOVERY_MAGIC.to_owned(),
                        kind: "announce".to_owned(),
                        device_id: guard.settings.device_id.clone(),
                        device_name: guard.settings.device_name.clone(),
                        port: guard.settings.port,
                        protocol_version: LAN_SYNC_PROTOCOL_VERSION,
                    });
                    (announce, pruned)
                };
                if let Some(status) = pruned_status {
                    status_tx.send_replace(status);
                }
                if let Some(packet) = maybe_announce
                    && let Ok(bytes) = serde_json::to_vec(&packet)
                {
                    let _ = socket.send_to(&bytes, broadcast_addr).await;
                }
            }
        }
    }
}

async fn send_udp_packet(packet: DiscoveryPacket) {
    let Ok(bytes) = serde_json::to_vec(&packet) else {
        return;
    };
    if let Ok(socket) = UdpSocket::bind(SocketAddr::from(([0, 0, 0, 0], 0))).await {
        let _ = socket.set_broadcast(true);
        let broadcast_addr = SocketAddr::from((Ipv4Addr::BROADCAST, LAN_SYNC_DISCOVERY_PORT));
        let _ = socket.send_to(&bytes, broadcast_addr).await;
    }
}

async fn stop_running(running: RunningServer) {
    let _ = running.stop.send(());
    let mut task = running.task;
    if timeout(SHUTDOWN_TIMEOUT, &mut task).await.is_err() {
        task.abort();
        let _ = task.await;
    }
}

async fn save_settings(settings: &LanSyncSettings) -> Result<(), String> {
    tokio::fs::create_dir_all(&crate::infrastructure::paths::get().data)
        .await
        .map_err(|error| format!("创建局域网同步配置目录失败: {error}"))?;
    let mut persisted = settings.clone();
    persisted.sync_password = security::vault()?.encrypt_secret(&persisted.sync_password)?;
    let bytes = serde_json::to_vec_pretty(&persisted)
        .map_err(|error| format!("序列化局域网同步配置失败: {error}"))?;
    tokio::fs::write(settings_path(), bytes)
        .await
        .map_err(|error| format!("保存局域网同步配置失败: {error}"))
}

pub(crate) fn detect_local_ipv4s() -> Vec<String> {
    let mut ips = Vec::new();
    let mut seen = BTreeSet::new();

    if let Ok(socket) = std::net::UdpSocket::bind("0.0.0.0:0")
        && socket.connect("192.0.2.1:80").is_ok()
        && let Ok(SocketAddr::V4(addr)) = socket.local_addr()
    {
        let ip = *addr.ip();
        if !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local() {
            let text = ip.to_string();
            if seen.insert(text.clone()) {
                ips.push(text);
            }
        }
    }

    if let Ok(host) = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME"))
        && let Ok(addrs) = (host.trim(), 0u16).to_socket_addrs()
    {
        for addr in addrs {
            if let IpAddr::V4(ip) = addr.ip()
                && !ip.is_loopback()
                && !ip.is_unspecified()
                && !ip.is_link_local()
            {
                let text = ip.to_string();
                if seen.insert(text.clone()) {
                    ips.push(text);
                }
            }
        }
    }

    ips
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}
