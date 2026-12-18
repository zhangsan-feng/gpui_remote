use crate::{
    application::ports::SessionRepositoryFuture,
    domain::session::{
        NewSession, SessionGroup, SessionGroupPlacement, SessionGroupTarget, SessionProfile,
        SftpSessionState,
    },
    domain::sftp::{TransferIgnorePaths, TransferIgnoreRules},
    infrastructure::InfrastructureContext,
};

use super::Storage;

impl InfrastructureContext {
    pub(crate) async fn session_sidebar(
        &self,
    ) -> anyhow::Result<(Vec<SessionProfile>, Vec<SessionGroup>)> {
        let repository = self.storage()?.session.clone();
        tokio::task::spawn_blocking(move || repository.session_sidebar()).await?
    }

    pub(crate) async fn create_session_group(
        &self,
        parent_id: Option<String>,
        name: String,
    ) -> anyhow::Result<String> {
        let repository = self.storage()?.session.clone();
        tokio::task::spawn_blocking(move || {
            repository.create_session_group(parent_id.as_deref(), &name)
        })
        .await?
    }

    pub(crate) async fn move_session_to_group(
        &self,
        session_id: String,
        target: SessionGroupTarget,
    ) -> anyhow::Result<Option<String>> {
        let repository = self.storage()?.session.clone();
        tokio::task::spawn_blocking(move || repository.move_session_to_group(&session_id, target))
            .await?
    }

    pub(crate) async fn place_session_group(
        &self,
        id: String,
        placement: SessionGroupPlacement,
    ) -> anyhow::Result<Option<String>> {
        let repository = self.storage()?.session.clone();
        tokio::task::spawn_blocking(move || repository.place_session_group(&id, placement)).await?
    }

    pub(crate) async fn rename_session_group(
        &self,
        id: String,
        name: String,
    ) -> anyhow::Result<()> {
        let repository = self.storage()?.session.clone();
        tokio::task::spawn_blocking(move || repository.rename_session_group(&id, &name)).await?
    }

    pub(crate) async fn delete_session_group(&self, id: String) -> anyhow::Result<Option<String>> {
        let repository = self.storage()?.session.clone();
        tokio::task::spawn_blocking(move || repository.delete_session_group(&id)).await?
    }

    pub(crate) async fn reorder_sidebar_session(
        &self,
        group_id: Option<String>,
        session_id: String,
        target_id: String,
        after: bool,
    ) -> anyhow::Result<()> {
        let repository = self.storage()?.session.clone();
        tokio::task::spawn_blocking(move || {
            repository.reorder_sidebar_session(group_id.as_deref(), &session_id, &target_id, after)
        })
        .await?
    }

    pub(super) fn storage(&self) -> anyhow::Result<&Storage> {
        self.inner
            .storage
            .get()
            .ok_or_else(|| anyhow::anyhow!("基础设施尚未初始化"))
    }

    pub(crate) fn list_session_profiles(&self) -> SessionRepositoryFuture<Vec<SessionProfile>> {
        let context = self.clone();
        Box::pin(async move {
            let repository = context.storage()?.session.clone();
            tokio::task::spawn_blocking(move || repository.list_sessions()).await?
        })
    }

    pub(crate) fn find_session_profile(
        &self,
        id: String,
    ) -> SessionRepositoryFuture<Option<SessionProfile>> {
        let context = self.clone();
        Box::pin(async move {
            let repository = context.storage()?.session.clone();
            tokio::task::spawn_blocking(move || repository.find_session(&id)).await?
        })
    }

    pub(crate) fn create_session(
        &self,
        draft: NewSession,
    ) -> SessionRepositoryFuture<SessionProfile> {
        let context = self.clone();
        Box::pin(async move {
            let repository = context.storage()?.session.clone();
            tokio::task::spawn_blocking(move || repository.insert_session(draft)).await?
        })
    }

    pub(crate) fn update_session(
        &self,
        id: String,
        draft: NewSession,
    ) -> SessionRepositoryFuture<SessionProfile> {
        let context = self.clone();
        Box::pin(async move {
            let repository = context.storage()?.session.clone();
            tokio::task::spawn_blocking(move || repository.update_session(&id, draft)).await?
        })
    }

