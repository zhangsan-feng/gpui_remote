mod core;
mod ui;

use gpui_kit::component::input::InputState;
use gpui_kit::*;

use crate::domain::lan_sync::LanSyncSettings;

pub(super) struct LanSyncSettingsPanel {
    loading: bool,
    busy: bool,
    sync_busy: bool,
    enabled: bool,
    device_id: String,
    device_name: Entity<InputState>,
    port: Entity<InputState>,
    sync_password: Entity<InputState>,
    peer_address: Entity<InputState>,
    peer_password: Entity<InputState>,
    error: Option<String>,
    notice: Option<String>,
}

impl LanSyncSettingsPanel {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let defaults = LanSyncSettings::default();
        let device_name =
            Self::input_with_value(defaults.device_name.clone(), "本机设备名称", window, cx);
        let port = Self::input_with_value(defaults.port.to_string(), "监听端口", window, cx);
        let sync_password = Self::input_with_value(
            defaults.sync_password.clone(),
            "同步密码（至少 4 位，端到端加密）",
            window,
            cx,
        );
        let peer_address = Self::input_with_value(
            String::new(),
            "对方设备地址，例如 192.168.1.100:29580",
            window,
            cx,
        );
        let peer_password = Self::input_with_value(
            String::new(),
            "留空则使用上方本机同步密码",
            window,
            cx,
        );

        let window_handle = window.window_handle();
        let application = crate::application::APPLICATION.clone();
        let device_name_for_load = device_name.clone();
        let port_for_load = port.clone();
        let sync_password_for_load = sync_password.clone();
        let peer_address_for_load = peer_address.clone();
        cx.spawn(async move |this, cx| {
            let result = crate::application::run_application(async move {
                let settings = application.lan_sync.current_settings().await?;
                let _ = application.lan_sync.scan_peers().await;
                Ok(settings)
            })
            .await;
            match result {
                Ok(settings) => {
                    let enabled = settings.enabled;
                    let device_id = settings.device_id;
                    let name = settings.device_name;
                    let port_text = settings.port.to_string();
                    let password = settings.sync_password;
                    let last_peer = settings.last_peer_address;
                    let _ = cx.update_window(window_handle, |_, window, cx| {
                        device_name_for_load
                            .update(cx, |input, cx| input.set_value(name, window, cx));
                        port_for_load
                            .update(cx, |input, cx| input.set_value(port_text, window, cx));
                        sync_password_for_load
                            .update(cx, |input, cx| input.set_value(password, window, cx));
                        peer_address_for_load
                            .update(cx, |input, cx| input.set_value(last_peer, window, cx));
                    });
                    let _ = this.update(cx, |this, cx| {
                        this.enabled = enabled;
                        this.device_id = device_id;
                        this.loading = false;
                        this.error = None;
                        cx.notify();
                    });
                }
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        this.loading = false;
                        this.error = Some(error);
                        cx.notify();
                    });
                }
            }
        })
        .detach();

        let mut gui_refresh = crate::event_bus::EVENT_BUS
            .refresh_gui
            .subscribe(crate::event_bus::refresh_gui::GuiComponent::Services);
        cx.spawn(async move |this, cx| {
            while gui_refresh.changed().await.is_ok() {
                gui_refresh.take_pending();
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();

        Self {
            loading: true,
            busy: false,
            sync_busy: false,
            enabled: defaults.enabled,
            device_id: defaults.device_id,
            device_name,
            port,
            sync_password,
            peer_address,
            peer_password,
            error: None,
            notice: None,
        }
    }

    fn input_with_value(
        value: String,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .default_value(value)
        })
    }
}

impl Render for LanSyncSettingsPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_view(cx)
    }
}
