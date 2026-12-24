use gpui_kit::component::{
    ActiveTheme,
    color_picker::{ColorPickerEvent, ColorPickerState},
    slider::{SliderEvent, SliderState},
};
use gpui_kit::*;

use crate::gui::{
    component::theme,
    service_window::{ServicesOperationWindow, ServicesSection},
};

mod core;
mod external;
mod lan_sync;
mod network_config;
mod security;
mod ui;

pub(crate) use external::{open_network_settings_window, open_settings_window};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsSection {
    Theme,
    Wallpaper,
    Terminal,
    Proxy,
    SshTunnel,
    Security,
    LanSync,
    Service(ServicesSection),
}

pub struct SettingsOperationWindow {
    proxy_editor: Entity<network_config::NetworkConfigEditor>,
    tunnel_editor: Entity<network_config::NetworkConfigEditor>,
    security_panel: Entity<security::SecuritySettingsPanel>,
    lan_sync_panel: Entity<lan_sync::LanSyncSettingsPanel>,
    services_panel: Entity<ServicesOperationWindow>,
    color_picker: Entity<ColorPickerState>,
    font_color_picker: Entity<ColorPickerState>,
    background_color_picker: Entity<ColorPickerState>,
    hover_color_picker: Entity<ColorPickerState>,
    selected_color_picker: Entity<ColorPickerState>,
    wallpaper_opacity: Entity<SliderState>,
    wallpaper_error: Option<String>,
    active_section: SettingsSection,
}

impl SettingsOperationWindow {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_global::<theme::TerminalAppearance>(|_, cx| cx.notify())
            .detach();
        let mut last_size = core::window_size(window);
        cx.observe_window_bounds(window, move |_, window, _| {
            if let Some(size) = core::window_size(window)
                && last_size != Some(size)
            {
                last_size = Some(size);
                crate::application::APPLICATION
                    .window
                    .record_settings_window_size(size);
            }
        })
        .detach();

        let color_picker = cx.new(|cx| {
            ColorPickerState::new(window, cx)
                .default_value(crate::gui::component::theme::CustomerUiColor::custom_accent(cx))
        });
        let font_color_picker = cx.new(|cx| {
            ColorPickerState::new(window, cx).default_value(
                crate::gui::component::theme::CustomerUiColor::font_color(cx)
                    .unwrap_or(cx.theme().foreground),
            )
        });
        let background_color_picker = cx.new(|cx| {
            ColorPickerState::new(window, cx).default_value(
                crate::gui::component::theme::CustomerUiColor::background_color(cx)
                    .unwrap_or(cx.theme().background),
            )
        });
        let hover_color_picker = cx.new(|cx| {
            ColorPickerState::new(window, cx).default_value(
                theme::CustomerUiColor::hover_color(cx).unwrap_or(cx.theme().colors.list_hover),
            )
        });
        let selected_color_picker = cx.new(|cx| {
            ColorPickerState::new(window, cx).default_value(
                theme::CustomerUiColor::selected_color(cx).unwrap_or(cx.theme().colors.list_active),
            )
        });
        let wallpaper_opacity_value =
            crate::gui::component::theme::CustomerUiColor::wallpaper_opacity(cx) * 100.;
        let wallpaper_opacity = cx.new(move |_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(1.)
                .default_value(wallpaper_opacity_value)
        });

        cx.subscribe(
            &color_picker,
            |_, _, event: &ColorPickerEvent, cx| match event {
                ColorPickerEvent::Change(Some(color)) => {
                    crate::gui::component::theme::CustomerTheme::select_custom(*color, cx);
                }
                ColorPickerEvent::Change(None) => {}
            },
        )
        .detach();
        cx.subscribe(&font_color_picker, |_, _, event: &ColorPickerEvent, cx| {
            if let ColorPickerEvent::Change(Some(color)) = event {
                crate::gui::component::theme::CustomerUiColor::set_font_color(*color, cx);
            }
        })
        .detach();
        cx.subscribe(
            &background_color_picker,
            |_, _, event: &ColorPickerEvent, cx| {
                if let ColorPickerEvent::Change(Some(color)) = event {
                    crate::gui::component::theme::CustomerUiColor::set_background_color(*color, cx);
                }
            },
        )
        .detach();
        cx.subscribe(&hover_color_picker, |_, _, event: &ColorPickerEvent, cx| {
            if let ColorPickerEvent::Change(Some(color)) = event {
                theme::CustomerUiColor::set_hover_color(*color, cx);
            }
        })
        .detach();
        cx.subscribe(
            &selected_color_picker,
            |_, _, event: &ColorPickerEvent, cx| {
                if let ColorPickerEvent::Change(Some(color)) = event {
                    theme::CustomerUiColor::set_selected_color(*color, cx);
                }
            },
        )
        .detach();
        cx.subscribe(&wallpaper_opacity, |_, _, event: &SliderEvent, cx| {
            if let SliderEvent::Change(value) = event {
                crate::gui::component::theme::CustomerUiColor::set_wallpaper_opacity(
                    value.start() / 100.,
                    cx,
                );
            }
        })
        .detach();

        Self {
            proxy_editor: cx.new(|cx| network_config::NetworkConfigEditor::new(true, window, cx)),
            tunnel_editor: cx.new(|cx| network_config::NetworkConfigEditor::new(false, window, cx)),
            security_panel: cx.new(|cx| security::SecuritySettingsPanel::new(window, cx)),
            lan_sync_panel: cx.new(|cx| lan_sync::LanSyncSettingsPanel::new(window, cx)),
            services_panel: cx.new(|cx| ServicesOperationWindow::new(window, cx)),
            color_picker,
            font_color_picker,
            background_color_picker,
            hover_color_picker,
            selected_color_picker,
            wallpaper_opacity,
            wallpaper_error: None,
            active_section: SettingsSection::Proxy,
        }
    }

    fn select_section(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        self.active_section = section;
        match section {
            SettingsSection::Service(service_section) => {
                self.services_panel.update(cx, |panel, cx| {
                    panel.set_section(service_section, cx);
                });
            }
            SettingsSection::Security => {
                self.security_panel.update(cx, |panel, cx| {
                    panel.refresh_status(cx);
                });
            }
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn sync_color_pickers(&self, window: &mut Window, cx: &mut Context<Self>) {
        let colors = cx.theme().colors;
        Self::sync_picker(
            &self.font_color_picker,
            theme::CustomerUiColor::font_color(cx).unwrap_or(colors.foreground),
            window,
            cx,
        );
        Self::sync_picker(
            &self.background_color_picker,
            theme::CustomerUiColor::background_color(cx).unwrap_or(colors.background),
            window,
            cx,
        );
        Self::sync_picker(
            &self.hover_color_picker,
            theme::CustomerUiColor::hover_color(cx).unwrap_or(colors.list_hover),
            window,
            cx,
        );
        Self::sync_picker(
            &self.selected_color_picker,
            theme::CustomerUiColor::selected_color(cx).unwrap_or(colors.list_active),
            window,
            cx,
        );
    }

    fn sync_picker(
        picker: &Entity<ColorPickerState>,
        color: Hsla,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if picker.read(cx).value() != Some(color) {
            picker.update(cx, |picker, cx| picker.set_value(color, window, cx));
        }
    }
}

impl Render for SettingsOperationWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_color_pickers(window, cx);
        self.render_view(window, cx)
    }
}
