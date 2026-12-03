#![cfg_attr(windows, windows_subsystem = "windows")]

pub(crate) mod application;
mod build_info;
mod data_context;
mod domain;
mod event_bus;
mod gui;
mod infrastructure;

use log::{error, info, warn};
use reqwest_client::ReqwestClient;
use std::{process::ExitCode, sync::Arc};

#[tokio::main]
async fn main() -> ExitCode {
    let _log_guards = tokio::task::spawn_blocking(|| {
        let paths =
            infrastructure::paths::initialize().expect("initialize application paths failed");
        let guards = infrastructure::logging::initialize(&paths.logs, "%Y-%m-%d");
        info!(
            "application_paths_initialized: root={}, data={}, logs={}, cwd={:?}",
            paths.root.display(),
            paths.data.display(),
            paths.logs.display(),
            std::env::current_dir()
        );
        guards
    })
    .await
    .expect("initialize logging task failed");
    info!("build time: {}", build_info::BUILD_TIME);

    let application = application::APPLICATION.clone();
    let _instance_lock = match application.acquire_instance_lock().await {
        Ok(Some(lock)) => lock,
        Ok(None) => {
            warn!("数据目录已被另一个 GPUI Remote 实例使用，本次启动退出");
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            error!("无法获取应用进程文件锁: {error}");
            return ExitCode::FAILURE;
        }
    };
    application
        .initialize()
        .await
        .unwrap_or_else(|error| panic!("初始化应用失败: {error}"));
    let theme_settings = application.theme.settings().await;
    let theme_updates = application.theme.settings_updates().await;
    let theme_changed = application.theme.settings_changed().await;
    let window_settings = application.window.settings();
    let shutdown_application = application.clone();

    let http_client = ReqwestClient::user_agent("gpui").unwrap();
    // Keep GPUI on the main thread without inheriting this Tokio poll's coop budget.
    // Otherwise GPUI tasks awaiting Tokio channels stop progressing once it is exhausted.
    tokio::task::block_in_place(move || {
        info!("GPUI application event loop starting: execution=block_in_place");
        let platform = gpui_kit::platform::current_platform(false);
        gpui_kit::Application::with_platform(platform.clone())
            .with_http_client(Arc::new(http_client))
            .with_assets(gui::component::assets::MergedAssets::new())
            .run(move |cx| {
                #[cfg(not(windows))]
                gui::component::clipboard::init(platform.clone(), cx);
                gui::main_window::open_main_window(
                    cx,
                    window_settings,
                    theme_settings.clone(),
                    theme_updates.clone(),
                    theme_changed.clone(),
                );
            });
    });
    info!("GPUI application event loop returned; shutdown starting");
    shutdown_application.shutdown().await;
    info!("Application shutdown complete");
    ExitCode::SUCCESS
}
