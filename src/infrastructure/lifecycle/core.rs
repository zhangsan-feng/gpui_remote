use std::fs::{File, OpenOptions, TryLockError};

use crate::infrastructure::{InfrastructureContext, Storage, paths};

impl InfrastructureContext {
    pub(crate) async fn acquire_instance_lock(&self) -> Result<Option<File>, String> {
        let path = paths::get().data.join("process.lock");
        tokio::task::spawn_blocking(move || {
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&path)
                .map_err(|error| format!("无法打开进程锁文件 {}: {error}", path.display()))?;

            // Leave the file in place so every instance locks the same file.
            match file.try_lock() {
                Ok(()) => Ok(Some(file)),
                Err(TryLockError::WouldBlock) => Ok(None),
                Err(TryLockError::Error(error)) => {
                    Err(format!("无法锁定进程锁文件 {}: {error}", path.display()))
                }
            }
        })
        .await
        .map_err(|error| format!("进程文件锁任务失败: {error}"))?
    }

    pub(crate) async fn initialize(&self) -> Result<(), String> {
        tokio::task::spawn_blocking(crate::infrastructure::security::initialize)
            .await
            .map_err(|error| format!("初始化凭据加密库任务失败: {error}"))??;
        self.inner
            .storage
            .get_or_try_init(|| async {
                tokio::task::spawn_blocking(Storage::new)
                    .await
                    .map_err(|error| format!("初始化 SQLite 任务失败: {error}"))?
                    .map_err(|error| format!("初始化 SQLite 失败: {error:#}"))
            })
            .await?;
        log::info!("infrastructure_initialized");
        Ok(())
    }
}
