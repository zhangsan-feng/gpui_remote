use std::{
    io,
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};

use crate::infrastructure::storage::verify_host_key;
use anyhow::{Context as _, Result, bail};
use russh::{Channel, ChannelMsg, client};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    sync::watch,
};

/// Observe EOF, IO errors, and protocol shutdown even when the underlying SSH
/// transport stays alive. The codec owns both halves of this stream.
pub(super) struct ObservedStream<S> {
    inner: S,
    lifetime: watch::Sender<()>,
}

impl<S> ObservedStream<S> {
    pub(super) fn new(inner: S) -> (Self, watch::Receiver<()>) {
        let (lifetime, closed) = watch::channel(());
        (Self { inner, lifetime }, closed)
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for ObservedStream<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let had_capacity = buf.remaining() != 0;
        let result = Pin::new(&mut self.inner).poll_read(cx, buf);
        if matches!(&result, Poll::Ready(Err(_)))
            || (matches!(&result, Poll::Ready(Ok(())))
                && had_capacity
                && buf.filled().len() == before)
        {
            log::debug!("SFTP stream read terminated: {result:?}");
            self.lifetime.send_replace(());
        }
        result
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for ObservedStream<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let result = Pin::new(&mut self.inner).poll_write(cx, buf);
        if matches!(&result, Poll::Ready(Err(_))) {
            log::debug!("SFTP stream write terminated: {result:?}");
            self.lifetime.send_replace(());
        }
        result
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

pub(super) struct SftpClientHandler {
    pub(super) endpoint: String,
}

impl client::Handler for SftpClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &russh::keys::PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let endpoint = self.endpoint.clone();
        let public_key = server_public_key.public_key();
        match tokio::task::spawn_blocking(move || verify_host_key(&endpoint, &public_key)).await {
            Ok(Ok(accepted)) => Ok(accepted),
            Ok(Err(error)) => {
                log::info!("SFTP host key verification failed: {error:#}");
                Ok(false)
            }
            Err(error) => {
                log::info!("SFTP host key verification task failed: {error}");
                Ok(false)
            }
        }
    }
}

pub(super) fn ssh_config() -> client::Config {
    client::Config {
        inactivity_timeout: Some(Duration::from_secs(30)),
        keepalive_interval: Some(Duration::from_secs(15)),
        keepalive_max: 3,
        ..Default::default()
    }
}

pub(super) async fn request_sftp_subsystem(
    channel: &mut Channel<client::Msg>,
    workspace_id: &str,
) -> Result<()> {
    channel
        .request_subsystem(true, "sftp")
        .await
        .context("发送远程 SFTP 子系统请求失败")?;
    // request_subsystem only queues the request. ChannelStream ignores control
    // messages, so consume the acknowledgement before starting the SFTP codec.
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match channel.wait().await {
                Some(ChannelMsg::Success) => {
                    log::debug!("SFTP subsystem accepted: workspace_id={workspace_id}");
                    return Ok(());
                }
                Some(ChannelMsg::Failure) => {
                    bail!("远端拒绝启动 SFTP 子系统，请检查 SSH 服务的 Subsystem sftp 配置");
                }
                Some(ChannelMsg::Eof | ChannelMsg::Close) | None => {
                    bail!(
                        "远端在确认 SFTP 子系统前关闭了通道，请检查 SSH 服务的 Subsystem sftp 配置"
                    );
                }
                Some(ChannelMsg::ExtendedData { data, .. }) => {
                    bail!(
                        "远端启动 SFTP 子系统失败: {}",
                        String::from_utf8_lossy(&data)
                    );
                }
                Some(ChannelMsg::Data { .. }) => {
                    bail!("远端在确认 SFTP 子系统前返回了非预期数据");
                }
                Some(message) => {
                    log::debug!(
                        "SFTP subsystem pending: workspace_id={workspace_id}, message={message:?}"
                    );
                }
            }
        }
    })
    .await
    .context("等待远端确认 SFTP 子系统超时")?
}
