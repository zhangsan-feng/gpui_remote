use crate::{
    application::{Application, ApplicationResult},
    domain::lan_sync::{FullConfigSnapshot, LanSyncSettings, LanSyncStatus},
};

use super::LanSyncApplication;

impl LanSyncApplication {
    pub(crate) async fn initialize(&self, application: Application) -> ApplicationResult<()> {
        self.initialize_internal(application).await
    }

    pub(crate) async fn shutdown(&self) {
        self.shutdown_internal().await;
    }

    pub(crate) async fn current_settings(&self) -> ApplicationResult<LanSyncSettings> {
        self.current_settings_internal().await
    }

    pub(crate) async fn update_settings(
        &self,
        settings: LanSyncSettings,
    ) -> ApplicationResult<LanSyncStatus> {
        self.update_settings_internal(settings).await
    }

    pub(crate) async fn scan_peers(&self) -> ApplicationResult<LanSyncStatus> {
        self.scan_peers_internal().await
    }

    pub(crate) async fn probe_peer(&self, endpoint: String) -> ApplicationResult<String> {
        self.probe_peer_internal(endpoint).await
    }

    pub(crate) async fn pull_from_peer(
        &self,
        endpoint: String,
        sync_password: String,
    ) -> ApplicationResult<String> {
        self.pull_from_peer_internal(endpoint, sync_password).await
    }

    pub(crate) async fn push_to_peer(
        &self,
        endpoint: String,
        sync_password: String,
    ) -> ApplicationResult<String> {
        self.push_to_peer_internal(endpoint, sync_password).await
    }

    pub(crate) async fn export_full_snapshot(&self) -> ApplicationResult<FullConfigSnapshot> {
        self.export_full_snapshot_internal().await
    }

    pub(crate) async fn apply_full_snapshot(
        &self,
        snapshot: FullConfigSnapshot,
    ) -> ApplicationResult<String> {
        self.apply_full_snapshot_internal(snapshot).await
    }

    pub(crate) async fn record_sync_event(&self, summary: String) {
        self.record_sync_event_internal(summary).await;
    }
}
