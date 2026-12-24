use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use russh_sftp::{client::SftpSession, protocol::FileType};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::{application::ports::SftpTransferOutcome, domain::sftp::TransferIgnoreRules};

use super::{
    core::join_remote_path,
    sync::{FileSignature, SyncDecision, from_remote, set_local_modified, set_remote_modified},
};

const TRANSFER_BUFFER_SIZE: usize = 64 * 1024;

pub(in crate::infrastructure) async fn copy_with_progress(
    source: &mut (impl AsyncRead + Unpin),
    target: &mut (impl AsyncWrite + Unpin),
    total_size: u64,
    transferred: &mut u64,
    on_progress: &mut impl FnMut(u64, u64),
    is_cancelled: &impl Fn() -> bool,
) -> Result<()> {
    let mut buffer = vec![0; TRANSFER_BUFFER_SIZE];
    loop {
        if is_cancelled() {
            bail!("传输已取消");
        }
        let read = source.read(&mut buffer).await.context("读取传输数据失败")?;
        if read == 0 {
            break;
        }
        if is_cancelled() {
            bail!("传输已取消");
        }
        target
            .write_all(&buffer[..read])
            .await
            .context("写入传输数据失败")?;
        *transferred = transferred.saturating_add(read as u64);
        on_progress(*transferred, total_size);
    }
    Ok(())
}

pub(super) type TransferOutcome = SftpTransferOutcome;

struct LocalTransferEntry {
    local_path: PathBuf,
    remote_path: String,
    is_directory: bool,
    signature: FileSignature,
}

struct RemoteFileEntry {
    remote_path: String,
    local_path: PathBuf,
    signature: FileSignature,
}

pub(super) async fn upload_path(
    sftp: &SftpSession,
    local_path: &Path,
    remote_path: &str,
    ignore_rules: &TransferIgnoreRules,
    mut on_progress: impl FnMut(u64, u64),
    is_cancelled: impl Fn() -> bool,
) -> Result<TransferOutcome> {
    let local_root = local_path.to_owned();
    let remote_root = remote_path.to_owned();
    let ignore_rules = ignore_rules.clone();
    let (entries, total_size) = tokio::task::spawn_blocking(move || {
        collect_local_entries(&local_root, &remote_root, &ignore_rules)
    })
    .await
    .context("扫描本地上传目录任务失败")??;
    let is_directory = entries.first().is_some_and(|entry| entry.is_directory);
    let mut transferred = 0_u64;
    let mut outcome = TransferOutcome {
        is_directory,
        total_size,
        ..Default::default()
    };

    for entry in entries {
        if is_cancelled() {
            bail!("传输已取消");
        }
        if entry.is_directory {
            if sftp
                .try_exists(&entry.remote_path)
                .await
                .with_context(|| format!("检查远程目录 {} 失败", entry.remote_path))?
            {
                let metadata = sftp
                    .metadata(&entry.remote_path)
                    .await
                    .inspect_err(|error| {
                        log::warn!(
                            "SFTP sync metadata-error: remote={}, error={error:#}",
                            entry.remote_path
                        )
                    })
                    .with_context(|| format!("读取远程目录 {} 信息失败", entry.remote_path))?;
                if !metadata.file_type().is_dir() {
                    bail!(
                        "远程目标类型冲突：本地目录 {} 对应远程文件 {}",
                        entry.local_path.display(),
                        entry.remote_path
                    );
                }
                outcome.unchanged_entries = outcome.unchanged_entries.saturating_add(1);
                continue;
            }
            sftp.create_dir(&entry.remote_path)
                .await
                .with_context(|| format!("创建远程目录 {} 失败", entry.remote_path))?;
            outcome.created_directories += 1;
            continue;
        }

        if sftp
            .try_exists(&entry.remote_path)
            .await
            .with_context(|| format!("检查远程文件 {} 失败", entry.remote_path))?
        {
            let metadata = sftp
                .metadata(&entry.remote_path)
                .await
                .inspect_err(|error| {
                    log::warn!(
                        "SFTP sync metadata-error: remote={}, error={error:#}",
                        entry.remote_path
                    )
                })
                .with_context(|| format!("读取远程文件 {} 信息失败", entry.remote_path))?;
            if metadata.file_type().is_dir() {
                bail!(
                    "远程目标类型冲突：本地文件 {} 对应远程目录 {}",
                    entry.local_path.display(),
                    entry.remote_path
                );
            }
            let remote_signature = from_remote(&metadata);
            if remote_signature.modified_at.is_none() {
                log::warn!(
                    "SFTP sync metadata-error: remote mtime unavailable, remote={}",
                    entry.remote_path
                );
            }
            if entry.signature.compare(&remote_signature) == SyncDecision::Unchanged {
                outcome.skip_unchanged_file();
                log::debug!(
                    "SFTP 上传跳过未修改文件: local={}, remote={}, size={}, modified_at={:?}",
                    entry.local_path.display(),
                    entry.remote_path,
                    entry.signature.size,
                    entry.signature.modified_at
                );
                continue;
            }
        }

        let mut source = tokio::fs::File::open(&entry.local_path)
            .await
            .with_context(|| format!("打开本地文件 {} 失败", entry.local_path.display()))?;
        let mut target = sftp
            .create(&entry.remote_path)
            .await
            .with_context(|| format!("创建远程文件 {} 失败", entry.remote_path))?;
        copy_with_progress(
            &mut source,
            &mut target,
            total_size,
            &mut transferred,
            &mut on_progress,
            &is_cancelled,
        )
        .await?;
        target
            .close()
            .await
            .with_context(|| format!("关闭远程文件 {} 失败", entry.remote_path))?;
        if let Some(seconds) = entry.signature.modified_at
            && let Err(error) = set_remote_modified(sftp, &entry.remote_path, seconds).await
        {
            log::warn!(
                "SFTP 上传后保留修改时间失败: remote={}, error={error:#}",
                entry.remote_path
            );
        }
        outcome.transferred_files = outcome.transferred_files.saturating_add(1);
    }
    outcome.transferred_bytes = transferred;
    Ok(outcome)
}

