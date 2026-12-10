use crate::{domain::window::MainWindowSettings, infrastructure::INFRASTRUCTURE};

use super::{WindowApplication, core::normalize};

impl WindowApplication {
    pub(crate) async fn initialize(&self) {
        let settings = INFRASTRUCTURE
            .load_window_settings()
            .await
            .unwrap_or_else(|error| {
                log::warn!("读取窗口设置失败，使用默认设置: {error}");
                MainWindowSettings::default()
            });
        let settings = normalize(settings);
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.settings = settings;
        state.dirty = false;
    }

    pub(crate) fn settings(&self) -> MainWindowSettings {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .settings
            .clone()
    }

    pub(crate) fn record_settings(&self, mut settings: MainWindowSettings) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        settings.id = state.settings.id.clone();
        settings.updated_at = chrono::Utc::now().to_rfc3339();
        state.settings = normalize(settings);
        state.dirty = true;
    }

    pub(crate) async fn replace_settings(
        &self,
        settings: MainWindowSettings,
    ) -> Result<(), String> {
        let settings = normalize(settings);
        INFRASTRUCTURE.save_window_settings(settings.clone()).await?;
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.settings = settings;
        state.dirty = false;
        Ok(())
    }

    pub(crate) async fn shutdown(&self) {
        let pending = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if !state.dirty {
                return;
            }
            state.dirty = false;
            state.settings.clone()
        };
        if let Err(error) = INFRASTRUCTURE.save_window_settings(pending).await {
            log::error!("退出前保存窗口设置失败: {error}");
        }
    }
}
