use std::{collections::HashMap, path::PathBuf, sync::Arc};

use anyhow::{Context as _, Result};
use tokio::sync::{Mutex, mpsc, oneshot};
use tokio::task::JoinSet;

use crate::{
    application::ports::SftpConnection,
    domain::{session::SessionProfile, sftp::SftpEntry, terminal::TerminalStatus},
    infrastructure::INFRASTRUCTURE,
};

use super::{SftpCommand, SftpModel};
use crate::data_context::{SftpDirectorySummary, SftpEntrySummary, SftpSnapshot};

const REMOTE_ROOT: &str = "/";

pub(super) async fn run_sftp_session(
    workspace_id: String,
    profile: SessionProfile,
    initial_remote_path: Option<String>,
    mut commands: mpsc::UnboundedReceiver<SftpCommand>,
    model: Arc<SftpModel>,
) -> Result<()> {
    log::debug!(
        "SFTP runtime starting: workspace_id={workspace_id}, profile_id={}, host={}, port={}",
        profile.id,
        profile.host,
        profile.port
    );
    let sftp: Arc<dyn SftpConnection> =
        Arc::from(INFRASTRUCTURE.connect_sftp(&workspace_id, &profile).await?);

    let mut transfer_tasks = JoinSet::new();
    // Monitor the actual protocol stream independently of directory/transfer IO.
    // Dropping the command-loop future also wakes any pending request caller.
    let connection_lost = tokio::select! {
        biased;
        _ = sftp.wait_closed() => true,
        _ = run_sftp_commands(&workspace_id, &sftp, initial_remote_path, &mut commands, &model, &mut transfer_tasks) => false,
    };
    commands.close();
    drop(commands);
    transfer_tasks.abort_all();
    while let Some(result) = transfer_tasks.join_next().await {
        if let Err(error) = result {
            log::debug!("SFTP transfer task ended: {error}");
        }
    }
    if connection_lost {
        log::warn!("SFTP protocol stream closed: workspace_id={workspace_id}");
    }
    model.set_disconnected(connection_lost.then(|| "SFTP 连接已断开".to_owned()));
    if let Err(error) = sftp.close().await {
        log::debug!(
            "SFTP protocol adapter close failed: workspace_id={workspace_id}, error={error:#}"
        );
    }
    log::debug!("SFTP runtime stopped: workspace_id={workspace_id}");
    Ok(())
}

