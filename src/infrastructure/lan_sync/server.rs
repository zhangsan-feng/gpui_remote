use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde::{Deserialize, Serialize};
use tokio::{net::TcpListener, sync::oneshot};

use crate::{
    application::Application,
    domain::lan_sync::{FullConfigSnapshot, LAN_SYNC_PROTOCOL_VERSION},
    infrastructure::security::cipher,
};

pub(super) const PULL_AUTH_CHALLENGE: &[u8] = b"gpui_remote:sync:pull:v1";
const MAX_SYNC_BODY_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct SyncInfoResponse {
    pub(super) device_id: String,
    pub(super) device_name: String,
    pub(super) protocol_version: u32,
    pub(super) requires_password: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct SyncPullRequest {
    pub(super) auth_envelope: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct SyncPullResponse {
    pub(super) device_name: String,
    pub(super) encrypted_payload: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct SyncPushRequest {
    pub(super) source_device_name: String,
    pub(super) encrypted_payload: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct SyncPushResponse {
    pub(super) ok: bool,
    pub(super) summary: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct SyncErrorResponse {
    pub(super) error: String,
}

#[derive(Clone)]
pub(super) struct SyncServerState {
    pub(super) application: Application,
    pub(super) device_id: Arc<str>,
    pub(super) device_name: Arc<str>,
    pub(super) sync_password: Arc<str>,
}

pub(super) async fn serve(
    listener: TcpListener,
    state: SyncServerState,
    stop: oneshot::Receiver<()>,
) {
    // Strictly use GET and POST endpoints per project conventions.
    let router = Router::new()
        .route("/api/sync/info", get(handle_info))
        .route("/api/sync/pull", post(handle_pull))
        .route("/api/sync/push", post(handle_push))
        .layer(DefaultBodyLimit::max(MAX_SYNC_BODY_BYTES))
        .with_state(state);

    let server = axum::serve(listener, router).with_graceful_shutdown(async move {
        let _ = stop.await;
    });
    if let Err(error) = server.await {
        log::warn!("局域网同步 HTTP 服务异常退出: {error}");
    }
}

async fn handle_info(State(state): State<SyncServerState>) -> impl IntoResponse {
    Json(SyncInfoResponse {
        device_id: state.device_id.to_string(),
        device_name: state.device_name.to_string(),
        protocol_version: LAN_SYNC_PROTOCOL_VERSION,
        requires_password: true,
    })
}

async fn handle_pull(
    State(state): State<SyncServerState>,
    Json(request): Json<SyncPullRequest>,
) -> Result<Json<SyncPullResponse>, (StatusCode, Json<SyncErrorResponse>)> {
    if state.sync_password.is_empty() {
        return Err(err_response(
            StatusCode::PRECONDITION_FAILED,
            "服务端尚未配置同步密码",
        ));
    }
    let auth_blob = BASE64
        .decode(&request.auth_envelope)
        .map_err(|_| err_response(StatusCode::BAD_REQUEST, "无效的认证报文格式"))?;
    let sync_password = state.sync_password.clone();
    let verified = tokio::task::spawn_blocking(move || {
        cipher::decrypt_sync_payload(&sync_password, &auth_blob)
    })
    .await
    .map_err(|error| err_response(StatusCode::INTERNAL_SERVER_ERROR, format!("校验任务失败: {error}")))?
    .map_err(|_| err_response(StatusCode::UNAUTHORIZED, "同步密码错误"))?;

    if verified.as_slice() != PULL_AUTH_CHALLENGE {
        return Err(err_response(StatusCode::UNAUTHORIZED, "同步密码校验未通过"));
    }

    let snapshot = state
        .application
        .lan_sync
        .export_full_snapshot()
        .await
        .map_err(|error| err_response(StatusCode::INTERNAL_SERVER_ERROR, error))?;
    let json_bytes = serde_json::to_vec(&snapshot).map_err(|error| {
        err_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("序列化配置快照失败: {error}"),
        )
    })?;

    let sync_password = state.sync_password.clone();
    let encrypted = tokio::task::spawn_blocking(move || {
        cipher::encrypt_sync_payload(&sync_password, &json_bytes)
    })
    .await
    .map_err(|error| err_response(StatusCode::INTERNAL_SERVER_ERROR, format!("加密任务失败: {error}")))?
    .map_err(|error| err_response(StatusCode::INTERNAL_SERVER_ERROR, error))?;

    let device_name = state.device_name.to_string();
    state
        .application
        .lan_sync
        .record_sync_event("已响应局域网设备的拉取同步请求".to_owned())
        .await;
    Ok(Json(SyncPullResponse {
        device_name,
        encrypted_payload: BASE64.encode(encrypted),
    }))
}

async fn handle_push(
    State(state): State<SyncServerState>,
    Json(request): Json<SyncPushRequest>,
) -> Result<Json<SyncPushResponse>, (StatusCode, Json<SyncErrorResponse>)> {
    if state.sync_password.is_empty() {
        return Err(err_response(
            StatusCode::PRECONDITION_FAILED,
            "服务端尚未配置同步密码",
        ));
    }
    let blob = BASE64
        .decode(&request.encrypted_payload)
        .map_err(|_| err_response(StatusCode::BAD_REQUEST, "无效的加密同步包"))?;
    let sync_password = state.sync_password.clone();
    let decrypted = tokio::task::spawn_blocking(move || {
        cipher::decrypt_sync_payload(&sync_password, &blob)
    })
    .await
    .map_err(|error| err_response(StatusCode::INTERNAL_SERVER_ERROR, format!("解密任务失败: {error}")))?
    .map_err(|_| err_response(StatusCode::UNAUTHORIZED, "同步密码错误或数据包损坏"))?;

    let snapshot: FullConfigSnapshot = serde_json::from_slice(&decrypted)
        .map_err(|error| err_response(StatusCode::BAD_REQUEST, format!("解析配置快照失败: {error}")))?;
    let summary = state
        .application
        .lan_sync
        .apply_full_snapshot(snapshot)
        .await
        .map_err(|error| err_response(StatusCode::INTERNAL_SERVER_ERROR, error))?;
    let event_summary = format!("收到来自「{}」的推送：{summary}", request.source_device_name);
    state
        .application
        .lan_sync
        .record_sync_event(event_summary.clone())
        .await;
    Ok(Json(SyncPushResponse {
        ok: true,
        summary,
    }))
}

fn err_response(
    status: StatusCode,
    message: impl Into<String>,
) -> (StatusCode, Json<SyncErrorResponse>) {
    (
        status,
        Json(SyncErrorResponse {
            error: message.into(),
        }),
    )
}
