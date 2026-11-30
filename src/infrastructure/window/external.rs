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
}