async fn run_sftp_commands(
    workspace_id: &str,
    sftp: &Arc<dyn SftpConnection>,
    initial_remote_path: Option<String>,
    commands: &mut mpsc::UnboundedReceiver<SftpCommand>,
    model: &Arc<SftpModel>,
    transfer_tasks: &mut JoinSet<()>,
) {
    let initial_path = initial_remote_path.as_deref().unwrap_or(".");
    let directory = match open_remote_directory(sftp.as_ref(), initial_path).await {
        Ok(directory) => directory,
        Err(error) => recover_remote_root(sftp.as_ref(), initial_path, &error).await,
    };
    model.set_remote_directory(directory);

    let mut transfer_locks = HashMap::<String, Arc<Mutex<()>>>::new();
    loop {
        tokio::select! {
            command = commands.recv() => {
                let command = match command {
                    Some(command) => command,
                    None => break,
                };
                match command {
                    SftpCommand::ChangeRemoteDirectory { path, complete } => {
                        match open_remote_directory(sftp.as_ref(), &path).await {
                            Ok(directory) => {
                                let path = directory.path.clone();
                                model.set_remote_directory(directory);
                                let _ = complete.send(Ok(path));
                            }
                            Err(error) => {
                                let directory = recover_remote_root(sftp.as_ref(), &path, &error).await;
                                model.set_remote_directory(directory);
                                let _ = complete.send(Err(format!("{error:#}")));
                            }
                        }
                    }
                    SftpCommand::BrowseRemoteDirectory { path, complete } => {
                        if complete.is_closed() {
                            continue;
                        }
                        let result = async {
                            let resolved_path = sftp.canonicalize(&path).await?;
                            let parent = if path.starts_with('/') { &path } else { &resolved_path };
                            let entries = sftp.read_directory(&resolved_path).await?
                                .into_iter()
                                .filter(|entry| {
                                    !matches!(entry.name.as_str(), "" | "." | "..")
                                        && !entry.name.contains('/')
                                })
                                .map(|entry| SftpEntrySummary {
                                    path: join_remote_path(parent, &entry.name),
                                    name: entry.name,
                                    is_directory: entry.is_directory,
                                    size: entry.size,
                                    modified_at: entry.modified_at.map(u64::from),
                                })
                                .collect();
                            Ok::<_, anyhow::Error>(SftpDirectorySummary { path: resolved_path, entries, ..Default::default() })
                        }.await;
                        let _ = complete.send(result.map_err(|error| format!("{error:#}")));
                    }
                    SftpCommand::Upload {
                        transfer_id,
                        local_path,
                        remote_path,
                        refresh_path,
                        complete,
                    } => {
                        if model.is_cancelled(transfer_id) {
                            model.update_transfer(transfer_id, 0., 0, 0, "已取消");
                            if let Some(complete) = complete {
                                let _ = complete.send(false);
                            }
                            continue;
                        }
                        model.update_transfer(transfer_id, 0., 0, 0, "扫描中");
                        log::debug!(
                            "SFTP 上传任务开始: transfer_id={transfer_id}, local={}, remote={remote_path}",
                            local_path.display()
                        );
                        let target_lock = transfer_locks
                            .entry(remote_path.clone())
                            .or_insert_with(|| Arc::new(Mutex::new(())))
                            .clone();
                        transfer_tasks.spawn(run_upload(
                            sftp.clone(),
                            model.clone(),
                            transfer_id,
                            local_path,
                            remote_path,
                            refresh_path,
                            target_lock,
                            complete,
                        ));
                    }
                    SftpCommand::Download {
                        transfer_id,
                        remote_path,
                        local_path,
                        total_size,
                        is_directory,
                        complete,
                    } => {
                        if model.is_cancelled(transfer_id) {
                            model.update_transfer(transfer_id, 0., 0, 0, "已取消");
                            let _ = complete.send(false);
                            continue;
                        }
                        model.update_transfer(transfer_id, 0., 0, 0, "扫描中");
                        log::debug!(
                            "SFTP 下载任务开始: transfer_id={transfer_id}, remote={remote_path}, local={}",
                            local_path.display()
                        );
                        let target_lock = transfer_locks
                            .entry(remote_path.clone())
                            .or_insert_with(|| Arc::new(Mutex::new(())))
                            .clone();
                        transfer_tasks.spawn(run_download(
                            sftp.clone(),
                            model.clone(),
                            transfer_id,
                            remote_path,
                            local_path,
                            total_size,
                            is_directory,
                            target_lock,
                            complete,
                        ));
                    }
                    SftpCommand::Rename { old_path, new_path, complete } => {
                        let refresh_path = model.snapshot().path;
                        let generation = model.remote_refresh_generation(&refresh_path);
                        log::debug!("SFTP 远程重命名: workspace_id={workspace_id}, old={old_path}, new={new_path}");
                        let result = sftp.rename_path(&old_path, &new_path).await;
                        match result {
                            Ok(()) => {
                                if let Some(generation) = generation {
                                    refresh_remote_directory(sftp.as_ref(), &model, &refresh_path, generation, None).await;
                                }
                                let _ = complete.send(Ok(()));
                            }
                            Err(error) => {
                                log::warn!("SFTP 远程重命名失败: workspace_id={workspace_id}, error={error:#}");
                                let _ = complete.send(Err(format!("{error:#}")));
                            }
                        }
                    }
                    SftpCommand::Delete {
                        items,
                        refresh_path,
                    } => {
                        let refresh_generation = model.remote_refresh_generation(&refresh_path);
                        let delete_result = sftp.delete_paths(&items).await;
                        if let Err(error) = &delete_result {
                            log::warn!("SFTP 远程删除失败: workspace_id={workspace_id}, error={error:#}");
                        }
                        if let Some(generation) = refresh_generation {
                            refresh_remote_directory(
                                sftp.as_ref(), &model, &refresh_path, generation, delete_result.err(),
                            ).await;
                        } else {
                            log::debug!(
                                "SFTP delete directory refresh skipped for stale path: workspace_id={workspace_id}, path={refresh_path}"
                            );
                        }
                    }
                    SftpCommand::Disconnect => break,
                }
            }
            result = transfer_tasks.join_next(), if !transfer_tasks.is_empty() => {
                if let Some(Err(error)) = result {
                    log::warn!("SFTP 传输任务异常结束: {error}");
                }
            }
        }
    }
}

