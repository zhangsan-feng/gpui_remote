use crate::{application::ApplicationResult, domain::security::VaultStatus};

use super::SecurityApplication;

impl SecurityApplication {
    pub(crate) fn status(&self) -> ApplicationResult<VaultStatus> {
        self.status_internal()
    }

    pub(crate) async fn unlock(&self, password: String) -> ApplicationResult<VaultStatus> {
        self.unlock_internal(password).await
    }

    pub(crate) fn lock(&self) -> ApplicationResult<VaultStatus> {
        self.lock_internal()
    }

    pub(crate) async fn enable_master_password(
        &self,
        new_password: String,
    ) -> ApplicationResult<VaultStatus> {
        self.enable_master_password_internal(new_password).await
    }

    pub(crate) async fn change_master_password(
        &self,
        current_password: String,
        new_password: String,
    ) -> ApplicationResult<VaultStatus> {
        self.change_master_password_internal(current_password, new_password)
            .await
    }

    pub(crate) async fn disable_master_password(
        &self,
        current_password: String,
    ) -> ApplicationResult<VaultStatus> {
        self.disable_master_password_internal(current_password)
            .await
    }
}
