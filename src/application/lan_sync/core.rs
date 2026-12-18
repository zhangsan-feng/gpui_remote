use std::path::PathBuf;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use chrono::Utc;

use crate::{
    application::{APPLICATION, Application, ApplicationResult},
    data_context::DATA_CONTEXT,
    domain::lan_sync::{
        FullConfigSnapshot, LAN_SYNC_PROTOCOL_VERSION, LanSyncSettings, LanSyncStatus,
        SyncedMcpSettings, SyncedWallpaperFile,
    },
    event_bus::{
        EVENT_BUS, gui_event::GuiEvent, refresh_data_context::RefreshDataContext,
        refresh_gui::GuiComponent,
    },
    infrastructure::{INFRASTRUCTURE, paths, storage::SqliteSyncSnapshot},
};

use super::LanSyncApplication;

const MAX_SYNC_WALLPAPER_BYTES: usize = 15 * 1024 * 1024;

impl LanSyncApplication {
    pub(super) async fn initialize_internal(&self, application: Application) -> ApplicationResult<()> {
        let mut subscription = self.subscription.lock().await;
        if subscription.is_none() {
            let mut receiver = INFRASTRUCTURE.subscribe_lan_sync_status();
            DATA_CONTEXT.set_lan_sync_status(receiver.borrow().clone());
            *subscription = Some(tokio::spawn(async move {
                while receiver.changed().await.is_ok() {
                    let status = receiver.borrow_and_update().clone();
                    DATA_CONTEXT.set_lan_sync_status(status);
                }
            }));
        }
        drop(subscription);

        let status = INFRASTRUCTURE.initialize_lan_sync(application).await?;
        DATA_CONTEXT.set_lan_sync_status(status);
        Ok(())
    }

    pub(super) async fn shutdown_internal(&self) {
        if let Some(task) = self.subscription.lock().await.take() {
            task.abort();
        }
        INFRASTRUCTURE.shutdown_lan_sync().await;
        DATA_CONTEXT.set_lan_sync_status(LanSyncStatus::default());
    }

    pub(super) async fn current_settings_internal(&self) -> ApplicationResult<LanSyncSettings> {
        INFRASTRUCTURE.load_lan_sync_settings().await
    }

    pub(super) async fn update_settings_internal(
        &self,
        settings: LanSyncSettings,
    ) -> ApplicationResult<LanSyncStatus> {
        let status = INFRASTRUCTURE
            .update_lan_sync_settings(settings, APPLICATION.clone())
            .await?;
        DATA_CONTEXT.set_lan_sync_status(status.clone());
        Ok(status)
    }

    pub(super) async fn scan_peers_internal(&self) -> ApplicationResult<LanSyncStatus> {
        let status = INFRASTRUCTURE.scan_lan_sync_peers().await?;
        DATA_CONTEXT.set_lan_sync_status(status.clone());
        Ok(status)
    }

    pub(super) async fn probe_peer_internal(&self, endpoint: String) -> ApplicationResult<String> {
        INFRASTRUCTURE.probe_lan_sync_peer(&endpoint).await
    }

    pub(super) async fn pull_from_peer_internal(
        &self,
        endpoint: String,
        sync_password: String,
    ) -> ApplicationResult<String> {
        log::debug!("lan_sync_pull_started: endpoint={endpoint}");
        let _ = INFRASTRUCTURE
            .save_lan_sync_last_peer(endpoint.clone())
            .await;
        let (peer_name, snapshot) = INFRASTRUCTURE
            .pull_lan_sync_snapshot(&endpoint, &sync_password)
            .await
            .inspect_err(|error| {
                log::warn!("lan_sync_pull_failed: endpoint={endpoint}, stage=fetch, error={error}");
            })?;
        let summary = self
            .apply_full_snapshot_internal(snapshot)
            .await
            .inspect_err(|error| {
                log::warn!("lan_sync_pull_failed: endpoint={endpoint}, stage=merge, error={error}");
            })?;
        log::debug!("lan_sync_pull_completed: endpoint={endpoint}");
        let message = format!("已从「{peer_name}」拉取配置：{summary}");
        INFRASTRUCTURE.record_lan_sync_event(message.clone()).await;
        Ok(message)
    }

