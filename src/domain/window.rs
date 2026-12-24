use serde::{Deserialize, Serialize};

pub const DEFAULT_MAIN_WINDOW_WIDTH: f32 = 1500.0;
pub const DEFAULT_MAIN_WINDOW_HEIGHT: f32 = 900.0;
pub const MIN_MAIN_WINDOW_WIDTH: f32 = 1200.0;
pub const MIN_MAIN_WINDOW_HEIGHT: f32 = 700.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct SettingsWindowSize {
    pub(crate) width: f32,
    pub(crate) height: f32,
}

impl Default for SettingsWindowSize {
    fn default() -> Self {
        Self {
            width: 980.0,
            height: 680.0,
        }
    }
}

impl SettingsWindowSize {
    pub(crate) const MIN_WIDTH: f32 = 800.0;
    pub(crate) const MIN_HEIGHT: f32 = 600.0;

    pub(crate) fn normalized(self) -> Option<Self> {
        let valid = self.width.is_finite()
            && self.height.is_finite()
            && self.width > 0.0
            && self.height > 0.0;
        valid.then(|| Self {
            width: self.width.round().max(Self::MIN_WIDTH),
            height: self.height.round().max(Self::MIN_HEIGHT),
        })
    }
}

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
