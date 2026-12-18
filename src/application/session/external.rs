use crate::{
    application::{Application, ApplicationResult, network_config::CONFIG_WRITE},
    data_context::DATA_CONTEXT,
    domain::network_config::NetworkConfigs,
    domain::session::{
        NewSession, Protocol, SessionGroupPlacement, SessionGroupTarget, SessionProfile,
    },
    infrastructure::INFRASTRUCTURE,
};

use super::SessionApplication;
use super::mapping;

impl SessionApplication {
    pub(crate) async fn list_profiles(&self) -> ApplicationResult<Vec<SessionProfile>> {
        INFRASTRUCTURE
            .list_session_profiles()
            .await
            .map_err(|error| format!("读取连接配置失败: {error:#}"))
    }

    pub(crate) async fn find_profile(&self, id: String) -> ApplicationResult<SessionProfile> {
        let missing_id = id.clone();
        INFRASTRUCTURE
            .find_session_profile(id)
            .await
            .map_err(|error| format!("查询连接配置失败: {error:#}"))?
            .ok_or_else(|| format!("连接配置不存在: {missing_id}"))
    }

    pub(super) async fn find_connection_profile(
        &self,
        id: String,
    ) -> ApplicationResult<SessionProfile> {
        let _write = CONFIG_WRITE.lock().await;
        let mut profile = self.find_profile(id).await?;
        resolve_network_configs(&mut profile, &DATA_CONTEXT.network_configs())?;
        Ok(profile)
    }

    pub(crate) async fn create_profile(
        &self,
        mut draft: NewSession,
    ) -> ApplicationResult<SessionProfile> {
        let _write = CONFIG_WRITE.lock().await;
        validate_network_choices(&mut draft)?;
        draft.validate().map_err(str::to_owned)?;
        INFRASTRUCTURE
            .create_session(draft)
            .await
            .map_err(|error| format!("创建连接配置失败: {error:#}"))
    }

    pub(crate) async fn update_profile(
        &self,
        id: String,
        mut draft: NewSession,
    ) -> ApplicationResult<SessionProfile> {
        let _write = CONFIG_WRITE.lock().await;
        validate_network_choices(&mut draft)?;
        draft.validate().map_err(str::to_owned)?;
        INFRASTRUCTURE.close_ssh_reverse_tunnel(&id).await;
        INFRASTRUCTURE
            .update_session(id, draft)
            .await
            .map_err(|error| format!("更新连接配置失败: {error:#}"))
    }

    pub(crate) async fn delete_profile(&self, id: String) -> ApplicationResult<()> {
        self.find_profile(id.clone()).await?;
        INFRASTRUCTURE.close_ssh_reverse_tunnel(&id).await;
        INFRASTRUCTURE
            .delete_session(id)
            .await
            .map_err(|error| format!("删除连接配置失败: {error:#}"))
    }

    pub(crate) async fn list_profile_summaries(
        &self,
    ) -> ApplicationResult<Vec<super::model::ProfileSummary>> {
        self.list_profiles().await.map(|profiles| {
            profiles
                .into_iter()
                .map(mapping::map_profile_summary)
                .collect()
        })
    }

    pub(crate) async fn session_sidebar(&self) -> ApplicationResult<super::model::SessionSidebar> {
        let active_tunnels = INFRASTRUCTURE.active_ssh_reverse_tunnel_ids().await;
        let (profiles, groups) = INFRASTRUCTURE
            .session_sidebar()
            .await
            .map_err(|error| format!("读取会话与分组失败: {error:#}"))?;
        Ok(super::model::SessionSidebar {
            sessions: profiles
                .into_iter()
                .map(|profile| {
                    let tunnel_active = active_tunnels.contains(&profile.id);
                    mapping::map_session_summary(profile, tunnel_active)
                })
                .collect(),
            groups,
        })
    }

    pub(crate) async fn create_session_group(
        &self,
        parent_id: Option<String>,
        name: String,
    ) -> ApplicationResult<String> {
        let name = validated_group_name(&name)?;
        INFRASTRUCTURE
            .create_session_group(parent_id, name)
            .await
            .map_err(|error| format!("新建分组失败: {error:#}"))
    }

    pub(crate) async fn reorder_sidebar_session(
        &self,
        group_id: Option<String>,
        session_id: String,
        target_id: String,
        after: bool,
    ) -> ApplicationResult<()> {
        if session_id == target_id {
            return Ok(());
        }
        INFRASTRUCTURE
            .reorder_sidebar_session(group_id, session_id, target_id, after)
            .await
            .map_err(|error| format!("保存会话排序失败: {error:#}"))
    }

    pub(crate) async fn place_session_group(
        &self,
        id: String,
        placement: SessionGroupPlacement,
    ) -> ApplicationResult<Option<String>> {
        INFRASTRUCTURE
            .place_session_group(id, placement)
            .await
            .map_err(|error| format!("移动分组失败：{error:#}"))
    }

    pub(crate) async fn rename_session_group(
        &self,
        id: String,
        name: String,
    ) -> ApplicationResult<()> {
        INFRASTRUCTURE
            .rename_session_group(id, validated_group_name(&name)?)
            .await
            .map_err(|error| format!("重命名分组失败：{error:#}"))
    }

    pub(crate) async fn delete_session_group(
        &self,
        id: String,
    ) -> ApplicationResult<Option<String>> {
        INFRASTRUCTURE
            .delete_session_group(id)
            .await
            .map_err(|error| format!("删除分组失败：{error:#}"))
    }

    pub(crate) async fn move_session_to_group(
        &self,
        session_id: String,
        mut target: SessionGroupTarget,
    ) -> ApplicationResult<Option<String>> {
        if let SessionGroupTarget::New { name, .. } = &mut target {
            *name = validated_group_name(name)?;
        }
        INFRASTRUCTURE
            .move_session_to_group(session_id, target)
            .await
            .map_err(|error| format!("移动会话失败: {error:#}"))
    }
}

fn validated_group_name(name: &str) -> ApplicationResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("请输入分组名称".to_owned());
    }
    Ok(name.to_owned())
}

fn validate_network_choices(draft: &mut NewSession) -> ApplicationResult<()> {
    let configs = DATA_CONTEXT.network_configs();
    if let Some(id) = draft.proxy_config_id.as_deref() {
        configs.proxy(id)?;
        draft.proxy = None;
    }
    if let Some(id) = draft.ssh_tunnel_config_id.as_deref() {
        configs.tunnel(id)?;
        draft.ssh_reverse_tunnel = None;
    }
    Ok(())
}

fn resolve_network_configs(
    profile: &mut SessionProfile,
    configs: &NetworkConfigs,
) -> ApplicationResult<()> {
    if let Some(id) = profile.proxy_config_id.as_deref() {
        profile.proxy = Some(configs.proxy(id)?.clone());
    }
    if let Some(id) = profile.ssh_tunnel_config_id.as_deref() {
        profile.ssh_reverse_tunnel = Some(configs.tunnel(id)?.clone());
    }
    Ok(())
}

impl Application {
    pub(crate) fn workspace_runtime_available(&self, workspace_id: &str) -> bool {
        let Some(profile) = self.sessions.profile_for_workspace(workspace_id) else {
            return false;
        };
        match profile.protocol {
            Protocol::Ssh => self.ssh.runtime_available(workspace_id),
            Protocol::Sftp | Protocol::Ftp | Protocol::Ftps => {
                self.sftp.runtime_available(workspace_id)
            }
            Protocol::Mysql | Protocol::Pgsql | Protocol::Redis => {
                self.database.runtime_available(workspace_id)
            }
        }
    }
}