    pub(super) async fn push_to_peer_internal(
        &self,
        endpoint: String,
        sync_password: String,
    ) -> ApplicationResult<String> {
        let _ = INFRASTRUCTURE
            .save_lan_sync_last_peer(endpoint.clone())
            .await;
        let snapshot = self.export_full_snapshot_internal().await?;
        let remote_summary = INFRASTRUCTURE
            .push_lan_sync_snapshot(&endpoint, &sync_password, &snapshot)
            .await?;
        let message = format!("已推送到 {endpoint}：{remote_summary}");
        INFRASTRUCTURE.record_lan_sync_event(message.clone()).await;
        Ok(message)
    }

    pub(super) async fn record_sync_event_internal(&self, summary: String) {
        INFRASTRUCTURE.record_lan_sync_event(summary).await;
    }

    pub(super) async fn export_full_snapshot_internal(
        &self,
    ) -> ApplicationResult<FullConfigSnapshot> {
        let sqlite = INFRASTRUCTURE.export_sqlite_snapshot().await?;
        let mut theme = APPLICATION.theme.load_settings().await;
        let wallpaper_file = read_wallpaper_file(theme.wallpaper.as_deref()).await;
        if let Some(file) = wallpaper_file.as_ref() {
            theme.wallpaper = Some(file.filename.clone());
        }
        let window = APPLICATION.window.settings();
        let mcp_current = APPLICATION.mcp.current_settings();
        let mcp = SyncedMcpSettings {
            id: mcp_current.id,
            enabled: mcp_current.enabled,
            token_enabled: mcp_current.token_enabled,
            host: mcp_current.host,
            port: mcp_current.port,
            updated_at: mcp_current.updated_at,
        };
        let port_forward_rules = APPLICATION.port_forward.list().await?;
        let ssh_server = APPLICATION.ssh_server.current_settings().await?;
        let socks5_proxy = APPLICATION.socks5_proxy.current_settings().await?;
        let http_proxy = APPLICATION.http_proxy.current_settings().await?;
        let known_hosts = INFRASTRUCTURE.load_known_hosts().await?;
        let lan_settings = INFRASTRUCTURE.load_lan_sync_settings().await?;

        Ok(FullConfigSnapshot {
            version: LAN_SYNC_PROTOCOL_VERSION,
            exported_at: Utc::now().to_rfc3339(),
            source_device_name: lan_settings.device_name,
            session_groups: sqlite.groups,
            sessions: sqlite.sessions,
            transfer_ignores: sqlite.ignores,
            network_configs: sqlite.network_configs,
            theme,
            wallpaper_file,
            window,
            mcp,
            port_forward_rules,
            ssh_server,
            socks5_proxy,
            http_proxy,
            known_hosts,
        })
    }

