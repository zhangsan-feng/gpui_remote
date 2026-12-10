use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use http_body_util::Empty;
use hyper::{Method, Request, StatusCode, Uri, body::Bytes, client::conn::http1, header, upgrade};
use hyper_util::rt::TokioIo;
use tokio::{net::TcpStream, time::timeout};

use crate::domain::session::ProxyConfig;

use super::ProxyStream;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

pub(super) async fn connect(
    target: (&str, u16),
    proxy: &ProxyConfig,
) -> Result<Box<dyn ProxyStream>> {
    timeout(CONNECT_TIMEOUT, open_tunnel(target, proxy))
        .await
        .context("HTTP CONNECT 握手超时")?
        .with_context(|| format!("通过 HTTP 代理 {}:{} 建立隧道失败", proxy.host, proxy.port))
}

async fn open_tunnel(target: (&str, u16), proxy: &ProxyConfig) -> Result<Box<dyn ProxyStream>> {
    let (host, port) = target;
    let authority = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    ensure!(!host.contains('@'), "无效的 HTTP CONNECT 目标主机");
    let uri = Uri::builder()
        .authority(authority.as_str())
        .build()
        .context("无效的 HTTP CONNECT 目标地址")?;
    let mut request = Request::builder()
        .method(Method::CONNECT)
        .uri(uri)
        .header(header::HOST, authority.as_str());
    if !proxy.username.is_empty() {
        let credentials = STANDARD.encode(format!("{}:{}", proxy.username, proxy.password));
        let mut header = header::HeaderValue::from_str(&format!("Basic {credentials}"))?;
        header.set_sensitive(true);
        request = request.header(header::PROXY_AUTHORIZATION, header);
    }
    let request = request.body(Empty::<Bytes>::new())?;
    let proxy_host = proxy.host.trim_start_matches('[').trim_end_matches(']');
    let socket = TcpStream::connect((proxy_host, proxy.port))
        .await
        .context("无法连接代理服务器")?;
    let (mut sender, connection) = http1::handshake(TokioIo::new(socket)).await?;
    let (_, tunnel) = tokio::try_join!(
        async {
            connection
                .with_upgrades()
                .await
                .context("HTTP 代理连接中断")
        },
        async {
            let mut response = sender
                .send_request(request)
                .await
                .context("发送 CONNECT 请求失败")?;
            let status = response.status();
            ensure!(
                status != StatusCode::PROXY_AUTHENTICATION_REQUIRED,
                "HTTP 代理要求认证或拒绝了凭据（407）"
            );
            ensure!(
                status.is_success(),
                "HTTP 代理拒绝 CONNECT 请求（{status}）"
            );
            upgrade::on(&mut response)
                .await
                .context("HTTP 代理未建立隧道")
        },
    )?;
    Ok(Box::new(TokioIo::new(tunnel)))
}
