use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
};

use crate::{
    application::{Application, ApplicationResult},
    data_context::{DATA_CONTEXT, WorkspaceSummary},
    domain::{
        session::{Protocol, SessionProfile},
        terminal::TerminalStatus,
    },
    event_bus::{EVENT_BUS, gui_event::GuiEvent},
    infrastructure::INFRASTRUCTURE,
};
use uuid::Uuid;

use super::{SessionApplication, SessionState, model::SshTunnelWorkspaceSummary};

impl SessionApplication {
    pub(crate) fn new() -> Self {
        Self {
            inner: Arc::new(SessionState {
                profiles: RwLock::new(HashMap::new()),
                tunnel_lifecycle: tokio::sync::Mutex::new(()),
            }),
        }
    }

    pub(crate) fn register(
        &self,
        workspace_id: String,
        profile: SessionProfile,
        is_ssh_tunnel: bool,
        terminal_error: Option<String>,
    ) -> ApplicationResult<()> {
        let mut profiles = self
            .inner
            .profiles
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if profiles.contains_key(&workspace_id) {
            return Err(format!("会话已打开: {workspace_id}"));
        }
        profiles.insert(workspace_id.clone(), profile.clone());
        log::info!(
            "Workspace registered: workspace_id={}, profile_id={}, title={:?}, title_empty={}",
            workspace_id,
            profile.id,
            profile.name,
            profile.name.trim().is_empty()
        );
        let summary = WorkspaceSummary {
            workspace_id: workspace_id.clone(),
            profile_id: profile.id,
            connection_protocol: profile.connection_protocol,
            title: profile.name,
            host: profile.host,
            protocol: profile.protocol,
            is_ssh_tunnel,
            status: if terminal_error.is_some() {
                TerminalStatus::Failed
            } else {
                TerminalStatus::Connecting
            },
            terminal_revision: 0,
            sftp_revision: 0,
            database_revision: 0,
        };
        if let Err(error) = DATA_CONTEXT.open_workspace(summary, terminal_error) {
            profiles.remove(&workspace_id);
            return Err(error);
        }
        Ok(())
    }

    pub async fn close(&self, workspace_id: &str) -> ApplicationResult<()> {
        let mut profiles = self
            .inner
            .profiles
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let profile = profiles
            .remove(workspace_id)
            .ok_or_else(|| format!("会话不存在: {workspace_id}"))?;
        if let Err(error) = DATA_CONTEXT.close_workspace(workspace_id) {
            profiles.insert(workspace_id.to_owned(), profile);
            return Err(error);
        }
        Ok(())
    }

    pub async fn select(&self, workspace_id: Option<String>) -> ApplicationResult<()> {
        DATA_CONTEXT.select_workspace(workspace_id)
    }

    pub fn profile_for_workspace(&self, workspace_id: &str) -> Option<SessionProfile> {
        self.inner
            .profiles
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(workspace_id)
            .cloned()
    }
}

impl Application {
    pub(crate) async fn open_ssh_tunnel(
        &self,
        profile_id: String,
    ) -> ApplicationResult<SshTunnelWorkspaceSummary> {
        let profile = self.sessions.find_connection_profile(profile_id).await?;
        self.open_ssh_tunnel_for_profile(profile).await
    }

    pub(crate) async fn open_ssh_tunnel_workspace(
        &self,
        profile_id: String,
    ) -> ApplicationResult<()> {
        let mut profile = self.sessions.find_connection_profile(profile_id).await?;
        if let Err(error) = self.open_ssh_tunnel_for_profile(profile.clone()).await {
            log::warn!(
                "打开 SSH 隧道会话失败: profile_id={}, error={error}",
                profile.id
            );
            profile.protocol = Protocol::Ssh;
            self.sessions
                .register(Uuid::new_v4().to_string(), profile, true, Some(error))?;
        }
        Ok(())
    }

    async fn open_ssh_tunnel_for_profile(
        &self,
        profile: SessionProfile,
    ) -> ApplicationResult<SshTunnelWorkspaceSummary> {
        let _lifecycle = self.sessions.inner.tunnel_lifecycle.lock().await;
        let profile_id = profile.id.clone();
        let remote_port = profile
            .ssh_reverse_tunnel
            .as_ref()
            .map(|tunnel| tunnel.remote_port)
            .ok_or_else(|| "请先在连接配置的 SSH 隧道页填写转发参数".to_owned())?;

        self.ssh.open_reverse_tunnel(&profile).await?;
        let workspace = self
            .open_profile_workspace(profile.clone(), Protocol::Ssh, Some(remote_port))
            .await;
        let workspace_id = match workspace {
            Ok(workspace_id) => {
                EVENT_BUS.gui_event.broadcast(GuiEvent::UpdateSession);
                workspace_id
            }
            Err(error) => {
                self.close_unused_ssh_tunnel(&profile_id).await;
                return Err(error);
            }
        };

        Ok(SshTunnelWorkspaceSummary {
            workspace_id,
            profile_id,
            ip: profile.host,
            title: profile.name,
            remote_port,
        })
    }

    pub(crate) async fn close_ssh_tunnel(&self, profile_id: String) -> ApplicationResult<()> {
        let _lifecycle = self.sessions.inner.tunnel_lifecycle.lock().await;
        self.ssh.close_reverse_tunnel(profile_id).await?;
        EVENT_BUS.gui_event.broadcast(GuiEvent::UpdateSession);
        Ok(())
    }

