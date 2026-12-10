use std::{cell::RefCell, rc::Rc};

use gpui_kit::*;

use crate::{application::APPLICATION, domain::window::MainWindowSettings};

#[derive(Clone, Debug, PartialEq)]
struct WindowSnapshot {
    native_bounds: Bounds<Pixels>,
    viewport: Size<Pixels>,
    layout: Bounds<Pixels>,
    scale: f32,
    maximized: bool,
}

#[derive(Default)]
pub(super) struct WindowDiagnostics {
    last_paint: Rc<RefCell<Option<WindowSnapshot>>>,
}

pub(super) fn log_window_bounds(window: &Window) {
    log::debug!(
        "main_window_bounds_changed: native_bounds={:?}, viewport={:?}, scale={}, maximized={}",
        window.bounds(),
        window.viewport_size(),
        window.scale_factor(),
        window.is_maximized(),
    );
}

pub(super) fn capture_window_settings(window: &Window) -> Option<MainWindowSettings> {
    let (bounds, maximized) = match window.window_bounds() {
        WindowBounds::Windowed(bounds) => (bounds, false),
        WindowBounds::Maximized(bounds) => (bounds, true),
        WindowBounds::Fullscreen(bounds) => (bounds, false),
    };
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return None;
    }
    Some(
        MainWindowSettings {
            width: width.round(),
            height: height.round(),
            maximized,
            ..MainWindowSettings::default()
        }
        .normalized(),
    )
}

pub(super) fn record_window_settings(window: &Window) {
    if let Some(settings) = capture_window_settings(window) {
        log::debug!(
            "main_window_settings_recorded: width={}, height={}, maximized={}",
            settings.width,
            settings.height,
            settings.maximized,
        );
        APPLICATION.window.record_settings(settings);
    }
}

#[cfg(windows)]
pub(super) fn on_window_visibility(
    visibility: WindowVisibility,
    window: &mut Window,
    cx: &mut App,
) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::{HWND, LPARAM, RECT, WPARAM},
        UI::WindowsAndMessaging::{
            GetClientRect, IsIconic, IsZoomed, SIZE_MAXIMIZED, SIZE_RESTORED, SendMessageW, WM_SIZE,
        },
    };

    if !visibility.is_visible() {
        return;
    }

    // GPUI 0.3.12 updates layout on the first WM_SIZE after restore but skips
    // resizing the swap chain. Dispatch again once GPUI has finished the update.
    window
        .spawn(cx, async move |cx| {
            let Ok(Some(hwnd)) = cx.update(|window, _| {
                let handle = window.window_handle().ok()?;
                match handle.as_raw() {
                    RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as _)),
                    _ => None,
                }
            }) else {
                return;
            };

            // This task runs on the window thread with no GPUI borrow or await
            // between acquiring the handle and dispatching the native message.
            if unsafe { IsIconic(hwnd) }.as_bool() {
                return;
            }
            let mut client = RECT::default();
            if let Err(error) = unsafe { GetClientRect(hwnd, &mut client) } {
                log::debug!("main_window_restore_client_rect_failed: {error}");
                return;
            }
            let (Ok(width), Ok(height)) = (
                u16::try_from(client.right - client.left),
                u16::try_from(client.bottom - client.top),
            ) else {
                return;
            };
            if width == 0 || height == 0 {
                return;
            }
            let state = if unsafe { IsZoomed(hwnd) }.as_bool() {
                SIZE_MAXIMIZED
            } else {
                SIZE_RESTORED
            };
            let dimensions = u32::from(width) | (u32::from(height) << 16);
            log::debug!(
                "main_window_restore_renderer_size: width={width}, height={height}, state={state}"
            );
            unsafe {
                SendMessageW(
                    hwnd,
                    WM_SIZE,
                    Some(WPARAM(state as usize)),
                    Some(LPARAM(dimensions as isize)),
                );
            }
        })
        .detach();
}

impl WindowDiagnostics {
    pub(super) fn layout_probe(&self) -> impl IntoElement {
        let last_paint = self.last_paint.clone();
        // An absolute, non-interactive probe measures the root without changing its layout.
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let snapshot = WindowSnapshot {
                    native_bounds: window.bounds(),
                    viewport: window.viewport_size(),
                    layout: bounds,
                    scale: window.scale_factor(),
                    maximized: window.is_maximized(),
                };
                let mut previous = last_paint.borrow_mut();
                if previous.as_ref() == Some(&snapshot) {
                    return;
                }
                let covers_viewport =
                    bounds.origin == point(px(0.), px(0.)) && bounds.size == snapshot.viewport;
                log::debug!(
                    "main_window_paint_geometry: covers_viewport={}, {:?}",
                    covers_viewport,
                    snapshot,
                );
                *previous = Some(snapshot);
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }
}
