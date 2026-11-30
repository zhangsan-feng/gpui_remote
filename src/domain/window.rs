use serde::{Deserialize, Serialize};

pub const DEFAULT_MAIN_WINDOW_WIDTH: f32 = 1500.0;
pub const DEFAULT_MAIN_WINDOW_HEIGHT: f32 = 900.0;
pub const MIN_MAIN_WINDOW_WIDTH: f32 = 1200.0;
pub const MIN_MAIN_WINDOW_HEIGHT: f32 = 700.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct MainWindowSettings {
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) maximized: bool,
}

impl Default for MainWindowSettings {
    fn default() -> Self {
        Self {
            width: DEFAULT_MAIN_WINDOW_WIDTH,
            height: DEFAULT_MAIN_WINDOW_HEIGHT,
            maximized: false,
        }
    }
}

impl MainWindowSettings {
    pub(crate) fn normalized(self) -> Self {
        let width = if self.width.is_finite() && self.width > 0.0 {
            self.width.max(MIN_MAIN_WINDOW_WIDTH)
        } else {
            DEFAULT_MAIN_WINDOW_WIDTH
        };
        let height = if self.height.is_finite() && self.height > 0.0 {
            self.height.max(MIN_MAIN_WINDOW_HEIGHT)
        } else {
            DEFAULT_MAIN_WINDOW_HEIGHT
        };
        Self {
            width,
            height,
            maximized: self.maximized,
        }
    }
}
