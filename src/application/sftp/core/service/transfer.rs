use std::path::PathBuf;

use tokio::sync::oneshot;

use super::SftpApplication;
use crate::application::sftp::core::{SftpCommand, TransferRecord, TransferRequest, remote};

impl SftpApplication {
    pub(in crate::application::sftp) fn enqueue_uploads(
        &self,
        workspace_id: &str,
        local_paths: Vec<PathBuf>,
        target_remote_directory: Option<String>,
        expected_remote_path: Option<&str>,
    ) -> Result<Vec<TransferRecord>, String> {
        if local_paths.is_empty() {
            return Err("至少需要一个本地路径".to_owned());
        }
        let runtime = self.runtime(workspace_id)?;
        let current_remote_path = runtime.model.snapshot().path;
        if current_remote_path.is_empty() {
            return Err("SFTP 尚未进入远程目录".to_owned());
        }
        if expected_remote_path.is_some_and(|expected| expected != current_remote_path) {
            return Err("远程目录已切换，请重新拖入要上传的文件或文件夹".to_owned());
        }
        let remote_path = target_remote_directory
            .filter(|path| !path.is_empty())
            .unwrap_or(current_remote_path);
        let ignore_rules = runtime.model.ignore_rules();
        let mut ids = Vec::new();
        for path in local_paths {
            let path = dunce::simplified(&path).to_owned();
            let Some(name) = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
            else {
                continue;
            };
            let transfer_id = runtime.model.next_transfer_id();
            let target = remote::join_remote_path(&remote_path, &name);
            runtime.model.add_transfer(TransferRecord {
                id: transfer_id,
                name,
                direction: "上传".to_owned(),
                ignore_rules: ignore_rules.clone(),
                target: target.clone(),
                request: TransferRequest::Upload {
                    workspace_id: workspace_id.to_owned(),
                    local_path: path.clone(),
                    is_directory: false,
                },
                progress: 0.,
                transferred_bytes: 0,
                total_bytes: 0,
                speed: 0,
                started_at: None,
                speed_updated_at: None,
                status: "排队中".to_owned(),
                error: None,
            });
            if runtime
                .commands
                .send(SftpCommand::Upload {
                    transfer_id,
                    local_path: path,
                    remote_path: target,
                    refresh_path: remote_path.clone(),
                    complete: None,
                })
                .is_err()
            {
                runtime
                    .model
                    .set_transfer_error(transfer_id, "SFTP 连接已关闭".to_owned());
                continue;
            }
            ids.push(transfer_id);
        }
        if ids.is_empty() {
            return Err("没有可加入队列的本地文件或目录".to_owned());
        }
        Ok(runtime.model.transfer_records(&ids))
    }

    pub async fn download(
        &self,
        workspace_id: &str,
        remote_paths: Vec<String>,
    ) -> Result<Vec<TransferRecord>, String> {
        self.download_entries(workspace_id, remote_paths, None, false)
            .await
    }

