use std::path::PathBuf;

use crate::{
    application::{
        ApplicationResult,
        session::validation,
        sftp::{RemoteDeleteItem, mapping},
    },
    data_context::{SftpDirectorySummary, SftpTransferSummary, SftpWatchSummary},
    domain::sftp::TransferIgnorePaths,
};

use super::{BrowseDirectory, BrowseDirectoryEntry, SftpApplication};

impl From<SftpDirectorySummary> for BrowseDirectory {
    fn from(directory: SftpDirectorySummary) -> Self {
        Self {
            path: directory.path,
            children: directory
                .entries
                .into_iter()
                .filter(|entry| entry.is_directory)
                .map(|entry| BrowseDirectoryEntry {
                    name: entry.name,
                    path: entry.path,
                })
                .collect(),
        }
    }
}

impl SftpApplication {
    pub(crate) async fn set_transfer_ignores(
        &self,
        profile_id: String,
        paths: TransferIgnorePaths,
        ignored: bool,
    ) -> ApplicationResult<()> {
        self.save_transfer_ignores(profile_id, paths, ignored).await
    }

    pub(crate) async fn browse_local_path(
        &self,
        path: String,
    ) -> ApplicationResult<BrowseDirectory> {
        self.browse_local_directory(path.into())
            .await
            .map(Into::into)
    }

    pub(crate) async fn browse_remote_path(
        &self,
        workspace_id: &str,
        path: String,
    ) -> ApplicationResult<BrowseDirectory> {
        self.browse_remote_directory(workspace_id, path)
            .await
            .map(Into::into)
    }

    pub(crate) async fn browse_local_entries(
        &self,
        path: String,
    ) -> ApplicationResult<SftpDirectorySummary> {
        self.browse_local_directory(path.into()).await
    }

    pub(crate) async fn browse_remote_entries(
        &self,
        workspace_id: &str,
        path: String,
    ) -> ApplicationResult<SftpDirectorySummary> {
        self.browse_remote_directory(workspace_id, path).await
    }

    #[cfg(windows)]
    pub(crate) async fn browse_local_drives(&self) -> ApplicationResult<Vec<String>> {
        crate::infrastructure::INFRASTRUCTURE
            .local_drive_roots()
            .await
            .map_err(|error| format!("读取本地磁盘失败: {error:#}"))
    }

    pub(crate) async fn rename_local_path_checked(
        &self, workspace_id: String, path: PathBuf, name: String,
    ) -> ApplicationResult<()> {
        self.rename_local_entry(&workspace_id, path, name).await
    }

    pub(crate) async fn rename_remote_path_checked(
        &self, workspace_id: String, path: String, name: String,
    ) -> ApplicationResult<()> {
        self.rename_remote_entry(&workspace_id, path, name).await
    }

    pub(crate) async fn delete_local_paths_checked(
        &self,
        workspace_id: String,
        paths: Vec<std::path::PathBuf>,
    ) -> ApplicationResult<()> {
        self.delete_local_paths(&workspace_id, paths)
            .await
            .map(|_| ())
    }

    pub(crate) async fn delete_remote_paths_checked(
        &self,
        workspace_id: String,
        items: Vec<RemoteDeleteItem>,
    ) -> ApplicationResult<()> {
        self.delete_remote_paths(&workspace_id, items).await
    }

    pub(crate) async fn change_local_directory_checked(
        &self,
        workspace_id: String,
        ip: String,
        title: String,
        path: String,
    ) -> ApplicationResult<()> {
        validation::validate_file_session(&self.sessions, &workspace_id, &ip, &title)?;
        self.change_local_directory(&workspace_id, path.into())
            .await
            .map(|_| ())
    }

    pub(crate) async fn change_remote_directory_checked(
        &self,
        workspace_id: String,
        ip: String,
        title: String,
        path: String,
    ) -> ApplicationResult<()> {
        validation::validate_file_session(&self.sessions, &workspace_id, &ip, &title)?;
        self.change_remote_directory(&workspace_id, path)
            .await
            .map(|_| ())
    }

    pub(crate) async fn upload_checked(
        &self,
        workspace_id: String,
        local_paths: Vec<String>,
    ) -> ApplicationResult<SftpTransferSummary> {
        self.enqueue_uploads(
            &workspace_id,
            local_paths.into_iter().map(PathBuf::from).collect(),
            None,
            None,
        )
        .map(mapping::map_transfer_summary)
    }

    pub(crate) fn upload_local_paths(
        &self,
        workspace_id: &str,
        local_paths: Vec<PathBuf>,
        target_remote_directory: Option<String>,
        expected_remote_path: Option<&str>,
    ) -> ApplicationResult<SftpTransferSummary> {
        self.enqueue_uploads(
            workspace_id,
            local_paths,
            target_remote_directory,
            expected_remote_path,
        )
        .map(mapping::map_transfer_summary)
    }

    pub(crate) async fn download_checked(
        &self,
        workspace_id: String,
        remote_paths: Vec<String>,
    ) -> ApplicationResult<SftpTransferSummary> {
        self.download(&workspace_id, remote_paths)
            .await
            .map(mapping::map_transfer_summary)
    }

    pub(crate) async fn download_expanded_entry(
        &self,
        workspace_id: String,
        remote_path: String,
        target_local_directory: Option<PathBuf>,
    ) -> ApplicationResult<SftpTransferSummary> {
        self.download_entries(&workspace_id, vec![remote_path], target_local_directory, true)
            .await
            .map(mapping::map_transfer_summary)
    }

    pub(crate) async fn cancel_transfer_checked(
        &self,
        workspace_id: String,
        transfer_id: u64,
    ) -> ApplicationResult<()> {
        self.cancel_transfer(&workspace_id, transfer_id)
    }

    pub(crate) async fn retry_transfer_checked(
        &self,
        workspace_id: String,
        transfer_id: u64,
    ) -> ApplicationResult<()> {
        self.retry_transfer(&workspace_id, transfer_id).await
    }

    pub(crate) async fn start_local_watch(
        &self,
        workspace_id: String,
        ip: String,
        title: String,
        local_path: String,
    ) -> ApplicationResult<SftpWatchSummary> {
        validation::validate_file_session(&self.sessions, &workspace_id, &ip, &title)?;
        self.listen_local_directory(&workspace_id, local_path.into())
            .await
    }

    pub(crate) async fn stop_local_watch(
        &self,
        workspace_id: String,
        ip: String,
        title: String,
        local_path: String,
    ) -> ApplicationResult<()> {
        validation::validate_file_session(&self.sessions, &workspace_id, &ip, &title)?;
        self.stop_listening_local_directory(&workspace_id, local_path.as_ref())
            .await
    }
}
