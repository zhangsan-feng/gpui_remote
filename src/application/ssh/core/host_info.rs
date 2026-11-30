use std::{convert::Infallible, time::Duration};

use chrono::Local;

use crate::{
    application::ports::SshShell,
    data_context::DATA_CONTEXT,
    domain::host_info::{CpuSample, HostInfoState},
};

const REFRESH_INTERVAL: Duration = Duration::from_secs(10);
const INITIAL_CPU_USAGE_INTERVAL: Duration = Duration::from_secs(1);
const RETRY_INTERVAL: Duration = Duration::from_secs(30);

pub(super) async fn monitor_host_info(workspace_id: &str, shell: &dyn SshShell) -> Infallible {
    let mut next_probe = tokio::time::Instant::now();
    let mut selected_before = false;
    let mut previous_cpu_sample: Option<CpuSample> = None;
    loop {
        let selected = DATA_CONTEXT.is_selected_workspace(workspace_id);
        if selected && (!selected_before || next_probe <= tokio::time::Instant::now()) {
            let (info, delay) = match shell.host_info().await {
                Ok(mut info) => {
                    let had_previous_sample = previous_cpu_sample.is_some();
                    let current_sample = info.cpu_sample;
                    info.cpu_usage_percent = previous_cpu_sample
                        .zip(current_sample)
                        .and_then(|(prev, curr)| CpuSample::usage_percent(prev, curr));
                    if let Some(sample) = current_sample {
                        previous_cpu_sample = Some(sample);
                    }
                    info.refreshed_at = Some(Local::now().format("%H:%M:%S").to_string());
                    let delay = if !had_previous_sample && current_sample.is_some() {
                        INITIAL_CPU_USAGE_INTERVAL
                    } else {
                        REFRESH_INTERVAL
                    };
                    (HostInfoState::Available(info), delay)
                }
                Err(error) => {
                    log::debug!(
                        "SSH host info collection failed: workspace_id={workspace_id}, error={error:#}"
                    );
                    (HostInfoState::Unavailable, RETRY_INTERVAL)
                }
            };
            DATA_CONTEXT.publish_host_info(workspace_id, info);
            next_probe = tokio::time::Instant::now() + delay;
        }
        selected_before = selected;
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}
