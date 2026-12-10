use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context as _, Result, ensure};
use tokio::{
    fs,
    time::{sleep, timeout},
};

use crate::{
    application::ports::{SftpCancellationCallback, SftpProgressCallback, SftpTransferOutcome},
    domain::sftp::{FileSignature, TransferIgnoreRules},
    infrastructure::sftp::{copy_with_progress, join_remote_path, set_local_modified},
};

use super::core::{FTP_TIMEOUT, FtpStream, read_directory, validate_argument};
use super::sync::RemoteFacts;

struct Entry {
    local: PathBuf,
    remote: String,
    is_directory: bool,
    size: u64,
    modified_at: Option<u64>,
}

pub(super) async fn upload(
    stream: &mut FtpStream,
    local: &Path,
    remote: &str,
    ignore_rules: &TransferIgnoreRules,
    mut progress: SftpProgressCallback<'_>,
    cancelled: SftpCancellationCallback<'_>,
) -> Result<SftpTransferOutcome> {
    validate_argument(remote)?;
    let mut entries = Vec::new();
    let mut pending = vec![(local.to_owned(), remote.to_owned())];
    while let Some((local, remote)) = pending.pop() {
        ensure!(!cancelled(), "传输已取消");
        let metadata = fs::symlink_metadata(&local).await?;
        ensure!(
            metadata.is_dir() || metadata.is_file(),
            "FTP 上传不支持该文件类型: {}",
            local.display()
        );
        if metadata.is_dir() {
            let mut children = fs::read_dir(&local).await?;
            while let Some(child) = children.next_entry().await? {
                let child_path = child.path();
                if ignore_rules.ignores_upload(&child_path) {
                    continue;
                }
                let name = child.file_name();
                let name = name.to_str().context("本地文件名不是有效 UTF-8")?;
                validate_argument(name)?;
                pending.push((child_path, join_remote_path(&remote, name)));
            }
        }
        entries.push(Entry {
            local,
            remote,
            is_directory: metadata.is_dir(),
            size: metadata.len(),
            modified_at: FileSignature::from_local(&metadata).modified_at,
        });
    }
    let mut outcome = transfer_outcome(&entries);
    let mut facts = RemoteFacts::default();
    for entry in entries {
        ensure!(!cancelled(), "传输已取消");
        if entry.is_directory {
            if let Err(error) = timeout(FTP_TIMEOUT, stream.mkdir(&entry.remote)).await? {
                // MKD may report that the directory already exists. CWD checks
                // its type, and the original directory is restored before continuing.
                timeout(FTP_TIMEOUT, async {
                    let previous = stream.pwd().await?;
                    stream.cwd(&entry.remote).await.map_err(|_| error)?;
                    stream.cwd(previous).await
                })
                .await??;
                outcome.unchanged_entries += 1;
            } else {
                outcome.created_directories += 1;
            }
        } else {
            if let Some(modified) = entry.modified_at
                && facts.size(stream, &entry.remote).await? == Some(entry.size)
                && facts.modified(stream, &entry.remote).await? == Some(modified)
            {
                outcome.skip_unchanged_file();
                log::debug!("FTP 上传跳过未修改文件: remote={}", entry.remote);
                continue;
            }
            upload_file(
                stream,
                &entry,
                &mut facts,
                &mut outcome,
                &mut progress,
                &cancelled,
            )
            .await
            .with_context(|| format!("上传 FTP 文件 {} 失败", entry.remote))?;
            outcome.transferred_files += 1;
        }
    }
    Ok(outcome)
}

async fn upload_file(
    stream: &mut FtpStream,
    entry: &Entry,
    facts: &mut RemoteFacts,
    outcome: &mut SftpTransferOutcome,
    progress: &mut SftpProgressCallback<'_>,
    cancelled: &SftpCancellationCallback<'_>,
) -> Result<()> {
    let mut source = fs::File::open(&entry.local).await?;
    let (parent, _) = entry
        .remote
        .rsplit_once('/')
        .context("FTP 上传目标缺少父目录")?;
    let pending = join_remote_path(
        parent,
        &format!(".gpui-upload-{}.part", uuid::Uuid::new_v4()),
    );
    let result = async {
        let mut target = timeout(FTP_TIMEOUT, stream.put_with_stream(&pending)).await??;
        let copied = tokio::select! {
            result = copy_with_progress(&mut source, &mut target, outcome.total_size, &mut outcome.transferred_bytes, progress, cancelled) => result,
            error = cancellation(cancelled) => Err(error),
        };
        if let Err(error) = copied {
            let _ = timeout(FTP_TIMEOUT, stream.abort(target)).await;
            return Err(error);
        }
        timeout(FTP_TIMEOUT, target.finish()).await??;
        ensure!(!cancelled(), "传输已取消");
        if let Some(seconds) = entry.modified_at {
            facts.preserve_modified(stream, &pending, seconds).await?;
        }
        timeout(FTP_TIMEOUT, stream.rename(&pending, &entry.remote)).await??;
        Ok(())
    }.await;
    if result.is_err() {
        let _ = timeout(Duration::from_secs(5), stream.rm(&pending)).await;
    }
    result
}

