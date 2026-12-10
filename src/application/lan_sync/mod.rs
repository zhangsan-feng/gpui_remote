mod core;
mod external;

use std::sync::Arc;
use tokio::{sync::Mutex, task::JoinHandle};

#[derive(Clone, Default)]
pub(crate) struct LanSyncApplication {
    subscription: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl LanSyncApplication {
    pub(crate) fn new() -> Self {
        Self::default()
    }
}
