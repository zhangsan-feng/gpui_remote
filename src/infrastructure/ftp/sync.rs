use std::future::Future;

use anyhow::{Context as _, Result};
use chrono::{DateTime, TimeZone, Utc};
use suppaftp::{FtpError, FtpResult, Status};
use tokio::time::timeout;

use super::core::{FTP_TIMEOUT, FtpStream, validate_argument};

pub(super) struct RemoteFacts {
    size_supported: bool,
    mdtm_supported: bool,
    mfmt_supported: bool,
}

impl Default for RemoteFacts {
    fn default() -> Self {
        Self {
            size_supported: true,
            mdtm_supported: true,
            mfmt_supported: true,
        }
    }
}

impl RemoteFacts {
    pub(super) async fn size(&mut self, stream: &mut FtpStream, path: &str) -> Result<Option<u64>> {
        validate_argument(path)?;
        Ok(
            optional_command(&mut self.size_supported, stream.size(path))
                .await?
                .map(|size| size as u64),
        )
    }

    pub(super) async fn modified(
        &mut self,
        stream: &mut FtpStream,
        path: &str,
    ) -> Result<Option<u64>> {
        validate_argument(path)?;
        let date = optional_command(&mut self.mdtm_supported, stream.mdtm(path)).await?;
        Ok(date.and_then(|date| {
            Utc.with_ymd_and_hms(
                i32::from(date.year()),
                date.month() as u32,
                date.day() as u32,
                date.hour() as u32,
                date.minute() as u32,
                date.second() as u32,
            )
            .single()
            .and_then(|time| u64::try_from(time.timestamp()).ok())
        }))
    }

    pub(super) async fn preserve_modified(
        &mut self,
        stream: &mut FtpStream,
        path: &str,
        seconds: u64,
    ) -> Result<()> {
        validate_argument(path)?;
        let Some(time) = i64::try_from(seconds)
            .ok()
            .and_then(|seconds| DateTime::from_timestamp_secs(seconds))
        else {
            return Ok(());
        };
        let command = format!("MFMT {} {path}", time.format("%Y%m%d%H%M%S"));
        let expected = [
            Status::File,
            Status::CommandOk,
            Status::RequestedFileActionOk,
        ];
        let _ = optional_command(
            &mut self.mfmt_supported,
            stream.custom_command(command, &expected),
        )
        .await?;
        Ok(())
    }
}

async fn optional_command<T>(
    supported: &mut bool,
    command: impl Future<Output = FtpResult<T>>,
) -> Result<Option<T>> {
    if !*supported {
        return Ok(None);
    }
    match timeout(FTP_TIMEOUT, command)
        .await
        .context("读取或写入 FTP 文件属性超时")?
    {
        Ok(value) => Ok(Some(value)),
        Err(FtpError::UnexpectedResponse(reply))
            if matches!(
                reply.status,
                Status::BadCommand | Status::NotImplemented | Status::NotImplementedParameter
            ) =>
        {
            *supported = false;
            Ok(None)
        }
        // The server may omit attributes, reject them for one file, or the target may be absent.
        Err(FtpError::UnexpectedResponse(reply))
            if matches!(
                reply.status,
                Status::FileUnavailable | Status::BadArguments | Status::CommandNotImplemented
            ) =>
        {
            Ok(None)
        }
        Err(FtpError::BadResponse) => Ok(None),
        Err(error) => Err(error.into()),
    }
}