pub(super) async fn download_path(
    sftp: &SftpSession,
    remote_path: &str,
    local_path: &Path,
    _known_size: u64,
    is_directory: bool,
    ignore_rules: &TransferIgnoreRules,
    mut on_progress: impl FnMut(u64, u64),
    is_cancelled: impl Fn() -> bool,
) -> Result<TransferOutcome> {
    if is_cancelled() {
        bail!("传输已取消");
    }

    let mut transferred = 0_u64;
    let mut total_size = 0_u64;
    let mut outcome = TransferOutcome {
        is_directory,
        ..Default::default()
    };

    if !is_directory {
        let metadata = sftp
            .metadata(remote_path)
            .await
            .inspect_err(|error| {
                log::warn!(
                    "SFTP sync metadata-error: remote={}, error={error:#}",
                    remote_path
                )
            })
            .with_context(|| format!("读取远程文件 {remote_path} 信息失败"))?;
        match metadata.file_type() {
            FileType::Dir => bail!("远程路径 {remote_path} 是目录而非文件"),
            FileType::File => {}
            FileType::Other if metadata.permissions.is_none() => {}
            other => bail!("不支持下载远程非常规文件 {remote_path} ({other:?})"),
        }
        total_size = metadata.len();
        let entry = RemoteFileEntry {
            remote_path: remote_path.to_owned(),
            local_path: local_path.to_owned(),
            signature: from_remote(&metadata),
        };
        download_file_entry(
            sftp,
            &entry,
            total_size,
            &mut transferred,
            &mut outcome,
            &mut on_progress,
            &is_cancelled,
        )
        .await?;
        outcome.total_size = total_size;
        outcome.transferred_bytes = transferred;
        return Ok(outcome);
    }

    // Stream directory-by-directory: scan one remote directory, transfer its
    // regular files immediately, then continue to subdirectories.
    let mut pending_dirs = vec![(remote_path.to_owned(), local_path.to_owned())];
    while let Some((remote_dir, local_dir)) = pending_dirs.pop() {
        if is_cancelled() {
            bail!("传输已取消");
        }
        ensure_local_directory(&remote_dir, &local_dir, &mut outcome).await?;

        let children = sftp
            .read_dir(&remote_dir)
            .await
            .with_context(|| format!("读取远程目录 {remote_dir} 失败"))?;
        let mut sub_dirs = Vec::new();
        let mut files = Vec::new();
        for child in children {
            if is_cancelled() {
                bail!("传输已取消");
            }
            let name = child.file_name();
            let child_path = child.path();
            if name == "." || name == ".." || ignore_rules.ignores_download(&child_path) {
                continue;
            }
            let metadata = child.metadata();
            match metadata.file_type() {
                FileType::Dir => {
                    anyhow::ensure!(
                        crate::domain::sftp::is_valid_local_file_name(&name),
                        "文件名无法保存到本地: {name}"
                    );
                    sub_dirs.push((child_path, local_dir.join(&name)));
                }
                FileType::File => {
                    anyhow::ensure!(
                        crate::domain::sftp::is_valid_local_file_name(&name),
                        "文件名无法保存到本地: {name}"
                    );
                    total_size = total_size.saturating_add(metadata.len());
                    if metadata.mtime.is_none() {
                        log::warn!(
                            "SFTP sync metadata-error: remote mtime unavailable, remote={}",
                            child_path
                        );
                    }
                    files.push(RemoteFileEntry {
                        remote_path: child_path,
                        local_path: local_dir.join(&name),
                        signature: from_remote(&metadata),
                    });
                }
                FileType::Other if metadata.permissions.is_none() => {
                    anyhow::ensure!(
                        crate::domain::sftp::is_valid_local_file_name(&name),
                        "文件名无法保存到本地: {name}"
                    );
                    total_size = total_size.saturating_add(metadata.len());
                    files.push(RemoteFileEntry {
                        remote_path: child_path,
                        local_path: local_dir.join(&name),
                        signature: from_remote(&metadata),
                    });
                }
                other => {
                    log::warn!(
                        "SFTP 下载跳过非常规远程条目: remote={child_path}, type={other:?}, permissions={:?}",
                        metadata.permissions
                    );
                }
            }
        }

        for sub_dir in sub_dirs.into_iter().rev() {
            pending_dirs.push(sub_dir);
        }

        log::debug!(
            "SFTP 流式下载目录已扫描: remote={remote_dir}, files={}, remaining_dirs={}, discovered_bytes={total_size}",
            files.len(),
            pending_dirs.len()
        );

        let progress_total = if pending_dirs.is_empty() {
            total_size
        } else {
            total_size.saturating_add(1)
        };
        for entry in files {
            if is_cancelled() {
                bail!("传输已取消");
            }
            download_file_entry(
                sftp,
                &entry,
                progress_total,
                &mut transferred,
                &mut outcome,
                &mut on_progress,
                &is_cancelled,
            )
            .await?;
        }
    }

    outcome.total_size = total_size;
    outcome.transferred_bytes = transferred;
    Ok(outcome)
}

