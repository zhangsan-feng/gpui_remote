use crate::domain::window::MainWindowSettings;
use crate::infrastructure::INFRASTRUCTURE;

use super::WindowApplication;

pub(super) fn normalize(settings: MainWindowSettings) -> MainWindowSettings {
    settings.normalized()
}

impl WindowApplication {
    pub(super) async fn flush_settings_window_size(&self) -> Result<(), String> {
        let _save = self.settings_window_save.lock().await;
        let size = {
            let state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if !state.settings_window_dirty {
                return Ok(());
            }
            state.settings_window_size
        };
        INFRASTRUCTURE.save_settings_window_size(size).await?;
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.settings_window_size == size {
            state.settings_window_dirty = false;
        }
        Ok(())
    }

    pub(super) async fn flush_sidebar_settings(&self) -> Result<(), String> {
        // Read the current state after acquiring the write lock so delayed GUI tasks cannot
        // overwrite newer clicks with an older snapshot.
        let _save = self.sidebar_save.lock().await;
        let groups = {
            let state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if !state.sidebar_dirty {
                return Ok(());
            }
            state.collapsed_session_groups.clone()
        };
        INFRASTRUCTURE.save_collapsed_session_groups(&groups).await?;
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.collapsed_session_groups == groups {
            state.sidebar_dirty = false;
        }
        Ok(())
    }
}
