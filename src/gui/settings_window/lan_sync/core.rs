use gpui_kit::*;

use crate::domain::lan_sync::LanSyncSettings;

use super::LanSyncSettingsPanel;

impl LanSyncSettingsPanel {
    pub(super) fn generate_sync_password(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let code = uuid::Uuid::new_v4().simple().to_string();
        let password = code[..16].to_owned();
        self.sync_password
            .update(cx, |input, cx| input.set_value(password, window, cx));
        self.error = None;
        self.notice = Some("已生成随机同步密码，请在另一台设备输入相同密码后点击保存".to_owned());
        cx.notify();
    }

    pub(super) fn copy_sync_password(
        &mut self,
        _: &ClickEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let password = self.sync_password.read(cx).value().to_string();
        if password.is_empty() {
            self.error = Some("同步密码为空，无法复制".to_owned());
            self.notice = None;
        } else {
            cx.write_to_clipboard(ClipboardItem::new_string(password));
            self.error = None;
            self.notice = Some("已复制同步密码到剪贴板".to_owned());
        }
        cx.notify();
    }

    pub(super) fn copy_local_endpoint(
        &mut self,
        endpoint: String,
        cx: &mut Context<Self>,
    ) {
        cx.write_to_clipboard(ClipboardItem::new_string(endpoint.clone()));
        self.error = None;
        self.notice = Some(format!("已复制本机同步地址：{endpoint}"));
        cx.notify();
    }

    pub(super) fn select_peer(
        &mut self,
        endpoint: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.peer_address
            .update(cx, |input, cx| input.set_value(endpoint.clone(), window, cx));
        self.error = None;
        self.notice = Some(format!("已选择局域网设备：{endpoint}"));
        cx.notify();
    }

    pub(super) fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.loading || self.busy {
            return;
        }
        self.submit_server_settings(enabled, cx);
    }

    pub(super) fn apply_server_settings(
        &mut self,
        _: &ClickEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.loading || self.busy {
            return;
        }
        self.submit_server_settings(self.enabled, cx);
    }

    fn submit_server_settings(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let port = match self.port.read(cx).value().trim().parse::<u16>() {
            Ok(port) if port > 0 => port,
            _ => {
                self.error = Some("监听端口必须是 1-65535 之间的整数".to_owned());
                self.notice = None;
                cx.notify();
                return;
            }
        };
        let sync_password = self.sync_password.read(cx).value().to_string();
        if enabled && sync_password.trim().len() < 4 {
            self.error = Some("开启局域网同步服务前，请先设置至少 4 位同步密码".to_owned());
            self.notice = None;
            cx.notify();
            return;
        }
        let settings = LanSyncSettings {
            enabled,
            port,
            device_id: self.device_id.clone(),
            device_name: self.device_name.read(cx).value().trim().to_owned(),
            sync_password,
            last_peer_address: self.peer_address.read(cx).value().trim().to_owned(),
        };

        self.busy = true;
        self.error = None;
        self.notice = None;
        cx.notify();

        let application = crate::application::APPLICATION.clone();
        cx.spawn(async move |this, cx| {
            let result = crate::application::run_application(async move {
                application.lan_sync.update_settings(settings).await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(status) => {
                        this.enabled = status.running;
                        this.error = None;
                        this.notice = Some(if status.running {
                            format!("局域网同步服务已启动（端口 {}）", status.port)
                        } else {
                            "局域网同步服务配置已保存并停止监听".to_owned()
                        });
                    }
                    Err(error) => {
                        this.error = Some(error);
                        this.notice = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn scan_peers(
        &mut self,
        _: &ClickEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.sync_busy {
            return;
        }
        self.error = None;
        self.notice = Some("正在局域网广播发现设备…".to_owned());
        cx.notify();

        let application = crate::application::APPLICATION.clone();
        cx.spawn(async move |this, cx| {
            let result = crate::application::run_application(async move {
                application.lan_sync.scan_peers().await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = result {
                    this.error = Some(error);
                    this.notice = None;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn probe_peer(
        &mut self,
        _: &ClickEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sync_busy {
            return;
        }
        let endpoint = self.peer_address.read(cx).value().trim().to_owned();
        if endpoint.is_empty() {
            self.error = Some("请先输入或选择对方设备地址".to_owned());
            self.notice = None;
            cx.notify();
            return;
        }
        self.sync_busy = true;
        self.error = None;
        self.notice = None;
        cx.notify();

        let application = crate::application::APPLICATION.clone();
        cx.spawn(async move |this, cx| {
            let result = crate::application::run_application(async move {
                application.lan_sync.probe_peer(endpoint).await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.sync_busy = false;
                match result {
                    Ok(info) => {
                        this.error = None;
                        this.notice = Some(info);
                    }
                    Err(error) => {
                        this.error = Some(error);
                        this.notice = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn pull_from_peer(
        &mut self,
        _: &ClickEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_sync_transfer(true, cx);
    }

    pub(super) fn push_to_peer(
        &mut self,
        _: &ClickEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_sync_transfer(false, cx);
    }

    fn run_sync_transfer(&mut self, pull: bool, cx: &mut Context<Self>) {
        if self.sync_busy {
            return;
        }
        let endpoint = self.peer_address.read(cx).value().trim().to_owned();
        if endpoint.is_empty() {
            self.error = Some("请先输入或选择对方设备地址".to_owned());
            self.notice = None;
            cx.notify();
            return;
        }
        let peer_pw = self.peer_password.read(cx).value().to_string();
        let sync_password = if peer_pw.trim().is_empty() {
            self.sync_password.read(cx).value().to_string()
        } else {
            peer_pw
        };
        if sync_password.trim().is_empty() {
            self.error = Some("请输入同步密码（或先在上方填写本机同步密码）".to_owned());
            self.notice = None;
            cx.notify();
            return;
        }

        self.sync_busy = true;
        self.error = None;
        self.notice = Some(if pull {
            "正在从对方设备增量拉取并合并配置…".to_owned()
        } else {
            "正在加密并增量推送配置到对方设备…".to_owned()
        });
        cx.notify();

        let application = crate::application::APPLICATION.clone();
        cx.spawn(async move |this, cx| {
            let result = crate::application::run_application(async move {
                if pull {
                    application
                        .lan_sync
                        .pull_from_peer(endpoint, sync_password)
                        .await
                } else {
                    application
                        .lan_sync
                        .push_to_peer(endpoint, sync_password)
                        .await
                }
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.sync_busy = false;
                match result {
                    Ok(summary) => {
                        this.error = None;
                        this.notice = Some(summary);
                    }
                    Err(error) => {
                        this.error = Some(error);
                        this.notice = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
