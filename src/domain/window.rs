use serde::{Deserialize, Serialize};

pub const DEFAULT_MAIN_WINDOW_WIDTH: f32 = 1500.0;
pub const DEFAULT_MAIN_WINDOW_HEIGHT: f32 = 900.0;
pub const MIN_MAIN_WINDOW_WIDTH: f32 = 1200.0;
pub const MIN_MAIN_WINDOW_HEIGHT: f32 = 700.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct MainWindowSettings {
    pub(crate) id: String,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) maximized: bool,
    pub(crate) updated_at: String,
}

impl Default for MainWindowSettings {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            width: DEFAULT_MAIN_WINDOW_WIDTH,
            height: DEFAULT_MAIN_WINDOW_HEIGHT,
            maximized: false,
            updated_at: String::new(),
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
        let id = if uuid::Uuid::parse_str(self.id.trim()).is_ok() {
            self.id
        } else {
            uuid::Uuid::new_v4().to_string()
        };
        Self {
            id,
            width,
            height,
            maximized: self.maximized,
            updated_at: self.updated_at,
        }
    }
}
