use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use http_body_util::{BodyExt, Full};
use hyper::{Method, Request, StatusCode, body::Bytes, header::CONTENT_TYPE};
use hyper_util::rt::TokioIo;
use tokio::{net::TcpStream, time::timeout};

use crate::{
    domain::lan_sync::FullConfigSnapshot,
    infrastructure::security::cipher,
};

use super::server::{
    PULL_AUTH_CHALLENGE, SyncErrorResponse, SyncInfoResponse, SyncPullRequest, SyncPullResponse,
    SyncPushRequest, SyncPushResponse,
};

const HTTP_TIMEOUT: Duration = Duration::from_secs(20);

pub(super) async fn probe_peer(endpoint: &str) -> Result<SyncInfoResponse, String> {
    let endpoint = normalize_endpoint(endpoint)?;
    let (status, body) = send_request(&endpoint, Method::GET, "/api/sync/info", None).await?;
    if status != StatusCode::OK {
        return Err(extract_error(status, &body));
    }
    serde_json::from_slice(&body).map_err(|error| format!("解析对方设备信息失败: {error}"))
}

pub(super) async fn pull_snapshot(
    endpoint: &str,
    sync_password: &str,
) -> Result<(String, FullConfigSnapshot), String> {
    let endpoint = normalize_endpoint(endpoint)?;
    if sync_password.trim().is_empty() {
        return Err("请输入同步密码".to_owned());
    }
    let password_owned = sync_password.to_owned();
    let auth_blob = tokio::task::spawn_blocking(move || {
        cipher::encrypt_sync_payload(&password_owned, PULL_AUTH_CHALLENGE)
    })
    .await
    .map_err(|error| format!("构建认证报文任务失败: {error}"))??;

    let payload = serde_json::to_vec(&SyncPullRequest {
        auth_envelope: BASE64.encode(auth_blob),
    })
    .map_err(|error| format!("编码拉取请求失败: {error}"))?;

    let (status, body) =
        send_request(&endpoint, Method::POST, "/api/sync/pull", Some(payload)).await?;
    if status != StatusCode::OK {
        return Err(extract_error(status, &body));
    }
    let response: SyncPullResponse =
        serde_json::from_slice(&body).map_err(|error| format!("解析拉取响应失败: {error}"))?;
    let encrypted = BASE64
        .decode(&response.encrypted_payload)
        .map_err(|error| format!("解码同步加密包失败: {error}"))?;
    let password_owned = sync_password.to_owned();
    let decrypted = tokio::task::spawn_blocking(move || {
        cipher::decrypt_sync_payload(&password_owned, &encrypted)
    })
    .await
    .map_err(|error| format!("解密同步包任务失败: {error}"))??;
    let snapshot: FullConfigSnapshot = serde_json::from_slice(&decrypted)
        .map_err(|error| format!("解析同步配置快照失败: {error}"))?;
    Ok((response.device_name, snapshot))
}

pub(super) async fn push_snapshot(
    endpoint: &str,
    sync_password: &str,
    source_device_name: String,
    snapshot: &FullConfigSnapshot,
) -> Result<String, String> {
    let endpoint = normalize_endpoint(endpoint)?;
    if sync_password.trim().is_empty() {
        return Err("请输入同步密码".to_owned());
    }
    let json_bytes =
        serde_json::to_vec(snapshot).map_err(|error| format!("序列化配置快照失败: {error}"))?;
    let password_owned = sync_password.to_owned();
    let encrypted = tokio::task::spawn_blocking(move || {
        cipher::encrypt_sync_payload(&password_owned, &json_bytes)
    })
    .await
    .map_err(|error| format!("加密同步包任务失败: {error}"))??;

    let payload = serde_json::to_vec(&SyncPushRequest {
        source_device_name,
        encrypted_payload: BASE64.encode(encrypted),
    })
    .map_err(|error| format!("编码推送请求失败: {error}"))?;

    let (status, body) =
        send_request(&endpoint, Method::POST, "/api/sync/push", Some(payload)).await?;
    if status != StatusCode::OK {
        return Err(extract_error(status, &body));
    }
    let response: SyncPushResponse =
        serde_json::from_slice(&body).map_err(|error| format!("解析推送响应失败: {error}"))?;
    Ok(response.summary)
}

fn normalize_endpoint(raw: &str) -> Result<String, String> {
    let trimmed = raw
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("请输入对方设备地址（例如 192.168.1.100:29580）".to_owned());
    }
    if trimmed.contains(':') {
        Ok(trimmed.to_owned())
    } else {
        Ok(format!(
            "{trimmed}:{}",
            crate::domain::lan_sync::DEFAULT_LAN_SYNC_PORT
        ))
    }
}

async fn send_request(
    endpoint: &str,
    method: Method,
    path: &str,
    json_body: Option<Vec<u8>>,
) -> Result<(StatusCode, Vec<u8>), String> {
    let endpoint_owned = endpoint.to_owned();
    timeout(HTTP_TIMEOUT, async move {
        let stream = TcpStream::connect(&endpoint_owned)
            .await
            .map_err(|error| format!("连接局域网设备 {endpoint_owned} 失败: {error}"))?;
        let io = TokioIo::new(stream);
        let (mut sender, conn) = hyper::client::conn::http1::handshake(io)
            .await
            .map_err(|error| format!("HTTP 握手失败: {error}"))?;
        tokio::spawn(async move {
            if let Err(error) = conn.await {
                log::debug!("lan_sync HTTP client connection closed: {error}");
            }
        });

        let mut builder = Request::builder()
            .method(method)
            .uri(path)
            .header(hyper::header::HOST, &endpoint_owned);
        let body = match json_body {
            Some(bytes) => {
                builder = builder.header(CONTENT_TYPE, "application/json");
                Full::new(Bytes::from(bytes))
            }
            None => Full::new(Bytes::new()),
        };
        let request = builder
            .body(body)
            .map_err(|error| format!("构造同步 HTTP 请求失败: {error}"))?;
        let response = sender
            .send_request(request)
            .await
            .map_err(|error| format!("发送同步请求失败: {error}"))?;
        let status = response.status();
        let collected = response
            .into_body()
            .collect()
            .await
            .map_err(|error| format!("读取同步响应体失败: {error}"))?
            .to_bytes();
        Ok((status, collected.to_vec()))
    })
    .await
    .map_err(|_| format!("连接局域网设备 {endpoint} 超时"))?
}

fn extract_error(status: StatusCode, body: &[u8]) -> String {
    if let Ok(parsed) = serde_json::from_slice::<SyncErrorResponse>(body)
        && !parsed.error.trim().is_empty()
    {
        return parsed.error;
    }
    format!("对方设备返回错误状态: {status}")
}
