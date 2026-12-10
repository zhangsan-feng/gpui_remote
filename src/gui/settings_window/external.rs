use super::SettingsOperationWindow;
use crate::gui::component::window::window_center_options;
use gpui_kit::*;

pub(crate) fn open_settings_window(window: &mut Window, cx: &mut App) {
    open_settings_section(super::SettingsSection::Proxy, window, cx);
}

fn open_settings_section(section: super::SettingsSection, window: &mut Window, cx: &mut App) {
    let mut options = window_center_options(window, size(px(980.), px(680.)));
    options.titlebar = Some(TitlebarOptions {
        title: None,
        appears_transparent: true,
        traffic_light_position: None,
    });
    options.window_decorations = Some(WindowDecorations::Client);
    options.kind = WindowKind::Dialog;
    options.is_resizable = false;
    options.is_minimizable = false;

    let opening = cx.open_window(options, move |window, cx| {
        window.on_window_should_close(cx, |window, _| {
            window.remove_window();
            false
        });
        let settings = cx.new(|cx| {
            let mut settings = SettingsOperationWindow::new(window, cx);
            settings.select_section(section, cx);
            settings
        });
        cx.new(|cx| gpui_kit::component::Root::new(settings, window, cx))
    });
    cx.spawn(async move |_| match opening.await {
        Ok(_) => log::debug!("settings_and_services_window_opened"),
        Err(error) => log::error!("settings_and_services_window_open_failed: {error}"),
    })
    .detach();
}

pub(crate) fn open_network_settings_window(proxy: bool, window: &mut Window, cx: &mut App) {
    open_settings_section(
        if proxy {
            super::SettingsSection::Proxy
        } else {
            super::SettingsSection::SshTunnel
        },
        window,
        cx,
    );
}