    async fn close_unused_ssh_tunnel(&self, profile_id: &str) {
        let in_use = DATA_CONTEXT
            .workspace_snapshot()
            .workspaces
            .iter()
            .any(|workspace| {
                workspace.is_ssh_tunnel
                    && workspace.profile_id == profile_id
                    && workspace.status != TerminalStatus::Failed
            });
        if !in_use {
            INFRASTRUCTURE.close_ssh_reverse_tunnel(profile_id).await;
            EVENT_BUS.gui_event.broadcast(GuiEvent::UpdateSession);
        }
    }

    pub async fn open_session(
        &self,
        profile_id: String,
        protocol: Protocol,
        ip: String,
        title: String,
    ) -> ApplicationResult<String> {
        let profile = self
            .sessions
            .find_connection_profile(profile_id.clone())
            .await?;
        if profile.host != ip || profile.name != title {
            return Err(format!(
                "连接配置与 ip/title 不匹配: {profile_id}，请确认 ip 和 title"
            ));
        }
        if !profile.connection_protocol.supports(protocol) {
            return Err(format!(
                "连接类型 {} 暂不支持打开 {} 视图",
                profile.connection_protocol, protocol
            ));
        }
        self.open_profile_workspace(profile, protocol, None).await
    }

    async fn open_profile_workspace(
        &self,
        mut profile: SessionProfile,
        protocol: Protocol,
        tunnel_proxy_exports: Option<u16>,
    ) -> ApplicationResult<String> {
        profile.protocol = protocol;
        let workspace_id = Uuid::new_v4().to_string();
        if self.sessions.profile_for_workspace(&workspace_id).is_some() {
            return Err(format!("会话已打开: {workspace_id}"));
        }

        self.sessions.register(
            workspace_id.clone(),
            profile.clone(),
            tunnel_proxy_exports.is_some(),
            None,
        )?;
        let open_result = match protocol {
            Protocol::Ssh => self.ssh.open(workspace_id.clone(), profile).await,
            Protocol::Sftp | Protocol::Ftp | Protocol::Ftps => {
                self.sftp.open(workspace_id.clone(), profile).await
            }
            Protocol::Mysql | Protocol::Pgsql | Protocol::Redis => {
                self.database.open(workspace_id.clone(), profile).await
            }
        };
        if let Err(error) = open_result {
            match protocol {
                Protocol::Ssh => {
                    let _ = self.ssh.close(&workspace_id).await;
                }
                Protocol::Sftp | Protocol::Ftp | Protocol::Ftps => {
                    let _ = self.sftp.close(&workspace_id).await;
                }
                Protocol::Mysql | Protocol::Pgsql | Protocol::Redis => {
                    let _ = self.database.close(&workspace_id).await;
                }
            }
            let _ = self.sessions.close(&workspace_id).await;
            return Err(error);
        }
        if let Some(remote_port) = tunnel_proxy_exports
            && let Err(error) = self
                .ssh
                .set_tunnel_proxy_environment(&workspace_id, remote_port)
                .await
        {
            let _ = self.ssh.close(&workspace_id).await;
            let _ = self.sessions.close(&workspace_id).await;
            return Err(format!("发送 SSH 隧道代理环境变量失败: {error}"));
        }
        Ok(workspace_id)
    }

    pub async fn close_session(&self, workspace_id: &str) -> ApplicationResult<()> {
        let profile = self
            .sessions
            .profile_for_workspace(workspace_id)
            .ok_or_else(|| format!("会话不存在: {workspace_id}"))?;
        if matches!(
            profile.protocol,
            Protocol::Mysql | Protocol::Pgsql | Protocol::Redis
        ) {
            let close_result = self.database.close(workspace_id).await;
            let session_result = self.sessions.close(workspace_id).await;
            return match (close_result, session_result) {
                (Ok(()), Ok(())) => Ok(()),
                (Err(close_error), Ok(())) => Err(close_error),
                (Ok(()), Err(session_error)) => Err(session_error),
                (Err(close_error), Err(session_error)) => Err(format!(
                    "关闭数据库连接失败，且清理会话状态失败: {close_error}; {session_error}"
                )),
            };
        }
        if profile.protocol.is_file_transfer() {
            // Revoke the published workspace before cleanup so pending SFTP IO
            // cannot make a closing workspace appear active again.
            self.sessions.close(workspace_id).await?;
            return self.sftp.close(workspace_id).await;
        }
        if DATA_CONTEXT
            .workspace_summary(workspace_id)
            .is_some_and(|workspace| workspace.is_ssh_tunnel)
        {
            let _lifecycle = self.sessions.inner.tunnel_lifecycle.lock().await;
            self.ssh.close_if_present(workspace_id);
            self.sessions.close(workspace_id).await?;
            self.close_unused_ssh_tunnel(&profile.id).await;
            return Ok(());
        }
        match profile.protocol {
            Protocol::Ssh => self.ssh.close(workspace_id).await?,
            Protocol::Sftp
            | Protocol::Ftp
            | Protocol::Ftps
            | Protocol::Mysql
            | Protocol::Pgsql
            | Protocol::Redis => unreachable!(),
        }
        self.sessions.close(workspace_id).await
    }
}