async fn ensure_local_directory(
    remote_dir: &str,
    local_dir: &Path,
    outcome: &mut TransferOutcome,
) -> Result<()> {
    match tokio::fs::symlink_metadata(local_dir).await {
        Ok(metadata) if metadata.is_dir() => {
            outcome.unchanged_entries = outcome.unchanged_entries.saturating_add(1);
        }
        Ok(_) => {
            bail!(
                "本地目标类型冲突：远程目录 {remote_dir} 对应本地文件 {}",
                local_dir.display()
            );
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            tokio::fs::create_dir_all(local_dir)
                .await
                .with_context(|| format!("创建本地目录 {} 失败", local_dir.display()))?;
            outcome.created_directories += 1;
        }
        Err(error) => {
            return Err(error)
                .with_context(|| format!("读取本地目录 {} 信息失败", local_dir.display()));
        }
    }
    Ok(())
}

async fn download_file_entry(
    sftp: &SftpSession,
    entry: &RemoteFileEntry,
    progress_total: u64,
    transferred: &mut u64,
    outcome: &mut TransferOutcome,
    on_progress: &mut impl FnMut(u64, u64),
    is_cancelled: &impl Fn() -> bool,
) -> Result<()> {
    match tokio::fs::symlink_metadata(&entry.local_path).await {
        Ok(metadata) => {
            if metadata.is_dir() {
                bail!(
                    "本地目标类型冲突：远程文件 {} 对应本地目录 {}",
                    entry.remote_path,
                    entry.local_path.display()
                );
            }
            let local_signature = FileSignature::from_local(&metadata);
            if metadata.is_file()
                && local_signature.compare(&entry.signature) == SyncDecision::Unchanged
            {
                outcome.skip_unchanged_file();
                log::debug!(
                    "SFTP 下载跳过未修改文件: remote={}, local={}, size={}, modified_at={:?}",
                    entry.remote_path,
                    entry.local_path.display(),
                    entry.signature.size,
                    entry.signature.modified_at
                );
                return Ok(());
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            log::warn!(
                "SFTP sync metadata-error: local={}, error={error}",
                entry.local_path.display()
            );
            return Err(error)
                .with_context(|| format!("读取本地文件 {} 信息失败", entry.local_path.display()));
        }
    }

    if let Some(parent) = entry.local_path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .with_context(|| format!("创建本地目录 {} 失败", parent.display()))?;
    }
    let mut source = sftp
        .open(&entry.remote_path)
        .await
        .with_context(|| format!("打开远程文件 {} 失败", entry.remote_path))?;
    let mut target = tokio::fs::File::create(&entry.local_path)
        .await
        .with_context(|| format!("创建本地文件 {} 失败", entry.local_path.display()))?;
    copy_with_progress(
        &mut source,
        &mut target,
        progress_total,
        transferred,
        on_progress,
        is_cancelled,
    )
    .await?;
    if let Err(error) = source.close().await {
        log::warn!(
            "SFTP 关闭远程文件失败: remote={}, error={error}",
            entry.remote_path
        );
    }
    target
        .flush()
        .await
        .with_context(|| format!("刷新本地文件 {} 失败", entry.local_path.display()))?;
    drop(target);
    if let Some(seconds) = entry.signature.modified_at
        && let Err(error) = set_local_modified(&entry.local_path, seconds).await
    {
        log::warn!(
            "SFTP 下载后保留修改时间失败: local={}, error={error:#}",
            entry.local_path.display()
        );
    }
    outcome.transferred_files = outcome.transferred_files.saturating_add(1);
    Ok(())
}

