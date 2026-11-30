#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum HostInfoState {
    #[default]
    Pending,
    Available(RemoteHostInfo),
    Unavailable,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct RemoteHostInfo {
    pub(crate) system: Option<String>,
    pub(crate) cpu: Option<String>,
    pub(crate) logical_cpus: Option<u32>,
    pub(crate) cpu_usage_percent: Option<f32>,
    pub(crate) cpu_sample: Option<CpuSample>,
    pub(crate) memory: Option<HostMemory>,
    pub(crate) refreshed_at: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CpuSample {
    pub(crate) total: u64,
    pub(crate) idle: u64,
}

impl CpuSample {
    pub(crate) fn usage_percent(previous: Self, current: Self) -> Option<f32> {
        let total_delta = current.total.checked_sub(previous.total)?;
        if total_delta == 0 {
            return None;
        }
        let idle_delta = current.idle.saturating_sub(previous.idle).min(total_delta);
        let busy_delta = total_delta - idle_delta;
        Some((busy_delta as f64 / total_delta as f64 * 100.0) as f32)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HostMemory {
    pub(crate) total_kib: u64,
    pub(crate) available_kib: u64,
}
