use std::{
    path::Path,
    time::{Duration, UNIX_EPOCH},
};

use anyhow::{Context as _, Result};
use russh_sftp::{
    client::{SftpSession, fs::Metadata as RemoteMetadata},
    protocol::FileAttributes,
};

pub(super) use crate::domain::sftp::{FileSignature, SyncDecision};

pub(super) fn from_remote(metadata: &RemoteMetadata) -> FileSignature {
    FileSignature::new(
        metadata.file_type().is_dir(),
        metadata.len(),
        metadata.size.and(metadata.mtime).map(u64::from),
    )
}

pub(super) async fn set_remote_modified(
    session: &SftpSession,
    path: &str,
    seconds: u64,
) -> Result<()> {
    let seconds = u32::try_from(seconds).context("修改时间超出 SFTP 支持范围")?;
    // SFTP v3 sends access and modification times together.
    let atime = session.metadata(path).await?.atime.unwrap_or(seconds);
    let mut attributes = FileAttributes::empty();
    attributes.atime = Some(atime);
    attributes.mtime = Some(seconds);
    session.set_metadata(path, attributes).await?;
    Ok(())
}

pub(in crate::infrastructure) async fn set_local_modified(path: &Path, seconds: u64) -> Result<()> {
    let modified = UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .context("文件修改时间超出范围")?;
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || {
        std::fs::set_times(&path, std::fs::FileTimes::new().set_modified(modified))
            .with_context(|| format!("写入文件 {} 修改时间失败", path.display()))
    })
    .await?
}