    pub(super) async fn apply_full_snapshot_internal(
        &self,
        snapshot: FullConfigSnapshot,
    ) -> ApplicationResult<String> {
        if snapshot.version != LAN_SYNC_PROTOCOL_VERSION {
            return Err(format!(
                "不支持的同步协议版本 v{}（当前支持 v{}）",
                snapshot.version, LAN_SYNC_PROTOCOL_VERSION
            ));
        }

        // 1. Incrementally merge SQLite sessions, groups, ignores, and network configs by UUID.
        let sqlite_stats = INFRASTRUCTURE
            .merge_sqlite_snapshot(SqliteSyncSnapshot {
                groups: snapshot.session_groups,
                sessions: snapshot.sessions,
                ignores: snapshot.transfer_ignores,
                network_configs: snapshot.network_configs,
            })
            .await?;

        // 2. Incrementally merge known_hosts (union only; never overwrite local host keys).
        let known_hosts_added = INFRASTRUCTURE
            .merge_known_hosts(snapshot.known_hosts)
            .await?;

        // 3. Incrementally merge port forward rules by UUID without deleting local rules.
        let (pf_added, pf_updated) = match APPLICATION
            .port_forward
            .merge_rules(snapshot.port_forward_rules)
            .await
        {
            Ok(counts) => counts,
            Err(error) => {
                log::warn!("增量合并端口转发规则失败: {error}");
                (0, 0)
            }
        };

        // 4. Singleton configs: only adopt incoming when local was not customized,
        // or when sharing the same UUID and incoming is strictly newer.
        let mut updated_sections = Vec::<&'static str>::new();

        let local_theme = APPLICATION.theme.load_settings().await;
        if should_adopt_singleton(
            &local_theme.id,
            &local_theme.updated_at,
            &snapshot.theme.id,
            &snapshot.theme.updated_at,
        ) {
            let mut theme = snapshot.theme;
            if let Some(wallpaper) = snapshot.wallpaper_file {
                match write_wallpaper_file(&wallpaper).await {
                    Ok(saved_path) => {
                        theme.wallpaper = Some(saved_path.to_string_lossy().into_owned());
                    }
                    Err(error) => {
                        log::warn!("同步壁纸文件失败: {error}");
                        theme.wallpaper = local_theme.wallpaper;
                    }
                }
            }
            APPLICATION.theme.replace_settings(theme).await?;
            updated_sections.push("外观主题");
            EVENT_BUS.gui_event.broadcast(GuiEvent::ReloadTheme);
        }

        let local_window = APPLICATION.window.settings();
        if should_adopt_singleton(
            &local_window.id,
            &local_window.updated_at,
            &snapshot.window.id,
            &snapshot.window.updated_at,
        ) {
            APPLICATION.window.replace_settings(snapshot.window).await?;
            updated_sections.push("窗口配置");
        }

        let mut local_mcp = APPLICATION.mcp.current_settings();
        if should_adopt_singleton(
            &local_mcp.id,
            &local_mcp.updated_at,
            &snapshot.mcp.id,
            &snapshot.mcp.updated_at,
        ) {
            if uuid::Uuid::parse_str(snapshot.mcp.id.trim()).is_ok() {
                local_mcp.id = snapshot.mcp.id;
            }
            local_mcp.enabled = snapshot.mcp.enabled;
            local_mcp.token_enabled = snapshot.mcp.token_enabled;
            local_mcp.host = snapshot.mcp.host;
            local_mcp.port = snapshot.mcp.port;
            local_mcp.updated_at = snapshot.mcp.updated_at;
            if let Err(error) = APPLICATION.mcp.update_settings(local_mcp).await {
                log::warn!("同步应用 MCP 配置失败: {error}");
            } else {
                updated_sections.push("MCP 服务");
            }
        }

        if let Ok(local_ssh) = APPLICATION.ssh_server.current_settings().await
            && should_adopt_singleton(
                &local_ssh.id,
                &local_ssh.updated_at,
                &snapshot.ssh_server.id,
                &snapshot.ssh_server.updated_at,
            )
        {
            if let Err(error) = APPLICATION
                .ssh_server
                .update_settings(snapshot.ssh_server, APPLICATION.sftp_server.clone())
                .await
            {
                log::warn!("同步应用 SSH 服务配置失败: {error}");
            } else {
                updated_sections.push("SSH 服务");
            }
        }

        if let Ok(local_socks5) = APPLICATION.socks5_proxy.current_settings().await
            && should_adopt_singleton(
                &local_socks5.id,
                &local_socks5.updated_at,
                &snapshot.socks5_proxy.id,
                &snapshot.socks5_proxy.updated_at,
            )
        {
            if let Err(error) = APPLICATION
                .socks5_proxy
                .update_settings(snapshot.socks5_proxy)
                .await
            {
                log::warn!("同步应用 SOCKS5 代理配置失败: {error}");
            } else {
                updated_sections.push("SOCKS5 代理");
            }
        }

        if let Ok(local_http) = APPLICATION.http_proxy.current_settings().await
            && should_adopt_singleton(
                &local_http.id,
                &local_http.updated_at,
                &snapshot.http_proxy.id,
                &snapshot.http_proxy.updated_at,
            )
        {
            if let Err(error) = APPLICATION
                .http_proxy
                .update_settings(snapshot.http_proxy)
                .await
            {
                log::warn!("同步应用 HTTP 代理配置失败: {error}");
            } else {
                updated_sections.push("HTTP 代理");
            }
        }

        let _ = EVENT_BUS
            .refresh_data_context
            .send(RefreshDataContext::NetworkConfigs)
            .await;
        EVENT_BUS.gui_event.broadcast(GuiEvent::UpdateSession);
        EVENT_BUS
            .refresh_gui
            .notify(&[GuiComponent::Services, GuiComponent::NetworkConfig]);

        Ok(format_merge_summary(
            sqlite_stats,
            pf_added,
            pf_updated,
            known_hosts_added,
            &updated_sections,
        ))
    }
}

