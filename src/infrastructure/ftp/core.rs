use std::{
    path::Path,
    sync::Arc,
    time::{Duration, UNIX_EPOCH},
};

use anyhow::{Context as _, Result, ensure};
use suppaftp::{
    FtpError, Mode, Status,
    list::{File, ListParser},
    tokio::{AsyncRustlsConnector, AsyncRustlsFtpStream},
    types::FileType,
};
use tokio::time::timeout;

use crate::{
    application::ports::{
        RemoteDeleteItem, SftpCancellationCallback, SftpConnectFuture, SftpConnection, SftpEntry,
        SftpFuture, SftpProgressCallback, SftpTransferFuture,
    },
    domain::{
        session::{Protocol, SessionProfile},
        sftp::TransferIgnoreRules,
    },
    infrastructure::sftp::join_remote_path,
};

use super::transfer;

pub(super) type FtpStream = AsyncRustlsFtpStream;
pub(super) const FTP_TIMEOUT: Duration = Duration::from_secs(30);

pub(in crate::infrastructure) fn connect(profile: &SessionProfile) -> SftpConnectFuture<'_> {
    Box::pin(async move {
        ensure!(profile.proxy.is_none(), "FTP 和 FTPS 目前仅支持直连");
        validate_argument(&profile.username)?;
        validate_argument(&profile.password)?;
        let tls = if profile.protocol == Protocol::Ftps {
            Some(tokio::task::spawn_blocking(tls_config).await??)
        } else {
            None
        };
        let client = FtpConnection {
            profile: profile.clone(),
            tls,
            initial: tokio::sync::Mutex::new(None),
        };
        let stream = client.open_control().await?;
        *client.initial.lock().await = Some(stream);
        Ok(Box::new(client) as Box<dyn SftpConnection>)
    })
}

struct FtpConnection {
    profile: SessionProfile,
    tls: Option<Arc<suppaftp::tokio_rustls::rustls::ClientConfig>>,
    initial: tokio::sync::Mutex<Option<FtpStream>>,
}

impl FtpConnection {
    async fn session(&self) -> Result<FtpStream> {
        if let Some(stream) = self.initial.lock().await.take() {
            return Ok(stream);
        }
        self.open_control().await
    }

    async fn open_control(&self) -> Result<FtpStream> {
        let host = self.profile.host.as_str();
        let host = host
            .strip_prefix('[')
            .and_then(|host| host.strip_suffix(']'))
            .unwrap_or(host);
        log::debug!(
            "{} connecting to {host}:{}",
            self.profile.protocol,
            self.profile.port
        );
        timeout(FTP_TIMEOUT, async {
            let mut stream = FtpStream::connect((host, self.profile.port))
                .await
                .context("建立 FTP 控制连接失败")?;
            if let Some(config) = &self.tls {
                stream = stream
                    .into_secure(
                        AsyncRustlsConnector::from(suppaftp::tokio_rustls::TlsConnector::from(
                            config.clone(),
                        )),
                        host,
                    )
                    .await
                    .context("FTPS TLS 握手或服务器证书校验失败")?;
            }
            stream
                .login(&self.profile.username, &self.profile.password)
                .await
                .context("FTP 登录失败")?;
            stream.transfer_type(FileType::Binary).await?;
            stream.set_passive_nat_workaround(true);
            let is_ipv6 = stream.get_ref().await.peer_addr()?.is_ipv6();
            if is_ipv6 {
                stream.set_mode(Mode::ExtendedPassive);
            }
            Ok::<_, anyhow::Error>(stream)
        })
        .await
        .context("FTP 连接超时")?
    }
}

impl SftpConnection for FtpConnection {
    fn canonicalize<'a>(&'a self, path: &'a str) -> SftpFuture<'a, String> {
        Box::pin(async move {
            validate_argument(path)?;
            let mut stream = self.session().await?;
            timeout(FTP_TIMEOUT, async {
                if path != "." {
                    stream
                        .cwd(path)
                        .await
                        .with_context(|| format!("进入 FTP 目录 {path} 失败"))?;
                }
                let directory = stream.pwd().await.context("读取 FTP 工作目录失败")?;
                validate_argument(&directory)?;
                ensure!(
                    directory.starts_with('/'),
                    "FTP 服务器返回了非绝对路径: {directory}"
                );
                Ok(directory)
            })
            .await
            .context("读取 FTP 工作目录超时")?
        })
    }

    fn read_directory<'a>(&'a self, path: &'a str) -> SftpFuture<'a, Vec<SftpEntry>> {
        Box::pin(async move { read_directory(&mut self.session().await?, path).await })
    }

