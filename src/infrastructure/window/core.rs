use crate::domain::window::MainWindowSettings;

fn settings_path() -> std::path::PathBuf {
    crate::infrastructure::paths::get().data.join("window.json")
}

pub(crate) async fn load() -> Result<MainWindowSettings, String> {
    match tokio::fs::read(settings_path()).await {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|error| format!("解析窗口设置失败: {error}")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(MainWindowSettings::default())
        }
        Err(error) => Err(format!("读取窗口设置失败: {error}")),
    }
}

pub(crate) async fn save(settings: MainWindowSettings) -> Result<(), String> {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|error| format!("创建窗口设置目录失败: {error}"))?;
    }
    let bytes = serde_json::to_vec_pretty(&settings)
        .map_err(|error| format!("序列化窗口设置失败: {error}"))?;
    tokio::fs::write(path, bytes)
        .await
        .map_err(|error| format!("写入窗口设置失败: {error}"))
}
