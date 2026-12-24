mod core;
mod external;

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};

use crate::domain::window::{MainWindowSettings, SettingsWindowSize};

#[derive(Clone, Default)]
pub(crate) struct WindowApplication {
    state: Arc<Mutex<WindowSettingsState>>,
    sidebar_save: Arc<tokio::sync::Mutex<()>>,
    settings_window_save: Arc<tokio::sync::Mutex<()>>,
}

#[derive(Default)]
struct WindowSettingsState {
    settings: MainWindowSettings,
    dirty: bool,
    collapsed_session_groups: BTreeSet<String>,
    sidebar_dirty: bool,
    settings_window_size: SettingsWindowSize,
    settings_window_dirty: bool,
}

impl WindowApplication {
    pub(crate) fn new() -> Self {
        Self::default()
    }
}
