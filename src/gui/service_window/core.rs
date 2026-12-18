use gpui_kit::*;
use std::time::{Duration, Instant};

use crate::application::mcp::McpSettings;

use super::{ServiceOperation, ServicesOperationWindow};

const MIN_OPERATION_FEEDBACK_DURATION: Duration = Duration::from_millis(500);

pub(super) async fn keep_operation_feedback_visible_since(started_at: Instant) {
    let remaining = MIN_OPERATION_FEEDBACK_DURATION.saturating_sub(started_at.elapsed());
    tokio::time::sleep(remaining).await;
}

impl ServicesOperationWindow {
    pub(super) fn operation_for_apply(
        current_enabled: bool,
        target_enabled: bool,
    ) -> ServiceOperation {
        match (current_enabled, target_enabled) {
            (false, false) => ServiceOperation::SavingConfig,
            (true, true) => ServiceOperation::Restarting,
            (false, true) => ServiceOperation::Starting,
            (true, false) => ServiceOperation::Stopping,
        }
    }

    pub(super) fn set_mcp_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.mcp_operation.is_none() && self.mcp_enabled != enabled {
            self.apply_mcp_settings_for_enabled(enabled, cx);
        }
    }

    pub(super) fn set_mcp_token_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.mcp_operation.is_none() && self.mcp_token_enabled != enabled {
            self.mcp_token_enabled = enabled;
            self.mcp_error = None;
            cx.notify();
        }
    }

    pub(super) fn generate_mcp_token(
        &mut self,
        _: &ClickEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.mcp_token = uuid::Uuid::new_v4().simple().to_string();
        self.mcp_error = None;
        cx.notify();
    }

    pub(super) fn copy_mcp_token(
        &mut self,
        _: &ClickEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mcp_token.is_empty() {
            self.mcp_error = Some("请先设置或随机生成 MCP Token".to_owned());
        } else {
            cx.write_to_clipboard(ClipboardItem::new_string(self.mcp_token.clone()));
            self.mcp_error = None;
        }
        cx.notify();
    }

    pub(super) fn copy_mcp_config(
        &mut self,
        _: &ClickEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let port = self.mcp_port.read(cx).value().trim().parse::<u16>();

        let result = if port.as_ref().is_err() || port == Ok(0) {
            Err("MCP Port 必须是 1-65535 的数字".to_owned())
        } else if self.mcp_token_enabled && self.mcp_token.is_empty() {
            Err("MCP Token 不能为空".to_owned())
        } else {
            let port = port.expect("MCP 端口已校验");
            let server = if self.mcp_token_enabled {
                serde_json::json!({
                    "url": format!("http://127.0.0.1:{port}/mcp"),
                    "headers": {
                        "Authorization": format!("Bearer {}", self.mcp_token),
                    },
                    "description": "本地 MCP 服务，用于通过 SSH/SFTP 操作远程主机",
                })
            } else {
                serde_json::json!({
                    "url": format!("http://127.0.0.1:{port}/mcp"),
                    "description": "本地 MCP 服务，用于通过 SSH/SFTP 操作远程主机",
                })
            };
            let config = serde_json::json!({
                "mcpServers": {
                    "gpui-remote": server,
                },
            });
            serde_json::to_string(&config).map_err(|error| error.to_string())
        };

        match result {
            Ok(config) => {
                cx.write_to_clipboard(ClipboardItem::new_string(config));
                self.mcp_error = None;
            }
            Err(error) => {
                self.mcp_error = Some(error);
            }
        }
        cx.notify();
    }

    pub(super) fn apply_mcp_settings(
        &mut self,
        _: &ClickEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_mcp_settings_for_enabled(self.mcp_enabled, cx);
    }

    fn apply_mcp_settings_for_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.mcp_operation.is_some() {
            return;
        }
        let port = self.mcp_port.read(cx).value().trim().parse::<u16>();
        let port = match port {
            Ok(port) if port > 0 => port,
            _ => {
                self.mcp_error = Some("MCP Port 必须是 1-65535 的数字".to_owned());
                cx.notify();
                return;
            }
        };
        let token = self.mcp_token.clone();
        if self.mcp_token_enabled && token.is_empty() {
            self.mcp_error = Some("MCP Token 不能为空".to_owned());
            cx.notify();
            return;
        }

        let application = crate::application::APPLICATION.clone();
        let current = application.mcp.current_settings();
        let settings = McpSettings {
            id: current.id,
            enabled,
            token_enabled: self.mcp_token_enabled,
            host: "0.0.0.0".to_owned(),
            port,
            token,
            updated_at: chrono::Utc::now().to_rfc3339(),
        };
        let operation_started_at = Instant::now();
        self.mcp_operation = Some(Self::operation_for_apply(self.mcp_enabled, enabled));
        self.mcp_error = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = crate::application::run_application(async move {
                application.mcp.update_settings(settings).await
            })
            .await;
            keep_operation_feedback_visible_since(operation_started_at).await;
            let _ = this.update(cx, |this, cx| {
                this.mcp_operation = None;
                match result {
                    Ok(settings) => {
                        this.mcp_enabled = settings.enabled;
                        this.mcp_token_enabled = settings.token_enabled;
                        this.mcp_token = settings.token;
                        this.mcp_error = None;
                    }
                    Err(error) => {
                        this.mcp_error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
