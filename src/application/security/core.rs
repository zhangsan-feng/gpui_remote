use crate::{
    application::ApplicationResult,
    domain::security::VaultStatus,
    event_bus::{EVENT_BUS, refresh_data_context::RefreshDataContext},
    infrastructure::INFRASTRUCTURE,
};

use super::SecurityApplication;

impl SecurityApplication {
    pub(super) fn status_internal(&self) -> ApplicationResult<VaultStatus> {
        INFRASTRUCTURE.vault_status()
    }

    pub(super) async fn unlock_internal(&self, password: String) -> ApplicationResult<VaultStatus> {
        let status = INFRASTRUCTURE.unlock_vault(password).await?;
        let _ = INFRASTRUCTURE.migrate_plaintext_credentials().await;
        let _ = EVENT_BUS
            .refresh_data_context
            .send(RefreshDataContext::NetworkConfigs)
            .await;
        Ok(status)
    }

    pub(super) fn lock_internal(&self) -> ApplicationResult<VaultStatus> {
        INFRASTRUCTURE.lock_vault()
    }

    pub(super) async fn enable_master_password_internal(
        &self,
        new_password: String,
    ) -> ApplicationResult<VaultStatus> {
        let status = INFRASTRUCTURE.enable_master_password(new_password).await?;
        let _ = INFRASTRUCTURE.migrate_plaintext_credentials().await;
        Ok(status)
    }

    pub(super) async fn change_master_password_internal(
        &self,
        current_password: String,
        new_password: String,
    ) -> ApplicationResult<VaultStatus> {
        INFRASTRUCTURE
            .change_master_password(current_password, new_password)
            .await
    }

    pub(super) async fn disable_master_password_internal(
        &self,
        current_password: String,
    ) -> ApplicationResult<VaultStatus> {
        INFRASTRUCTURE
            .disable_master_password(current_password)
            .await
    }
}
