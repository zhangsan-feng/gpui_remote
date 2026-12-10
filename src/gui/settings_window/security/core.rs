use gpui_kit::*;

use super::SecuritySettingsPanel;

impl SecuritySettingsPanel {
    pub(super) fn unlock(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let password = self.unlock_password.read(cx).value().to_string();
        if password.is_empty() {
            self.error = Some("请输入主密码".to_owned());
            self.notice = None;
            cx.notify();
            return;
        }
        self.busy = true;
        self.error = None;
        self.notice = None;
        cx.notify();

        let application = crate::application::APPLICATION.clone();
        let input = self.unlock_password.clone();
        let window_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let result = crate::application::run_application(async move {
                application.security.unlock(password).await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(status) => {
                        this.status = status;
                        this.error = None;
                        this.notice = Some("凭据库已解锁，可正常连接会话与执行配置同步".to_owned());
                        let _ = cx.update_window(window_handle, |_, window, cx| {
                            input.update(cx, |input, cx| input.set_value(String::new(), window, cx));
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

    pub(super) fn lock(&mut self, _: &ClickEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        match crate::application::APPLICATION.security.lock() {
            Ok(status) => {
                self.status = status;
                self.error = None;
                self.notice = Some("凭据库已立即锁定，内存中数据密钥已清零".to_owned());
            }
            Err(error) => {
                self.error = Some(error);
                self.notice = None;
            }
        }
        cx.notify();
    }

    pub(super) fn enable_master_password(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let new_password = self.new_password.read(cx).value().to_string();
        let confirm = self.confirm_password.read(cx).value().to_string();
        if new_password.chars().count() < 6 {
            self.error = Some("主密码长度至少需要 6 位".to_owned());
            self.notice = None;
            cx.notify();
            return;
        }
        if new_password != confirm {
            self.error = Some("两次输入的主密码不一致".to_owned());
            self.notice = None;
            cx.notify();
            return;
        }
        self.busy = true;
        self.error = None;
        self.notice = None;
        cx.notify();

        let application = crate::application::APPLICATION.clone();
        let new_input = self.new_password.clone();
        let confirm_input = self.confirm_password.clone();
        let window_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let result = crate::application::run_application(async move {
                application.security.enable_master_password(new_password).await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(status) => {
                        this.status = status;
                        this.error = None;
                        this.notice = Some("主密码保护已启用，下次启动需输入主密码解锁凭据".to_owned());
                        let _ = cx.update_window(window_handle, |_, window, cx| {
                            new_input.update(cx, |input, cx| {
                                input.set_value(String::new(), window, cx)
                            });
                            confirm_input.update(cx, |input, cx| {
                                input.set_value(String::new(), window, cx)
                            });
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

    pub(super) fn change_master_password(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let current = self.current_password.read(cx).value().to_string();
        let new_password = self.new_password.read(cx).value().to_string();
        let confirm = self.confirm_password.read(cx).value().to_string();
        if current.is_empty() {
            self.error = Some("请输入当前主密码".to_owned());
            self.notice = None;
            cx.notify();
            return;
        }
        if new_password.chars().count() < 6 {
            self.error = Some("新主密码长度至少需要 6 位".to_owned());
            self.notice = None;
            cx.notify();
            return;
        }
        if new_password != confirm {
            self.error = Some("两次输入的新主密码不一致".to_owned());
            self.notice = None;
            cx.notify();
            return;
        }
        self.busy = true;
        self.error = None;
        self.notice = None;
        cx.notify();

        let application = crate::application::APPLICATION.clone();
        let current_input = self.current_password.clone();
        let new_input = self.new_password.clone();
        let confirm_input = self.confirm_password.clone();
        let window_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let result = crate::application::run_application(async move {
                application
                    .security
                    .change_master_password(current, new_password)
                    .await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(status) => {
                        this.status = status;
                        this.error = None;
                        this.notice = Some("主密码已更新".to_owned());
                        let _ = cx.update_window(window_handle, |_, window, cx| {
                            current_input.update(cx, |input, cx| {
                                input.set_value(String::new(), window, cx)
                            });
                            new_input.update(cx, |input, cx| {
                                input.set_value(String::new(), window, cx)
                            });
                            confirm_input.update(cx, |input, cx| {
                                input.set_value(String::new(), window, cx)
                            });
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

    pub(super) fn disable_master_password(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let current = self.disable_password.read(cx).value().to_string();
        if current.is_empty() {
            self.error = Some("请输入当前主密码以确认关闭".to_owned());
            self.notice = None;
            cx.notify();
            return;
        }
        self.busy = true;
        self.error = None;
        self.notice = None;
        cx.notify();

        let application = crate::application::APPLICATION.clone();
        let disable_input = self.disable_password.clone();
        let window_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let result = crate::application::run_application(async move {
                application.security.disable_master_password(current).await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(status) => {
                        this.status = status;
                        this.error = None;
                        this.notice = Some("已切换回系统凭据保护（默认无感模式）".to_owned());
                        let _ = cx.update_window(window_handle, |_, window, cx| {
                            disable_input.update(cx, |input, cx| {
                                input.set_value(String::new(), window, cx)
                            });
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
}