async fn open_remote_directory(sftp: &dyn SftpConnection, path: &str) -> Result<SftpSnapshot> {
    log::debug!("SFTP 远程目录扫描开始: path={path}");
    let path = sftp.canonicalize(path).await.context("解析远程目录失败")?;
    let entries = sftp.read_directory(&path).await?;
    log::debug!(
        "SFTP 远程目录扫描完成: path={path}, entries={}",
        entries.len()
    );
    Ok(connected_directory(path, entries, None))
}

async fn recover_remote_root(
    sftp: &dyn SftpConnection,
    failed_path: &str,
    error: &anyhow::Error,
) -> SftpSnapshot {
    log::warn!("SFTP 远程目录扫描失败，尝试读取根目录: path={failed_path}, error={error:#}");
    let (entries, message) = match sftp.read_directory(REMOTE_ROOT).await {
        Ok(entries) => {
            log::debug!("SFTP 已回到远程根目录: entries={}", entries.len());
            (entries, format!("{error:#}"))
        }
        Err(root_error) => {
            log::warn!("SFTP 读取远程根目录失败: {root_error:#}");
            (
                Vec::new(),
                format!("{error:#}；回到根目录失败: {root_error:#}"),
            )
        }
    };
    connected_directory(REMOTE_ROOT.to_owned(), entries, Some(message))
}

fn connected_directory(
    path: String,
    entries: Vec<SftpEntry>,
    error: Option<String>,
) -> SftpSnapshot {
    SftpSnapshot {
        status: TerminalStatus::Connected,
        path,
        entries: Arc::new(entries),
        loading: false,
        error,
    }
}

async fn refresh_remote_directory(
    sftp: &dyn SftpConnection,
    model: &SftpModel,
    path: &str,
    generation: u64,
    operation_error: Option<anyhow::Error>,
) {
    let directory = match sftp.read_directory(path).await {
        Ok(entries) => connected_directory(
            path.to_owned(),
            entries,
            operation_error.map(|error| format!("{error:#}")),
        ),
        Err(error) => recover_remote_root(sftp, path, &error).await,
    };
    if !model.set_directory_if_current(path, generation, directory) {
        log::debug!("SFTP 远程列表刷新已过期: path={path}");
    }
}

async fn run_upload(
    sftp: Arc<dyn SftpConnection>,
    model: Arc<SftpModel>,
    transfer_id: u64,
    local_path: PathBuf,
    remote_path: String,
    refresh_path: String,
    target_lock: Arc<Mutex<()>>,
    complete: Option<oneshot::Sender<bool>>,
) {
    let _target_lock = target_lock.lock().await;
    let Some(ignore_rules) = model.transfer_ignore_rules(transfer_id) else {
        return;
    };
    if ignore_rules.ignores_upload(&local_path) {
        let status = if model.is_cancelled(transfer_id) {
            "已取消"
        } else {
            "已忽略"
        };
        model.update_transfer(transfer_id, 0., 0, 0, status);
        if let Some(complete) = complete {
            let _ = complete.send(false);
        }
        return;
    }
    let progress_model = model.clone();
    let cancel_model = model.clone();
    let result = sftp
        .upload_path(
            &local_path,
            &remote_path,
            &ignore_rules,
            Box::new(move |transferred, total| {
                let progress = if total == 0 {
                    1.
                } else {
                    transferred as f32 / total as f32
                };
                progress_model.update_transfer(transfer_id, progress, transferred, total, "传输中")
            }),
            Box::new(move || cancel_model.is_cancelled(transfer_id)),
        )
        .await;
    match result {
        Ok(outcome) => {
            let succeeded = !model.is_cancelled(transfer_id);
            model.set_upload_directory(transfer_id, outcome.is_directory);
            if model.is_cancelled(transfer_id) {
                model.update_transfer(transfer_id, 0., 0, 0, "已取消");
            } else {
                let status = if outcome.is_unchanged() {
                    "未修改"
                } else {
                    "已完成"
                };
                model.update_transfer(
                    transfer_id,
                    1.,
                    outcome.transferred_bytes,
                    outcome.total_size,
                    status,
                );
                log::debug!(
                    "SFTP 上传结果: transfer_id={transfer_id}, transferred_files={}, skipped_files={}, unchanged_entries={}, transferred_bytes={}",
                    outcome.transferred_files,
                    outcome.skipped_files,
                    outcome.unchanged_entries,
                    outcome.transferred_bytes
                );
                if let Some(generation) = model.remote_refresh_generation(&refresh_path) {
                    refresh_remote_directory(
                        sftp.as_ref(),
                        &model,
                        &refresh_path,
                        generation,
                        None,
                    )
                    .await;
                }
            }
            if let Some(complete) = complete {
                let _ = complete.send(succeeded);
            }
        }
        Err(error) => {
            if model.is_cancelled(transfer_id) {
                model.update_transfer(transfer_id, 0., 0, 0, "已取消");
            } else {
                log::error!("上传文件失败: {error:#}");
                model.set_transfer_error(transfer_id, format!("{error:#}"));
            }
            if let Some(complete) = complete {
                let _ = complete.send(false);
            }
        }
    }
    log::debug!("SFTP 上传任务结束: transfer_id={transfer_id}");
}

