use gpui_kit::*;

use crate::domain::session::NewSession;

use super::{ConnectionProtocol, SessionOperationWindow};

impl SessionOperationWindow {
    pub(super) fn draft(&self, cx: &App) -> Result<NewSession, String> {
        let proxy = if self.protocol.is_ftp() {
            None
        } else {
            self.proxy_select.read(cx).selected_value()
        };
        let tunnel = if self.protocol == ConnectionProtocol::SshAndSftp {
            self.selected_tunnel(cx)
        } else {
            None
        };
        let draft = NewSession {
            connection_protocol: self.protocol,
            name: self.name.read(cx).value().trim().to_owned(),
            host: self.host.read(cx).value().trim().to_owned(),
            port: parse_port(self.port.read(cx).value().as_ref(), "连接")?,
            username: self.username.read(cx).value().trim().to_owned(),
            password: self.password.read(cx).value().to_string(),
            private_key_path: if self.protocol.is_ftp() {
                None
            } else {
                self.private_key_path.clone()
            },
            proxy_config_id: proxy.and_then(|choice| choice.id.clone()),
            ssh_tunnel_config_id: tunnel.and_then(|choice| choice.id.clone()),
            proxy: proxy.and_then(|choice| choice.config.clone()),
            ssh_reverse_tunnel: tunnel.and_then(|choice| choice.config.clone()),
        };

        draft.validate().map_err(str::to_owned)?;
        Ok(draft)
    }

    pub(super) fn select_protocol(
        &mut self,
        protocol: ConnectionProtocol,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let old_default = if self.protocol.is_ftp() { "21" } else { "22" };
        let port = self.port.read(cx).value();
        if port.trim().is_empty() || port.as_ref() == old_default {
            let default_port = if protocol.is_ftp() { "21" } else { "22" };
            self.port
                .update(cx, |input, cx| input.set_value(default_port, window, cx));
        }
        self.protocol = protocol;
        self.error = None;
        cx.notify();
    }

    pub(super) fn choose_private_key(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择 SSH 私钥".into()),
        });
        let this = cx.weak_entity();
        window
            .spawn(cx, async move |cx| {
                let paths = match receiver.await {
                    Ok(Ok(Some(paths))) => paths,
                    _ => return Ok::<(), anyhow::Error>(()),
                };
                let Some(path) = paths.into_iter().next() else {
                    return Ok(());
                };
                let path = path.to_string_lossy().into_owned();
                cx.update(|_, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.private_key_path = Some(path);
                        cx.notify();
                    });
                })?;
                Ok(())
            })
            .detach();
    }

    pub(super) fn clear_private_key(
        &mut self,
        _: &ClickEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.private_key_path = None;
        cx.notify();
    }
}

fn parse_port(value: &str, label: &str) -> Result<u16, String> {
    value
        .trim()
        .parse::<u16>()
        .map_err(|_| format!("{label}端口格式不正确"))
}