    pub(crate) fn delete_session(&self, id: String) -> SessionRepositoryFuture<()> {
        let context = self.clone();
        Box::pin(async move {
            let repository = context.storage()?.session.clone();
            tokio::task::spawn_blocking(move || repository.delete_session(&id)).await?
        })
    }

    pub(crate) fn read_sftp_state(
        &self,
        id: String,
    ) -> SessionRepositoryFuture<Option<SftpSessionState>> {
        let context = self.clone();
        Box::pin(async move {
            let repository = context.storage()?.session.clone();
            tokio::task::spawn_blocking(move || repository.read_sftp_state(&id)).await?
        })
    }

    pub(crate) async fn update_transfer_ignores(
        &self,
        profile_id: String,
        paths: TransferIgnorePaths,
        ignored: bool,
    ) -> anyhow::Result<TransferIgnoreRules> {
        let repository = self.storage()?.session.clone();
        tokio::task::spawn_blocking(move || {
            repository.update_transfer_ignores(&profile_id, paths, ignored)
        })
        .await?
    }

    pub(crate) fn update_sftp_local_path(
        &self,
        id: String,
        path: std::path::PathBuf,
    ) -> SessionRepositoryFuture<()> {
        let context = self.clone();
        Box::pin(async move {
            let repository = context.storage()?.session.clone();
            tokio::task::spawn_blocking(move || repository.update_sftp_local_path(&id, &path))
                .await?
        })
    }

    pub(crate) fn update_sftp_remote_path(
        &self,
        id: String,
        path: String,
    ) -> SessionRepositoryFuture<()> {
        let context = self.clone();
        Box::pin(async move {
            let repository = context.storage()?.session.clone();
            tokio::task::spawn_blocking(move || repository.update_sftp_remote_path(&id, &path))
                .await?
        })
    }
}

impl InfrastructureContext {
    pub(crate) async fn load_network_configs(
        &self,
    ) -> Result<crate::domain::network_config::NetworkConfigs, String> {
        let repository = self.storage().map_err(|e| e.to_string())?.session.clone();
        tokio::task::spawn_blocking(move || repository.load_network_configs())
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }

    pub(crate) async fn save_network_configs(
        &self,
        configs: crate::domain::network_config::NetworkConfigs,
        deleted: Option<(bool, String)>,
    ) -> Result<(), String> {
        let repository = self.storage().map_err(|e| e.to_string())?.session.clone();
        tokio::task::spawn_blocking(move || repository.save_network_configs(&configs, deleted))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }

    pub(crate) async fn export_sqlite_snapshot(
        &self,
    ) -> Result<super::SqliteSyncSnapshot, String> {
        let repository = self.storage().map_err(|e| e.to_string())?.session.clone();
        tokio::task::spawn_blocking(move || repository.export_sqlite_snapshot())
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }

    pub(crate) async fn merge_sqlite_snapshot(
        &self,
        snapshot: super::SqliteSyncSnapshot,
    ) -> Result<super::SqliteMergeStats, String> {
        let repository = self.storage().map_err(|e| e.to_string())?.session.clone();
        tokio::task::spawn_blocking(move || repository.merge_sqlite_snapshot(snapshot))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }

    pub(crate) async fn migrate_plaintext_credentials(&self) -> Result<usize, String> {
        let repository = self.storage().map_err(|e| e.to_string())?.session.clone();
        tokio::task::spawn_blocking(move || repository.migrate_plaintext_credentials())
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }

    pub(crate) async fn load_known_hosts(
        &self,
    ) -> Result<std::collections::BTreeMap<String, String>, String> {
        tokio::task::spawn_blocking(super::load_known_hosts)
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }

    pub(crate) async fn merge_known_hosts(
        &self,
        known_hosts: std::collections::BTreeMap<String, String>,
    ) -> Result<usize, String> {
        tokio::task::spawn_blocking(move || super::merge_known_hosts(&known_hosts))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }
}
