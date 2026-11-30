use crate::domain::window::MainWindowSettings;

pub(super) fn normalize(settings: MainWindowSettings) -> MainWindowSettings {
    settings.normalized()
}
