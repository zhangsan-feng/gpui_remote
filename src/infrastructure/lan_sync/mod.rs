mod client;
mod core;
mod external;
mod server;

use std::sync::{Arc, atomic::AtomicU64};

use tokio::{
    sync::{Mutex, oneshot, watch},
    task::JoinHandle,
};

use crate::domain::lan_sync::{LanPeerInfo, LanSyncSettings, LanSyncStatus};

struct RunningServer {
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

struct RuntimeState {
    settings: LanSyncSettings,
    running: Option<RunningServer>,
    discovery_task: Option<JoinHandle<()>>,
    peers: Vec<LanPeerInfo>,
    last_sync_at: Option<String>,
    last_sync_summary: Option<String>,
}

pub(crate) struct LanSyncController {
    operation: Arc<Mutex<()>>,
    state: Arc<Mutex<RuntimeState>>,
    generation: Arc<AtomicU64>,
    status: watch::Sender<LanSyncStatus>,
}

impl LanSyncController {
    pub(crate) fn new() -> Self {
        let (status, _) = watch::channel(LanSyncStatus::default());
        Self {
            operation: Arc::new(Mutex::new(())),
            state: Arc::new(Mutex::new(RuntimeState {
                settings: LanSyncSettings::default(),
                running: None,
                discovery_task: None,
                peers: Vec::new(),
                last_sync_at: None,
                last_sync_summary: None,
            })),
            generation: Arc::new(AtomicU64::new(0)),
            status,
        }
    }
}
