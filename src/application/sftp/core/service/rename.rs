use std::path::PathBuf;

use crate::infrastructure::INFRASTRUCTURE;

use super::{SftpApplication, SftpCommand, remote};

fn validate_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty()
        || matches!(name, "." | "..")
        || name.contains(['/', '\\', '\0', '\r', '\n'])
    {
        return Err("请输入有效的文件或文件夹名称".into());
    }
    Ok(())
}

impl SftpApplication {
    pub(in crate::application::sftp) async fn rename_local_entry(
        &self,
        workspace_id: &str,
        path: PathBuf,
        name: String,
    ) -> Result<(), String> {
        self.ensure_workspace(workspace_id)?;
        validate_name(&name)?;
        if !crate::domain::sftp::is_valid_local_file_name(&name) {
            return Err("本地文件名不受支持".into());
        }
        let old_name = path.file_name().ok_or("无法重命名根目录")?;
        if old_name == name.as_str() {
            return Ok(());
        }
        let new_path = path.with_file_name(&name);
        let runtime = self.runtime(workspace_id)?;
        let _navigation = runtime.local_navigation.lock().await;
        log::debug!(
            "SFTP 本地重命名: workspace_id={workspace_id}, old={}, new={}",
            path.display(),
            new_path.display()
        );
        INFRASTRUCTURE
            .rename_local_path(path, new_path)
            .await
            .map_err(|error| {
                log::warn!("SFTP 本地重命名失败: workspace_id={workspace_id}, error={error:#}");
                format!("{error:#}")
            })?;
        let refresh_path = runtime.model.local_snapshot().path;
        if let Err(error) = self
            .refresh_local_directory_if_current(workspace_id, refresh_path)
            .await
        {
            log::warn!("SFTP 本地重命名后刷新失败: workspace_id={workspace_id}, error={error}");
        }
        Ok(())
    }

    pub(in crate::application::sftp) async fn rename_remote_entry(
        &self,
        workspace_id: &str,
        path: String,
        name: String,
    ) -> Result<(), String> {
        self.ensure_workspace(workspace_id)?;
        validate_name(&name)?;
        let (parent, old_name) = path.rsplit_once('/').ok_or("无效的远程路径")?;
        if !path.starts_with('/') || old_name.is_empty() || matches!(old_name, "." | "..") {
            return Err("无法重命名远程根目录".into());
        }
        if old_name == name {
            return Ok(());
        }
        let new_path =
            remote::join_remote_path(if parent.is_empty() { "/" } else { parent }, &name);
        let runtime = self.runtime(workspace_id)?;
        let (complete, result) = tokio::sync::oneshot::channel();
        runtime
            .commands
            .send(SftpCommand::Rename {
                old_path: path,
                new_path,
                complete,
            })
            .map_err(|_| "SFTP 连接已关闭".to_owned())?;
        result.await.map_err(|_| "SFTP 连接已关闭".to_owned())?
    }
}
