use std::collections::BTreeSet;

use crate::{
    application::ports::WindowSettingsFuture, domain::window::MainWindowSettings,
    infrastructure::InfrastructureContext,
};

impl InfrastructureContext {
    pub(crate) fn load_window_settings(&self) -> WindowSettingsFuture<MainWindowSettings> {
        Box::pin(super::load())
    }

    pub(crate) fn save_window_settings(
        &self,
        settings: MainWindowSettings,
    ) -> WindowSettingsFuture<()> {
        Box::pin(super::save(settings))
    }

    pub(crate) async fn load_collapsed_session_groups(&self) -> Result<BTreeSet<String>, String> {
        super::core::load_collapsed_session_groups().await
    }

    pub(crate) async fn save_collapsed_session_groups(
        &self,
        groups: &BTreeSet<String>,
    ) -> Result<(), String> {
        super::core::save_collapsed_session_groups(groups).await
    }
}
