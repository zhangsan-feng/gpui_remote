mod core;
mod external;

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};

use crate::domain::window::MainWindowSettings;

#[derive(Clone, Default)]
pub(crate) struct WindowApplication {
    state: Arc<Mutex<WindowSettingsState>>,
    sidebar_save: Arc<tokio::sync::Mutex<()>>,
}

#[derive(Default)]
struct WindowSettingsState {
    settings: MainWindowSettings,
    dirty: bool,
    collapsed_session_groups: BTreeSet<String>,
    sidebar_dirty: bool,
}

impl WindowApplication {
    pub(crate) fn new() -> Self {
        Self::default()
    }
}
