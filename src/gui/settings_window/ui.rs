use crate::{
    domain::terminal::{MAX_TERMINAL_FONT_SIZE, MIN_TERMINAL_FONT_SIZE},
    gui::component::theme::{self, AppTheme, TerminalAppearance},
};
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerState};
use gpui_kit::component::slider::Slider;
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, IconName, Sizable,
    button::{Button, ButtonVariants},
    h_flex,
    scroll::ScrollableElement,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{SettingsOperationWindow, SettingsSection};
use crate::gui::service_window::ServicesSection;

impl SettingsOperationWindow {
    pub(super) fn render_view(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors;
        let content = match self.active_section {
            SettingsSection::Proxy => self.proxy_editor.clone().into_any_element(),
            SettingsSection::SshTunnel => self.tunnel_editor.clone().into_any_element(),
            SettingsSection::Theme => self.theme_section(cx).into_any_element(),
            SettingsSection::Wallpaper => self.wallpaper_section(cx).into_any_element(),
            SettingsSection::Terminal => self.terminal_section(cx).into_any_element(),
            SettingsSection::Security => self.security_panel.clone().into_any_element(),
            SettingsSection::LanSync => self.lan_sync_panel.clone().into_any_element(),
            SettingsSection::Service(_) => self.services_panel.clone().into_any_element(),
        };

        let content_area = if matches!(
            self.active_section,
            SettingsSection::Proxy | SettingsSection::SshTunnel
        ) {
            v_flex()
                .flex_1()
                .min_h_0()
                .p_6()
                .child(content)
                .into_any_element()
        } else {
            v_flex()
                .flex_1()
                .min_h_0()
                .overflow_y_scrollbar()
                .p_6()
                .gap_5()
                .child(content)
                .into_any_element()
        };

        v_flex()
            .size_full()
            .bg(colors.background)
            .text_color(colors.foreground)
            .child(self.window_title_bar(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(self.sidebar(cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .bg(Hsla::transparent_black())
                            .min_h_0()
                            .child(content_area),
                    ),
            )
    }

    fn window_title_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let danger = cx.theme().danger;
        h_flex()
            .id("settings-window-titlebar")
            .w_full()
            .h(px(42.))
            .flex_shrink_0()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().title_bar)
            .child(
                div()
                    .id("settings-window-titlebar-drag")
                    .h_full()
                    .flex_1()
                    .flex()
                    .items_center()
                    .px_4()
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.foreground)
                            .child("设置与服务"),
                    ),
            )
            .child(
                h_flex()
                    .h_full()
                    .border_l_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .id("settings-window-close")
                            .size(px(34.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(colors.foreground)
                            .hover(|style| style.bg(danger.opacity(0.12)).text_color(danger))
                            .on_click(cx.listener(|_, _, window, _| {
                                window.remove_window();
                            }))
                            .child("×"),
                    ),
            )
    }

    fn sidebar(&self, cx: &Context<Self>) -> impl IntoElement {
        v_flex()
            .w(px(204.))
            .flex_shrink_0()
            .min_h_0()
            .overflow_y_scrollbar()
            .p_3()
            .gap_1()
            .border_r_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().sidebar)
            .child(self.sidebar_group_label("系统设置", false, cx))
            .child(self.sidebar_item(SettingsSection::Proxy, IconName::Globe, "代理配置", cx))
            .child(self.sidebar_item(
                SettingsSection::SshTunnel,
                IconName::ArrowRight,
                "SSH 隧道配置",
                cx,
            ))
            .child(self.sidebar_item(SettingsSection::Theme, IconName::Palette, "主题", cx))
            .child(self.sidebar_item(SettingsSection::Wallpaper, IconName::File, "背景图片", cx))
            .child(self.sidebar_item(
                SettingsSection::Terminal,
                IconName::SquareTerminal,
                "SSH 终端",
                cx,
            ))
            .child(self.sidebar_item(
                SettingsSection::Security,
                IconName::Settings,
                "凭据与安全",
                cx,
            ))
            .child(self.sidebar_item(
                SettingsSection::LanSync,
                IconName::Network,
                "配置同步",
                cx,
            ))
            .child(self.sidebar_group_label("本地服务", true, cx))
            .child(self.sidebar_item(
                SettingsSection::Service(ServicesSection::Mcp),
                IconName::Network,
                "MCP 服务",
                cx,
            ))
            .child(self.sidebar_item(
                SettingsSection::Service(ServicesSection::PortTest),
                IconName::ChartPie,
                "端口测试",
                cx,
            ))
            .child(self.sidebar_item(
                SettingsSection::Service(ServicesSection::SshServer),
                IconName::SquareTerminal,
                "SSH 服务",
                cx,
            ))
            .child(self.sidebar_item(
                SettingsSection::Service(ServicesSection::PortForward),
                IconName::ArrowRight,
                "端口转发",
                cx,
            ))
            .child(self.sidebar_item(
                SettingsSection::Service(ServicesSection::HttpProxy),
                IconName::Globe,
                "HTTP 代理",
                cx,
            ))
            .child(self.sidebar_item(
                SettingsSection::Service(ServicesSection::Socks5Proxy),
                IconName::Settings2,
                "SOCKS5 代理",
                cx,
            ))
    }

    fn sidebar_group_label(
        &self,
        title: &'static str,
        with_top_divider: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        div()
            .when(with_top_divider, |this| {
                this.mt_3()
                    .pt_3()
                    .border_t_1()
                    .border_color(cx.theme().border)
            })
            .px_3()
            .pb_1()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(cx.theme().muted_foreground)
            .child(title)
    }

    fn sidebar_item(
        &self,
        section: SettingsSection,
        icon: IconName,
        label: &'static str,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let ui_colors = cx.theme().colors;
        let selected = self.active_section == section;
        h_flex()
            .id(match section {
                SettingsSection::Proxy => "settings-section-proxy",
                SettingsSection::SshTunnel => "settings-section-tunnel",
                SettingsSection::Theme => "settings-section-theme",
                SettingsSection::Wallpaper => "settings-section-wallpaper",
                SettingsSection::Terminal => "settings-section-terminal",
                SettingsSection::Security => "settings-section-security",
                SettingsSection::LanSync => "settings-section-lan-sync",
                SettingsSection::Service(ServicesSection::Mcp) => "services-section-mcp",
                SettingsSection::Service(ServicesSection::PortForward) => {
                    "services-section-port-forward"
                }
                SettingsSection::Service(ServicesSection::HttpProxy) => {
                    "services-section-http-proxy"
                }
                SettingsSection::Service(ServicesSection::PortTest) => "services-section-port-test",
                SettingsSection::Service(ServicesSection::SshServer) => {
                    "services-section-ssh-server"
                }
                SettingsSection::Service(ServicesSection::Socks5Proxy) => {
                    "services-section-socks5-proxy"
                }
            })
            .h(px(34.))
            .px_3()
            .gap_2()
            .rounded_lg()
            .when(selected, |this| {
                this.bg(ui_colors.list_active)
                    .text_color(cx.theme().primary)
            })
            .when(!selected, |this| {
                this.text_color(cx.theme().sidebar_foreground)
                    .hover(|style| style.bg(ui_colors.list_hover))
            })
            .cursor_pointer()
            .child(Icon::new(icon).small())
            .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(label))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_section(section, cx);
            }))
    }

    fn theme_section(&self, cx: &Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_5()
            .child(self.section_heading("主题", "选择默认主题或自定义配色。", cx))
            .child(
                v_flex()
                    .gap_3()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("主题模式"),
                    )
                    .child(
                        div()
                            .grid()
                            .grid_cols(2)
                            .gap_3()
                            .children(AppTheme::BUILT_IN.map(|theme| {
                                self.theme_card(theme, theme.label(), theme.description(), cx)
                            })),
                    ),
            )
            .child(self.custom_color_panel(cx))
            .child(self.color_overrides_panel(cx))
    }

    fn wallpaper_section(&self, cx: &Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_5()
            .child(self.section_heading("背景图片", "设置应用背景图片和透明度。", cx))
            .child(self.wallpaper_panel(cx))
    }

    fn terminal_section(&self, cx: &Context<Self>) -> impl IntoElement {
        let size = TerminalAppearance::font_size(cx);
        v_flex()
            .gap_5()
            .child(self.section_heading("SSH 终端", "设置终端的默认字号。", cx))
            .child(
                h_flex()
                    .justify_between()
                    .gap_4()
                    .p_4()
                    .rounded_xl()
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().group_box)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("字号"),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("terminal-font-decrease")
                                    .outline()
                                    .small()
                                    .label("缩小")
                                    .disabled(size == MIN_TERMINAL_FONT_SIZE)
                                    .on_click(|_, _, cx| {
                                        TerminalAppearance::set_font_size(
                                            TerminalAppearance::font_size(cx).saturating_sub(1),
                                            cx,
                                        );
                                    }),
                            )
                            .child(
                                div()
                                    .w(px(52.))
                                    .text_sm()
                                    .text_center()
                                    .child(format!("{size} px")),
                            )
                            .child(
                                Button::new("terminal-font-increase")
                                    .outline()
                                    .small()
                                    .label("放大")
                                    .disabled(size == MAX_TERMINAL_FONT_SIZE)
                                    .on_click(|_, _, cx| {
                                        TerminalAppearance::set_font_size(
                                            TerminalAppearance::font_size(cx).saturating_add(1),
                                            cx,
                                        );
                                    }),
                            ),
                    ),
            )
    }

    pub(super) fn section_heading(
        &self,
        title: &'static str,
        description: &'static str,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        v_flex()
            .gap_1()
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(description),
            )
    }

    fn custom_color_panel(&self, cx: &Context<Self>) -> impl IntoElement {
        let colors = cx.theme();
        let selected = theme::CustomerTheme::active(cx) == AppTheme::Custom;
        let featured_colors = AppTheme::BUILT_IN
            .map(|theme| theme::CustomerTheme::preview(theme).primary)
            .to_vec();

        h_flex()
            .p_4()
            .gap_4()
            .justify_between()
            .rounded_xl()
            .border_1()
            .border_color(if selected {
                colors.primary
            } else {
                cx.theme().border
            })
            .bg(cx.theme().group_box)
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Icon::new(IconName::Palette).small())
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("自定义配色"),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child("选择主色来调整主题配色。"),
                    ),
            )
            .child(
                ColorPicker::new(&self.color_picker)
                    .label("主色")
                    .featured_colors(featured_colors),
            )
    }

    fn color_overrides_panel(&self, cx: &Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_3()
            .p_4()
            .rounded_xl()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box)
            .child(self.color_override_row(
                "字体颜色",
                "应用内文字的主要颜色",
                &self.font_color_picker,
                theme::CustomerUiColor::font_color(cx).is_some(),
                "reset-font-color",
                Self::reset_font_color,
                cx,
            ))
            .child(self.color_override_row(
                "背景颜色",
                "应用主题的基础背景色",
                &self.background_color_picker,
                theme::CustomerUiColor::background_color(cx).is_some(),
                "reset-background-color",
                Self::reset_background_color,
                cx,
            ))
            .child(self.color_override_row(
                "悬浮颜色",
                "鼠标悬浮在列表项上的背景色",
                &self.hover_color_picker,
                theme::CustomerUiColor::hover_color(cx).is_some(),
                "reset-hover-color",
                Self::reset_hover_color,
                cx,
            ))
            .child(self.color_override_row(
                "选中颜色",
                "列表项和文本选中的背景色",
                &self.selected_color_picker,
                theme::CustomerUiColor::selected_color(cx).is_some(),
                "reset-selected-color",
                Self::reset_selected_color,
                cx,
            ))
    }

    fn color_override_row(
        &self,
        title: &'static str,
        description: &'static str,
        picker: &Entity<ColorPickerState>,
        has_override: bool,
        reset_id: &'static str,
        reset: fn(&mut Self, &ClickEvent, &mut Window, &mut Context<Self>),
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme();
        h_flex()
            .items_center()
            .justify_between()
            .gap_4()
            .py_2()
            .child(
                v_flex()
                    .flex_1()
                    .gap_1()
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(title))
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(description),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(ColorPicker::new(picker).small())
                    .when(has_override, |this| {
                        this.child(
                            Button::new(reset_id)
                                .ghost()
                                .small()
                                .label("跟随主题")
                                .on_click(cx.listener(reset)),
                        )
                    }),
            )
    }

    fn theme_card(
        &self,
        selected_theme: AppTheme,
        title: &'static str,
        description: &'static str,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let component_colors = cx.theme();
        let ui_colors = cx.theme().colors;
        let preview = theme::CustomerTheme::preview(selected_theme);
        let selected = theme::CustomerTheme::active(cx) == selected_theme;

        v_flex()
            .id(format!("theme-{selected_theme:?}"))
            .h(px(150.))
            .p_3()
            .gap_2()
            .rounded_xl()
            .border_1()
            .border_color(if selected {
                component_colors.primary
            } else {
                cx.theme().border
            })
            .bg(cx.theme().group_box)
            .hover(|style| style.bg(ui_colors.list_hover))
            .cursor_pointer()
            .child(
                h_flex()
                    .w_full()
                    .h(px(48.))
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(preview.background)
                    .child(
                        v_flex()
                            .w(px(52.))
                            .h_full()
                            .p_2()
                            .gap_1()
                            .bg(preview.list_hover)
                            .child(
                                div()
                                    .h(px(4.))
                                    .rounded_full()
                                    .bg(component_colors.muted_foreground.opacity(0.3)),
                            )
                            .child(
                                div()
                                    .h(px(4.))
                                    .w(px(24.))
                                    .rounded_full()
                                    .bg(preview.primary.opacity(0.28)),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .h_full()
                            .p_2()
                            .gap_1()
                            .child(
                                div()
                                    .h(px(5.))
                                    .w(px(48.))
                                    .rounded_full()
                                    .bg(component_colors.muted_foreground.opacity(0.25)),
                            )
                            .child(
                                h_flex()
                                    .flex_1()
                                    .items_end()
                                    .child(
                                        div()
                                            .h(px(15.))
                                            .w(px(58.))
                                            .rounded_sm()
                                            .bg(preview.list_hover),
                                    )
                                    .child(
                                        div()
                                            .h(px(12.))
                                            .w(px(34.))
                                            .rounded_sm()
                                            .bg(preview.primary),
                                    ),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .when(selected, |this| {
                                this.child(
                                    h_flex()
                                        .gap_1()
                                        .items_center()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(component_colors.primary)
                                        .child(Icon::new(IconName::Check).xsmall())
                                        .child("当前主题"),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(component_colors.muted_foreground)
                            .child(description),
                    ),
            )
            .on_click(move |_, _, cx| theme::CustomerTheme::select(selected_theme, cx))
    }

    fn wallpaper_panel(&self, cx: &Context<Self>) -> impl IntoElement {
        let colors = cx.theme();
        let wallpaper = theme::CustomerUiColor::wallpaper(cx);
        let wallpaper_name = wallpaper
            .as_ref()
            .and_then(|(path, _)| path.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or("未选择图片")
            .to_owned();

        v_flex()
            .p_4()
            .gap_3()
            .rounded_xl()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box)
            .child(
                h_flex()
                    .gap_3()
                    .justify_between()
                    .child(
                        v_flex()
                            .gap_1()
                            .min_w_0()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(Icon::new(IconName::File).small())
                                    .child(
                                        div()
                                            .min_w_0()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(wallpaper_name)
                                            .truncate(),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child("PNG、JPG、JPEG 或 WebP，按 Cover 等比覆盖"),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("choose-wallpaper")
                                    .outline()
                                    .small()
                                    .label(if wallpaper.is_some() {
                                        "更换图片"
                                    } else {
                                        "选择图片"
                                    })
                                    .on_click(cx.listener(Self::choose_wallpaper)),
                            )
                            .when(wallpaper.is_some(), |this| {
                                this.child(
                                    Button::new("clear-wallpaper")
                                        .ghost()
                                        .small()
                                        .label("清除")
                                        .on_click(cx.listener(Self::clear_wallpaper)),
                                )
                            }),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(
                        h_flex()
                            .justify_between()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child("图片透明度")
                            .child(format!(
                                "{:.0}%",
                                theme::CustomerUiColor::wallpaper_opacity(cx) * 100.
                            )),
                    )
                    .child(Slider::new(&self.wallpaper_opacity).horizontal().w_full()),
            )
            .when_some(self.wallpaper_error.clone(), |this, error| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(colors.danger_foreground)
                        .child(error),
                )
            })
    }
}
