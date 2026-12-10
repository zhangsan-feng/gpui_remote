use crate::{domain::security::VaultStatus, infrastructure::InfrastructureContext};

impl InfrastructureContext {
    pub(crate) fn vault_status(&self) -> Result<VaultStatus, String> {
        Ok(super::vault()?.status())
    }

    pub(crate) async fn unlock_vault(&self, password: String) -> Result<VaultStatus, String> {
        tokio::task::spawn_blocking(move || super::vault()?.unlock_with_master_password(&password))
            .await
            .map_err(|error| format!("解锁凭据库任务失败: {error}"))?
    }

    pub(crate) fn lock_vault(&self) -> Result<VaultStatus, String> {
        super::vault()?.lock()
    }

    pub(crate) async fn enable_master_password(
        &self,
        new_password: String,
    ) -> Result<VaultStatus, String> {
        tokio::task::spawn_blocking(move || super::vault()?.enable_master_password(&new_password))
            .await
            .map_err(|error| format!("启用主密码任务失败: {error}"))?
    }

    pub(crate) async fn change_master_password(
        &self,
        current_password: String,
        new_password: String,
    ) -> Result<VaultStatus, String> {
        tokio::task::spawn_blocking(move || {
            super::vault()?.change_master_password(&current_password, &new_password)
        })
        .await
        .map_err(|error| format!("修改主密码任务失败: {error}"))?
    }

    pub(crate) async fn disable_master_password(
        &self,
        current_password: String,
    ) -> Result<VaultStatus, String> {
        tokio::task::spawn_blocking(move || {
            super::vault()?.disable_master_password(&current_password)
        })
        .await
        .map_err(|error| format!("关闭主密码任务失败: {error}"))?
    }
}