async fn run_download(
    sftp: Arc<dyn SftpConnection>,
    model: Arc<SftpModel>,
    transfer_id: u64,
    remote_path: String,
    local_path: PathBuf,
    _total_size: u64,
    is_directory: bool,
    target_lock: Arc<Mutex<()>>,
    complete: oneshot::Sender<bool>,
) {
    let _target_lock = target_lock.lock().await;
    let Some(ignore_rules) = model.transfer_ignore_rules(transfer_id) else {
        return;
    };
    if ignore_rules.ignores_download(&remote_path) {
        let status = if model.is_cancelled(transfer_id) {
            "已取消"
        } else {
            "已忽略"
        };
        model.update_transfer(transfer_id, 0., 0, 0, status);
        let _ = complete.send(false);
        return;
    }
    let progress_model = model.clone();
    let cancel_model = model.clone();
    let result = sftp
        .download_path(
            &remote_path,
            &local_path,
            is_directory,
            &ignore_rules,
            Box::new(move |transferred, total| {
                let progress = if total == 0 {
                    1.
                } else {
                    transferred as f32 / total as f32
                };
                progress_model.update_transfer(transfer_id, progress, transferred, total, "传输中")
            }),
            Box::new(move || cancel_model.is_cancelled(transfer_id)),
        )
        .await;
    let mut refresh_local_directory = false;
    if model.is_cancelled(transfer_id) {
        model.update_transfer(transfer_id, 0., 0, 0, "已取消");
    } else {
        match result {
            Ok(outcome) => {
                let status = if outcome.is_unchanged() {
                    "未修改"
                } else {
                    "已完成"
                };
                model.update_transfer(
                    transfer_id,
                    1.,
                    outcome.transferred_bytes,
                    outcome.total_size,
                    status,
                );
                refresh_local_directory =
                    outcome.transferred_files > 0 || outcome.created_directories > 0;
                log::debug!(
                    "SFTP 下载结果: transfer_id={transfer_id}, transferred_files={}, skipped_files={}, unchanged_entries={}, transferred_bytes={}",
                    outcome.transferred_files,
                    outcome.skipped_files,
                    outcome.unchanged_entries,
                    outcome.transferred_bytes
                );
            }
            Err(error) => {
                log::error!("下载文件失败: {error:#}");
                model.set_transfer_error(transfer_id, format!("{error:#}"));
            }
        }
    }
    let _ = complete.send(refresh_local_directory);
    log::debug!("SFTP 下载任务结束: transfer_id={transfer_id}");
}

pub(super) fn join_remote_path(directory: &str, file_name: &str) -> String {
    if directory == "/" {
        format!("/{file_name}")
    } else {
        format!("{}/{file_name}", directory.trim_end_matches('/'))
    }
}
