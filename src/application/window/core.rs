use crate::domain::window::MainWindowSettings;
use crate::infrastructure::INFRASTRUCTURE;

use super::WindowApplication;

pub(super) fn normalize(settings: MainWindowSettings) -> MainWindowSettings {
    settings.normalized()
}

impl WindowApplication {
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