    pub(in crate::application::sftp) async fn download_entries(
        &self,
        workspace_id: &str,
        remote_paths: Vec<String>,
        target_local_directory: Option<PathBuf>,
        allow_expanded: bool,
    ) -> Result<Vec<TransferRecord>, String> {
        if remote_paths.is_empty() {
            return Err("至少需要一个远程路径".to_owned());
        }
        let runtime = self.runtime(workspace_id)?;
        let local_directory = match target_local_directory {
            Some(path) => dunce::simplified(&path).to_owned(),
            None => self.local_directory_snapshot(workspace_id)?.path,
        };
        let snapshot = runtime.model.snapshot();
        let ignore_rules = runtime.model.ignore_rules();
        let mut ids = Vec::new();
        for remote_path in remote_paths {
            let visible_entry = snapshot
                .entries
                .iter()
                .find(|entry| entry.path == remote_path)
                .map(|entry| (entry.name.clone(), entry.size, entry.is_directory));
            let (name, size, is_directory) = match visible_entry {
                Some(entry) => entry,
                None if allow_expanded => {
                    let (parent, _) = remote_path
                        .rsplit_once('/')
                        .ok_or_else(|| format!("无效的远程路径: {remote_path}"))?;
                    let parent = if parent.is_empty() { "/" } else { parent };
                    let entry = self
                        .browse_remote_directory(workspace_id, parent.to_owned())
                        .await?
                        .entries
                        .into_iter()
                        .find(|entry| entry.path == remote_path)
                        .ok_or_else(|| format!("远程文件或目录已不存在: {remote_path}"))?;
                    (entry.name, entry.size, entry.is_directory)
                }
                None => return Err(format!("当前远程目录不存在路径: {remote_path}")),
            };
            if !crate::domain::sftp::is_valid_local_file_name(&name) {
                return Err(format!("文件名无法保存到本地: {name}"));
            }
            let local_path = local_directory.join(&name);
            let transfer_id = runtime.model.next_transfer_id();
            runtime.model.add_transfer(TransferRecord {
                id: transfer_id,
                name: name.clone(),
                direction: "下载".to_owned(),
                ignore_rules: ignore_rules.clone(),
                target: dunce::simplified(&local_path).display().to_string(),
                request: TransferRequest::Download {
                    workspace_id: workspace_id.to_owned(),
                    remote_path: remote_path.clone(),
                    local_directory: local_directory.clone(),
                    file_name: name,
                    total_size: size,
                    is_directory,
                },
                progress: 0.,
                transferred_bytes: 0,
                total_bytes: 0,
                speed: 0,
                started_at: None,
                speed_updated_at: None,
                status: "排队中".to_owned(),
                error: None,
            });
            let (complete, completion) = oneshot::channel();
            if runtime
                .commands
                .send(SftpCommand::Download {
                    transfer_id,
                    remote_path,
                    local_path,
                    total_size: size,
                    is_directory,
                    complete,
                })
                .is_err()
            {
                runtime
                    .model
                    .set_transfer_error(transfer_id, "SFTP 连接已关闭".to_owned());
                continue;
            }
            let app = self.clone();
            let workspace_id = workspace_id.to_owned();
            let local_directory = local_directory.clone();
            tokio::spawn(async move {
                if completion.await.unwrap_or(false) {
                    let _ = app
                        .refresh_local_directory_if_current(&workspace_id, local_directory)
                        .await;
                }
            });
            ids.push(transfer_id);
        }
        if ids.is_empty() {
            return Err("没有可加入队列的远程文件或目录".to_owned());
        }
        Ok(runtime.model.transfer_records(&ids))
    }

    pub fn cancel_transfer(&self, workspace_id: &str, transfer_id: u64) -> Result<(), String> {
        let runtime = self.runtime(workspace_id)?;
        if runtime.model.request_cancel(transfer_id) {
            Ok(())
        } else {
            Err(format!("不存在可取消的 SFTP 传输: {transfer_id}"))
        }
    }