    fn rename_path<'a>(&'a self, old_path: &'a str, new_path: &'a str) -> SftpFuture<'a, ()> {
        Box::pin(async move {
            validate_argument(old_path)?;
            validate_argument(new_path)?;
            let (parent, name) = new_path.rsplit_once('/').context("无效的 FTP 目标路径")?;
            let parent = if parent.is_empty() { "/" } else { parent };
            let mut stream = self.session().await?;
            let entries = read_directory(&mut stream, parent).await?;
            ensure!(!entries.iter().any(|entry| entry.name.eq_ignore_ascii_case(name)),
                "目标名称已存在: {new_path}");
            timeout(FTP_TIMEOUT, stream.rename(old_path, new_path)).await?
                .with_context(|| format!("重命名 FTP 路径 {old_path} 失败"))
        })
    }

    fn delete_paths<'a>(&'a self, items: &'a [RemoteDeleteItem]) -> SftpFuture<'a, ()> {
        Box::pin(async move {
            let mut stream = self.session().await?;
            for item in items {
                delete_path(&mut stream, item)
                    .await
                    .with_context(|| format!("删除 FTP 路径 {} 失败", item.path))?;
            }
            Ok(())
        })
    }

    fn upload_path<'a>(
        &'a self,
        local_path: &'a Path,
        remote_path: &'a str,
        ignore_rules: &'a TransferIgnoreRules,
        progress: SftpProgressCallback<'a>,
        cancelled: SftpCancellationCallback<'a>,
    ) -> SftpTransferFuture<'a> {
        Box::pin(async move {
            transfer::upload(
                &mut self.session().await?,
                local_path,
                remote_path,
                ignore_rules,
                progress,
                cancelled,
            )
            .await
        })
    }

    fn download_path<'a>(
        &'a self,
        remote_path: &'a str,
        local_path: &'a Path,
        is_directory: bool,
        ignore_rules: &'a TransferIgnoreRules,
        progress: SftpProgressCallback<'a>,
        cancelled: SftpCancellationCallback<'a>,
    ) -> SftpTransferFuture<'a> {
        Box::pin(async move {
            transfer::download(
                &mut self.session().await?,
                remote_path,
                local_path,
                is_directory,
                ignore_rules,
                progress,
                cancelled,
            )
            .await
        })
    }

    fn close(&self) -> SftpFuture<'_, ()> {
        // Each operation owns its control connection, so a cancelled transfer
        // cannot leave a pending reply on the directory browser's connection.
        Box::pin(async { Ok(()) })
    }
}

fn tls_config() -> Result<Arc<suppaftp::tokio_rustls::rustls::ClientConfig>> {
    use suppaftp::tokio_rustls::rustls::{ClientConfig, RootCertStore, crypto::ring};
    let native = rustls_native_certs::load_native_certs();
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(native.certs);
    ensure!(!roots.is_empty(), "无法读取系统受信任的 TLS 根证书");
    let config = ClientConfig::builder_with_provider(Arc::new(ring::default_provider()))
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

pub(super) fn validate_argument(value: &str) -> Result<()> {
    ensure!(!value.contains(['\r', '\n', '\0']), "FTP 参数包含无效字符");
    Ok(())
}

pub(super) async fn read_directory(stream: &mut FtpStream, path: &str) -> Result<Vec<SftpEntry>> {
    validate_argument(path)?;
    let (lines, mlsd) = timeout(FTP_TIMEOUT, async {
        match stream.mlsd(Some(path)).await {
            Ok(lines) => Ok((lines, true)),
            Err(FtpError::UnexpectedResponse(reply))
                if matches!(
                    reply.status,
                    Status::BadCommand
                        | Status::BadArguments
                        | Status::NotImplemented
                        | Status::NotImplementedParameter
                ) =>
            {
                Ok((stream.list(Some(path)).await?, false))
            }
            Err(error) => Err(error),
        }
    })
    .await
    .context("读取 FTP 目录超时")??;
    let mut entries = Vec::new();
    for line in lines {
        if line.trim().is_empty() || (!mlsd && line.trim_start().starts_with("total ")) {
            continue;
        }
        if mlsd
            && line.split_once(' ').is_some_and(|(facts, _)| {
                facts.split(';').any(|fact| {
                    fact.eq_ignore_ascii_case("type=cdir") || fact.eq_ignore_ascii_case("type=pdir")
                })
            })
        {
            continue;
        }
        let file = if mlsd {
            ListParser::parse_mlsd(&line)
        } else {
            line.parse::<File>()
        }
        .with_context(|| format!("无法解析 FTP 目录 {path} 中的条目"))?;
        let name = file.name();
        if matches!(name, "" | "." | "..") {
            continue;
        }
        validate_argument(name)?;
        ensure!(!name.contains('/'), "FTP 目录条目包含无效名称");
        entries.push(SftpEntry {
            name: name.to_owned(),
            path: join_remote_path(path, name),
            is_directory: file.is_directory(),
            size: file.size() as u64,
            modified_at: file
                .modified()
                .duration_since(UNIX_EPOCH)
                .ok()
                .and_then(|time| u32::try_from(time.as_secs()).ok()),
        });
    }
    entries.sort_by(|left, right| {
        right
            .is_directory
            .cmp(&left.is_directory)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });
    Ok(entries)
}

async fn delete_path(stream: &mut FtpStream, item: &RemoteDeleteItem) -> Result<()> {
    validate_argument(&item.path)?;
    ensure!(
        item.path.starts_with('/') && item.path != "/",
        "无法删除 FTP 根目录"
    );
    if !item.is_directory {
        timeout(FTP_TIMEOUT, stream.rm(&item.path)).await??;
        return Ok(());
    }
    let mut directories = Vec::new();
    let mut pending = vec![item.path.clone()];
    while let Some(directory) = pending.pop() {
        for child in read_directory(stream, &directory).await? {
            if child.is_directory {
                pending.push(child.path);
            } else {
                timeout(FTP_TIMEOUT, stream.rm(child.path)).await??;
            }
        }
        directories.push(directory);
    }
    for directory in directories.into_iter().rev() {
        timeout(FTP_TIMEOUT, stream.rmdir(directory)).await??;
    }
    Ok(())
}
