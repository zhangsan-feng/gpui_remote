mod core;
mod ui;

use gpui_kit::component::input::InputState;
use gpui_kit::*;

use crate::domain::security::VaultStatus;

pub(super) struct SecuritySettingsPanel {
    status: VaultStatus,
    busy: bool,
    error: Option<String>,
    notice: Option<String>,
    unlock_password: Entity<InputState>,
    current_password: Entity<InputState>,
    new_password: Entity<InputState>,
    confirm_password: Entity<InputState>,
    disable_password: Entity<InputState>,
}

impl SecuritySettingsPanel {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let status = crate::application::APPLICATION
            .security
            .status()
            .unwrap_or_default();
        Self {
            status,
            busy: false,
            error: None,
            notice: None,
            unlock_password: Self::password_input("输入主密码以解锁凭据库", window, cx),
            current_password: Self::password_input("当前主密码", window, cx),
            new_password: Self::password_input("新主密码（至少 6 位）", window, cx),
            confirm_password: Self::password_input("再次输入新主密码", window, cx),
            disable_password: Self::password_input("输入当前主密码以关闭保护", window, cx),
        }
    }

    fn password_input(
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
    }

    pub(super) fn refresh_status(&mut self, cx: &mut Context<Self>) {
        if let Ok(status) = crate::application::APPLICATION.security.status() {
            self.status = status;
            cx.notify();
        }
    }
}

impl Render for SecuritySettingsPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_view(cx)
    }
}
