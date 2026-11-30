mod core;
mod external;

use std::sync::{Arc, Mutex};

use crate::domain::window::MainWindowSettings;

#[derive(Clone, Default)]
pub(crate) struct WindowApplication {
    state: Arc<Mutex<WindowSettingsState>>,
}

#[derive(Default)]
struct WindowSettingsState {
    settings: MainWindowSettings,
    dirty: bool,
}

impl WindowApplication {
    pub(crate) fn new() -> Self {
        Self::default()
    }
}
