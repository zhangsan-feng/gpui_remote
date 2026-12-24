use std::{collections::BTreeSet, io::Write, path::PathBuf};

use crate::domain::window::{MainWindowSettings, SettingsWindowSize};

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

fn sidebar_settings_path() -> PathBuf {
    crate::infrastructure::paths::get()
        .data
        .join("session_sidebar.json")
}

fn settings_window_size_path() -> PathBuf {
    crate::infrastructure::paths::get()
        .data
        .join("settings_window.json")
}

pub(super) async fn load_settings_window_size() -> Result<SettingsWindowSize, String> {
    match tokio::fs::read(settings_window_size_path()).await {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|error| format!("解析设置与服务窗口尺寸失败: {error}")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(SettingsWindowSize::default())
        }
        Err(error) => Err(format!("读取设置与服务窗口尺寸失败: {error}")),
    }
}

pub(super) async fn save_settings_window_size(size: SettingsWindowSize) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(&size)
        .map_err(|error| format!("序列化设置与服务窗口尺寸失败: {error}"))?;
    write_local_settings(settings_window_size_path(), bytes)
        .await
        .map_err(|error| format!("保存设置与服务窗口尺寸失败: {error}"))
}

pub(super) async fn load_collapsed_session_groups() -> Result<BTreeSet<String>, String> {
    match tokio::fs::read(sidebar_settings_path()).await {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|error| format!("解析侧栏文件夹状态失败: {error}")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(error) => Err(format!("读取侧栏文件夹状态失败: {error}")),
    }
}

pub(super) async fn save_collapsed_session_groups(groups: &BTreeSet<String>) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(groups)
        .map_err(|error| format!("序列化侧栏文件夹状态失败: {error}"))?;
    write_local_settings(sidebar_settings_path(), bytes)
        .await
        .map_err(|error| format!("写入侧栏文件夹状态失败: {error}"))
}

async fn write_local_settings(path: PathBuf, bytes: Vec<u8>) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let directory = &crate::infrastructure::paths::get().data;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist(path).map_err(|error| error.error)?;
        Ok::<(), std::io::Error>(())
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}