fn collect_local_entries(
    local_root: &Path,
    remote_root: &str,
    ignore_rules: &TransferIgnoreRules,
) -> Result<(Vec<LocalTransferEntry>, u64)> {
    let mut entries = Vec::new();
    let mut total_size = 0_u64;
    let mut pending = vec![(local_root.to_owned(), remote_root.to_owned())];
    while let Some((local_path, remote_path)) = pending.pop() {
        if ignore_rules.ignores_upload(&local_path) {
            continue;
        }
        let metadata = std::fs::symlink_metadata(&local_path)
            .with_context(|| format!("读取本地路径 {} 失败", local_path.display()))?;
        if metadata.file_type().is_symlink() {
            bail!("暂不支持传输符号链接 {}", local_path.display());
        }
        let is_directory = metadata.is_dir();
        entries.push(LocalTransferEntry {
            local_path: local_path.clone(),
            remote_path: remote_path.clone(),
            is_directory,
            signature: FileSignature::from_local(&metadata),
        });
        if !is_directory {
            total_size = total_size.saturating_add(metadata.len());
            continue;
        }
        for child in std::fs::read_dir(&local_path)
            .with_context(|| format!("读取本地目录 {} 失败", local_path.display()))?
        {
            let child =
                child.with_context(|| format!("读取本地目录项 {} 失败", local_path.display()))?;
            let name = child.file_name().to_string_lossy().into_owned();
            pending.push((child.path(), join_remote_path(&remote_path, &name)));
        }
    }
    Ok((entries, total_size))
}
