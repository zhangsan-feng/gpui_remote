use tokio::sync::watch;

use crate::{
    application::Application,
    domain::lan_sync::{FullConfigSnapshot, LanSyncSettings, LanSyncStatus},
    infrastructure::InfrastructureContext,
};

impl InfrastructureContext {
    pub(crate) fn subscribe_lan_sync_status(&self) -> watch::Receiver<LanSyncStatus> {
        self.inner.lan_sync.subscribe_status()
    }

    pub(crate) async fn load_lan_sync_settings(&self) -> Result<LanSyncSettings, String> {
        self.inner.lan_sync.load_settings().await
    }

    pub(crate) async fn initialize_lan_sync(
        &self,
        application: Application,
    ) -> Result<LanSyncStatus, String> {
        self.inner.lan_sync.initialize(application).await
    }

    pub(crate) async fn update_lan_sync_settings(
        &self,
        settings: LanSyncSettings,
        application: Application,
    ) -> Result<LanSyncStatus, String> {
        self.inner.lan_sync.update(settings, application).await
    }

    pub(crate) async fn save_lan_sync_last_peer(&self, peer_address: String) -> Result<(), String> {
        self.inner.lan_sync.save_last_peer_address(peer_address).await
    }

    pub(crate) async fn record_lan_sync_event(&self, summary: String) {
        self.inner.lan_sync.record_sync_event(summary).await;
    }

    pub(crate) async fn scan_lan_sync_peers(&self) -> Result<LanSyncStatus, String> {
        self.inner.lan_sync.scan_peers().await
    }

    pub(crate) async fn probe_lan_sync_peer(&self, endpoint: &str) -> Result<String, String> {
        self.inner.lan_sync.probe_peer(endpoint).await
    }

    pub(crate) async fn pull_lan_sync_snapshot(
        &self,
        endpoint: &str,
        sync_password: &str,
    ) -> Result<(String, FullConfigSnapshot), String> {
        self.inner
            .lan_sync
            .pull_from_peer(endpoint, sync_password)
            .await
    }

    pub(crate) async fn push_lan_sync_snapshot(
        &self,
        endpoint: &str,
        sync_password: &str,
        snapshot: &FullConfigSnapshot,
    ) -> Result<String, String> {
        self.inner
            .lan_sync
            .push_to_peer(endpoint, sync_password, snapshot)
            .await
    }

    pub(crate) async fn shutdown_lan_sync(&self) {
        self.inner.lan_sync.shutdown().await;
    }
}
