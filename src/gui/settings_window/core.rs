use gpui_kit::*;

use super::SettingsOperationWindow;
use crate::{
    application::{APPLICATION, run_application},
    domain::window::SettingsWindowSize,
    gui::component::window::window_center_options,
};

pub(super) fn window_options(window: &mut Window, cx: &App) -> WindowOptions {
    let saved = APPLICATION.window.settings_window_size();
    let min_size = size(
        px(SettingsWindowSize::MIN_WIDTH),
        px(SettingsWindowSize::MIN_HEIGHT),
    );
    let mut opening_size = size(px(saved.width), px(saved.height));
    let display = window.display(cx);
    if let Some(display) = &display {
        let available = display.visible_bounds().size;
        opening_size.width = opening_size.width.min(available.width).max(min_size.width);
        opening_size.height = opening_size
            .height
            .min(available.height)
            .max(min_size.height);
    }
    let mut options = window_center_options(window, opening_size, min_size);
    if let (Some(display), Some(WindowBounds::Windowed(bounds))) =
        (display, &mut options.window_bounds)
    {
        let available = display.visible_bounds();
        bounds.origin.x = bounds
            .origin
            .x
            .min(available.right() - opening_size.width)
            .max(available.left());
        bounds.origin.y = bounds
            .origin
            .y
            .min(available.bottom() - opening_size.height)
            .max(available.top());
        options.display_id = Some(display.id());
    }
    options
}

pub(super) fn window_size(window: &Window) -> Option<SettingsWindowSize> {
    let WindowBounds::Windowed(bounds) = window.window_bounds() else {
        return None;
    };
    Some(SettingsWindowSize {
        width: bounds.size.width.as_f32(),
        height: bounds.size.height.as_f32(),
    })
}

pub(super) fn close_window(window: &mut Window, cx: &mut App) {
    cx.spawn(async |_| {
        if let Err(error) = run_application(APPLICATION.window.save_settings_window_size()).await {
            log::warn!("保存设置与服务窗口尺寸失败: {error}");
        }
    })
    .detach();
    window.remove_window();
}

impl SettingsOperationWindow {
    pub(super) fn reset_font_color(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::gui::component::theme::CustomerUiColor::clear_font_color(cx);
        self.sync_color_pickers(window, cx);
        cx.notify();
    }

    pub(super) fn reset_background_color(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::gui::component::theme::CustomerUiColor::clear_background_color(cx);
        self.sync_color_pickers(window, cx);
        cx.notify();
    }

    pub(super) fn reset_hover_color(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::gui::component::theme::CustomerUiColor::clear_hover_color(cx);
        self.sync_color_pickers(window, cx);
        cx.notify();
    }

    pub(super) fn reset_selected_color(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::gui::component::theme::CustomerUiColor::clear_selected_color(cx);
        self.sync_color_pickers(window, cx);
        cx.notify();
    }

    pub(super) fn choose_wallpaper(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.wallpaper_error = None;
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择背景图片".into()),
        });
        let this = cx.weak_entity();
        let application = crate::application::APPLICATION.clone();
        window
            .spawn(cx, async move |cx| {
                let paths = match receiver.await {
                    Ok(Ok(Some(paths))) => paths,
                    _ => return Ok::<(), anyhow::Error>(()),
                };
                let Some(path) = paths.into_iter().next() else {
                    return Ok(());
                };
                let result = crate::application::run_application(async move {
                    application.theme.copy_wallpaper(path).await
                })
                .await;
                cx.update(|_, cx| {
                    let wallpaper_error = match result {
                        Ok(path) => {
                            crate::gui::component::theme::CustomerUiColor::set_wallpaper_path(
                                path, cx,
                            );
                            None
                        }
                        Err(error) => Some(error),
                    };
                    let _ = this.update(cx, |this, cx| {
                        this.wallpaper_error = wallpaper_error;
                        cx.notify();
                    });
                })?;
                Ok(())
            })
            .detach();
    }

    pub(super) fn clear_wallpaper(
        &mut self,
        _: &ClickEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.wallpaper_error = None;
        crate::gui::component::theme::CustomerUiColor::clear_wallpaper(cx);
        cx.notify();
    }
}