    pub async fn retry_transfer(&self, workspace_id: &str, transfer_id: u64) -> Result<(), String> {
        let runtime = self.runtime(workspace_id)?;
        let transfer = runtime
            .model
            .find_retryable_transfer(transfer_id)
            .ok_or_else(|| format!("不存在可重试的 SFTP 传输: {transfer_id}"))?;
        let refresh_path = runtime.model.snapshot().path;
        let new_transfer_id = runtime.model.next_transfer_id();

        match transfer.request {
            TransferRequest::Upload {
                local_path,
                is_directory,
                ..
            } => {
                runtime.model.add_transfer(TransferRecord {
                    id: new_transfer_id,
                    name: transfer.name,
                    direction: "上传".to_owned(),
                    ignore_rules: transfer.ignore_rules,
                    target: transfer.target.clone(),
                    request: TransferRequest::Upload {
                        workspace_id: workspace_id.to_owned(),
                        local_path: local_path.clone(),
                        is_directory,
                    },
                    progress: 0.,
                    transferred_bytes: 0,
                    total_bytes: 0,
                    speed: 0,
                    started_at: None,
                    speed_updated_at: None,
                    status: "排队中".to_owned(),
                    error: None,
                });
                if runtime
                    .commands
                    .send(SftpCommand::Upload {
                        transfer_id: new_transfer_id,
                        local_path,
                        remote_path: transfer.target,
                        refresh_path,
                        complete: None,
                    })
                    .is_err()
                {
                    runtime
                        .model
                        .set_transfer_error(new_transfer_id, "SFTP 连接已关闭".to_owned());
                    return Err("SFTP 连接已关闭".to_owned());
                }
            }
            TransferRequest::Download {
                remote_path,
                local_directory,
                file_name,
                total_size,
                is_directory,
                ..
            } => {
                let local_directory = if local_directory.as_os_str().is_empty() {
                    self.local_directory_snapshot(workspace_id)?.path
                } else {
                    local_directory
                };
                let local_path = local_directory.join(&file_name);
                runtime.model.add_transfer(TransferRecord {
                    id: new_transfer_id,
                    name: transfer.name,
                    direction: "下载".to_owned(),
                    ignore_rules: transfer.ignore_rules,
                    target: dunce::simplified(&local_path).display().to_string(),
                    request: TransferRequest::Download {
                        workspace_id: workspace_id.to_owned(),
                        remote_path: remote_path.clone(),
                        local_directory: local_directory.clone(),
                        file_name,
                        total_size,
                        is_directory,
                    },
                    progress: 0.,
                    transferred_bytes: 0,
                    total_bytes: 0,
                    speed: 0,
                    started_at: None,
                    speed_updated_at: None,
                    status: "排队中".to_owned(),
                    error: None,
                });
                let (complete, completion) = oneshot::channel();
                if runtime
                    .commands
                    .send(SftpCommand::Download {
                        transfer_id: new_transfer_id,
                        remote_path,
                        local_path,
                        total_size,
                        is_directory,
                        complete,
                    })
                    .is_err()
                {
                    runtime
                        .model
                        .set_transfer_error(new_transfer_id, "SFTP 连接已关闭".to_owned());
                    return Err("SFTP 连接已关闭".to_owned());
                }
                let app = self.clone();
                let workspace_id = workspace_id.to_owned();
                tokio::spawn(async move {
                    if completion.await.unwrap_or(false) {
                        let _ = app
                            .refresh_local_directory_if_current(&workspace_id, local_directory)
                            .await;
                    }
                });
            }
        }

        Ok(())
    }

    pub(crate) fn upload_path_to_remote(
        &self,
        workspace_id: &str,
        local_path: PathBuf,
        remote_path: String,
    ) -> Option<oneshot::Receiver<bool>> {
        let runtime = self.runtime(workspace_id).ok()?;
        if runtime.commands.is_closed() {
            return None;
        }
        let name = local_path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())?;
        let transfer_id = runtime.model.next_transfer_id();
        runtime.model.add_transfer(TransferRecord {
            id: transfer_id,
            name,
            direction: "上传".to_owned(),
            ignore_rules: runtime.model.ignore_rules(),
            target: remote_path.clone(),
            request: TransferRequest::Upload {
                workspace_id: workspace_id.to_owned(),
                local_path: local_path.clone(),
                is_directory: false,
            },
            progress: 0.,
            transferred_bytes: 0,
            total_bytes: 0,
            speed: 0,
            started_at: None,
            speed_updated_at: None,
            status: "排队中".to_owned(),
            error: None,
        });
        let refresh_path = runtime.model.snapshot().path;
        let (complete, completion) = oneshot::channel();
        if runtime
            .commands
            .send(SftpCommand::Upload {
                transfer_id,
                local_path,
                remote_path,
                refresh_path,
                complete: Some(complete),
            })
            .is_err()
        {
            runtime
                .model
                .set_transfer_error(transfer_id, "SFTP 连接已关闭".to_owned());
            return None;
        }
        Some(completion)
    }
}