fn should_adopt_singleton(
    local_id: &str,
    local_updated_at: &str,
    incoming_id: &str,
    incoming_updated_at: &str,
) -> bool {
    if incoming_updated_at.is_empty() {
        return false;
    }
    if local_updated_at.is_empty() {
        return true;
    }
    !incoming_id.is_empty() && local_id == incoming_id && incoming_updated_at > local_updated_at
}

fn format_merge_summary(
    sqlite: crate::infrastructure::storage::SqliteMergeStats,
    pf_added: usize,
    pf_updated: usize,
    known_hosts_added: usize,
    updated_sections: &[&'static str],
) -> String {
    let mut parts = Vec::new();
    if sqlite.sessions_added > 0 {
        parts.push(format!("新增 {} 个会话", sqlite.sessions_added));
    }
    if sqlite.sessions_updated > 0 {
        parts.push(format!("更新 {} 个会话", sqlite.sessions_updated));
    }
    if sqlite.groups_added > 0 {
        parts.push(format!("新增 {} 个分组", sqlite.groups_added));
    }
    if sqlite.groups_updated > 0 {
        parts.push(format!("更新 {} 个分组", sqlite.groups_updated));
    }
    let net_added = sqlite.proxies_added + sqlite.tunnels_added;
    let net_updated = sqlite.proxies_updated + sqlite.tunnels_updated;
    if net_added > 0 {
        parts.push(format!("新增 {net_added} 条代理/隧道"));
    }
    if net_updated > 0 {
        parts.push(format!("更新 {net_updated} 条代理/隧道"));
    }
    if sqlite.ignores_added > 0 {
        parts.push(format!("新增 {} 条忽略规则", sqlite.ignores_added));
    }
    if pf_added > 0 {
        parts.push(format!("新增 {pf_added} 条端口转发"));
    }
    if pf_updated > 0 {
        parts.push(format!("更新 {pf_updated} 条端口转发"));
    }
    if known_hosts_added > 0 {
        parts.push(format!("新增 {known_hosts_added} 条已知主机"));
    }
    if !updated_sections.is_empty() {
        parts.push(format!("更新 {}", updated_sections.join("、")));
    }
    if parts.is_empty() {
        "增量合并完成，无新增或更新项（已保留本机全部配置）".to_owned()
    } else {
        format!("增量合并完成：{}（已保留本机其他配置）", parts.join("，"))
    }
}

async fn read_wallpaper_file(wallpaper_path: Option<&str>) -> Option<SyncedWallpaperFile> {
    let raw = wallpaper_path?.trim();
    if raw.is_empty() {
        return None;
    }
    let path = PathBuf::from(raw);
    let resolved = if path.is_relative() {
        paths::get().root.join(&path)
    } else {
        path
    };
    let bytes = tokio::fs::read(&resolved).await.ok()?;
    if bytes.is_empty() || bytes.len() > MAX_SYNC_WALLPAPER_BYTES {
        return None;
    }
    let filename = resolved
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned)
        .unwrap_or_else(|| "wallpaper.png".to_owned());
    Some(SyncedWallpaperFile {
        filename,
        content_base64: BASE64.encode(bytes),
    })
}

async fn write_wallpaper_file(file: &SyncedWallpaperFile) -> Result<PathBuf, String> {
    let bytes = BASE64
        .decode(&file.content_base64)
        .map_err(|error| format!("解码壁纸数据失败: {error}"))?;
    if bytes.len() > MAX_SYNC_WALLPAPER_BYTES {
        return Err("壁纸文件超过同步大小限制".to_owned());
    }
    let ext = PathBuf::from(&file.filename)
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|ext| matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp"))
        .unwrap_or_else(|| "png".to_owned());
    let directory = paths::get().data.join("background");
    tokio::fs::create_dir_all(&directory)
        .await
        .map_err(|error| format!("创建壁纸目录失败: {error}"))?;
    let target = directory.join(format!("wallpaper.{ext}"));
    tokio::fs::write(&target, bytes)
        .await
        .map_err(|error| format!("写入同步壁纸失败: {error}"))?;
    Ok(target)
}
