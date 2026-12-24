use std::collections::BTreeSet;

use crate::{
    domain::window::{MainWindowSettings, SettingsWindowSize},
    infrastructure::INFRASTRUCTURE,
};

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
        let settings_window_size = INFRASTRUCTURE
            .load_settings_window_size()
            .await
            .unwrap_or_else(|error| {
                log::warn!("读取设置与服务窗口尺寸失败，使用默认尺寸: {error}");
                SettingsWindowSize::default()
            });
        let collapsed_session_groups = INFRASTRUCTURE
            .load_collapsed_session_groups()
            .await
            .unwrap_or_else(|error| {
                tracing::warn!("读取侧栏文件夹状态失败: {error}");
                BTreeSet::new()
            });
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.settings = settings;
        state.dirty = false;
        state.settings_window_size = settings_window_size.normalized().unwrap_or_default();
        state.settings_window_dirty = false;
        state.collapsed_session_groups = collapsed_session_groups;
        state.sidebar_dirty = false;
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

    pub(crate) fn collapsed_session_groups(&self) -> BTreeSet<String> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .collapsed_session_groups
            .clone()
    }

    pub(crate) fn settings_window_size(&self) -> SettingsWindowSize {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .settings_window_size
    }

    pub(crate) fn record_settings_window_size(&self, size: SettingsWindowSize) {
        let Some(size) = size.normalized() else {
            return;
        };
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.settings_window_size != size {
            state.settings_window_size = size;
            state.settings_window_dirty = true;
        }
    }

    pub(crate) async fn save_settings_window_size(&self) -> Result<(), String> {
        self.flush_settings_window_size().await
    }

    pub(crate) fn record_collapsed_session_groups(&self, groups: &BTreeSet<String>) -> bool {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if &state.collapsed_session_groups == groups {
            return false;
        }
        state.collapsed_session_groups.clone_from(groups);
        state.sidebar_dirty = true;
        true
    }

    pub(crate) async fn save_sidebar_settings(&self) -> Result<(), String> {
        self.flush_sidebar_settings().await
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
        if let Err(error) = self.flush_settings_window_size().await {
            log::warn!("退出前保存设置与服务窗口尺寸失败: {error}");
        }
        if let Err(error) = self.flush_sidebar_settings().await {
            tracing::warn!("退出前保存侧栏文件夹状态失败: {error}");
        }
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