pub(super) async fn download(
    stream: &mut FtpStream,
    remote: &str,
    local: &Path,
    is_directory: bool,
    ignore_rules: &TransferIgnoreRules,
    mut progress: SftpProgressCallback<'_>,
    cancelled: SftpCancellationCallback<'_>,
) -> Result<SftpTransferOutcome> {
    validate_argument(remote)?;
    validate_local_name(remote.rsplit('/').next().unwrap_or(remote))?;
    let mut entries = Vec::new();
    let mut facts = RemoteFacts::default();
    let size = if is_directory {
        0
    } else {
        facts.size(stream, remote).await?.unwrap_or(0)
    };
    let mut pending = vec![Entry {
        local: local.to_owned(),
        remote: remote.to_owned(),
        is_directory,
        size,
        modified_at: None,
    }];
    while let Some(entry) = pending.pop() {
        ensure!(!cancelled(), "传输已取消");
        if entry.is_directory {
            for child in read_directory(stream, &entry.remote).await? {
                if ignore_rules.ignores_download(&child.path) {
                    continue;
                }
                validate_local_name(&child.name)?;
                pending.push(Entry {
                    local: entry.local.join(child.name),
                    remote: child.path,
                    is_directory: child.is_directory,
                    size: child.size,
                    modified_at: None,
                });
            }
        }
        entries.push(entry);
    }
    let mut outcome = transfer_outcome(&entries);
    for entry in entries {
        ensure!(!cancelled(), "传输已取消");
        if entry.is_directory {
            match fs::symlink_metadata(&entry.local).await {
                Ok(metadata) => {
                    ensure!(
                        metadata.is_dir(),
                        "本地目录路径与现有文件冲突: {}",
                        entry.local.display()
                    );
                    outcome.unchanged_entries += 1;
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    fs::create_dir(&entry.local).await?;
                    outcome.created_directories += 1;
                }
                Err(error) => return Err(error.into()),
            }
        } else {
            let modified = facts.modified(stream, &entry.remote).await?;
            match fs::symlink_metadata(&entry.local).await {
                Ok(metadata) if metadata.is_file() => {
                    let local = FileSignature::from_local(&metadata);
                    if modified.is_some()
                        && local.modified_at == modified
                        && facts.size(stream, &entry.remote).await? == Some(local.size)
                    {
                        outcome.skip_unchanged_file();
                        log::debug!("FTP 下载跳过未修改文件: remote={}", entry.remote);
                        continue;
                    }
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
            download_file(
                stream,
                &entry,
                modified,
                &mut outcome,
                &mut progress,
                &cancelled,
            )
            .await
            .with_context(|| format!("下载 FTP 文件 {} 失败", entry.remote))?;
            outcome.transferred_files += 1;
        }
    }
    Ok(outcome)
}

async fn download_file(
    stream: &mut FtpStream,
    entry: &Entry,
    modified_at: Option<u64>,
    outcome: &mut SftpTransferOutcome,
    progress: &mut SftpProgressCallback<'_>,
    cancelled: &SftpCancellationCallback<'_>,
) -> Result<()> {
    use tokio::io::AsyncWriteExt;

    let dir = entry
        .local
        .parent()
        .context("FTP 下载目标缺少父目录")?
        .to_owned();
    let (file, path) = tokio::task::spawn_blocking(move || {
        tempfile::Builder::new()
            .prefix(".gpui-download-")
            .tempfile_in(dir)
            .map(tempfile::NamedTempFile::into_parts)
    })
    .await??;
    let mut target = fs::File::from_std(file);
    let mut source = timeout(FTP_TIMEOUT, stream.retr_as_stream(&entry.remote)).await??;
    let copied = tokio::select! {
        result = copy_with_progress(&mut source, &mut target, outcome.total_size, &mut outcome.transferred_bytes, progress, cancelled) => result,
        error = cancellation(cancelled) => Err(error),
    };
    if let Err(error) = copied {
        let _ = timeout(Duration::from_secs(5), stream.abort(source)).await;
        return Err(error);
    }
    timeout(FTP_TIMEOUT, source.finish()).await??;
    target.flush().await?;
    drop(target);
    if let Some(seconds) = modified_at {
        set_local_modified(&path, seconds).await?;
    }
    ensure!(!cancelled(), "传输已取消");
    let local = entry.local.clone();
    tokio::task::spawn_blocking(move || path.persist(local)).await??;
    Ok(())
}

async fn cancellation(cancelled: &SftpCancellationCallback<'_>) -> anyhow::Error {
    while !cancelled() {
        sleep(Duration::from_millis(150)).await;
    }
    anyhow::anyhow!("传输已取消")
}

fn transfer_outcome(entries: &[Entry]) -> SftpTransferOutcome {
    SftpTransferOutcome {
        is_directory: entries.first().is_some_and(|entry| entry.is_directory),
        total_size: entries
            .iter()
            .filter(|entry| !entry.is_directory)
            .map(|entry| entry.size)
            .sum(),
        ..Default::default()
    }
}

fn validate_local_name(name: &str) -> Result<()> {
    ensure!(
        !matches!(name, "" | "." | ".."),
        "FTP 文件名为空或指向上级目录"
    );
    #[cfg(windows)]
    {
        ensure!(
            !name.contains(['\\', ':', '<', '>', '"', '|', '?', '*'])
                && !name.ends_with([' ', '.']),
            "FTP 文件名不能用于 Windows: {name}"
        );
        let stem = name
            .split('.')
            .next()
            .unwrap_or(name)
            .trim_end()
            .to_ascii_uppercase();
        ensure!(
            !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                && !["COM", "LPT"]
                    .iter()
                    .any(
                        |prefix| stem.strip_prefix(prefix).is_some_and(|number| matches!(
                            number,
                            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                        ))
                    ),
            "FTP 文件名使用了 Windows 保留名称: {name}"
        );
    }
    Ok(())
}
