mod derive;
mod external;
mod known_hosts;
mod repository;

use std::collections::BTreeMap;

use known_hosts::HostPubKey;
use russh::keys::ssh_key::PublicKey;

pub(crate) use repository::{
    session_repository::SessionStorageRepository,
    sync_snapshot::{SqliteMergeStats, SqliteSyncSnapshot},
};

pub(crate) struct Storage {
    pub(crate) session: SessionStorageRepository,
}

impl Storage {
    pub(crate) fn new() -> anyhow::Result<Self> {
        Ok(Self {
            session: SessionStorageRepository::new()?,
        })
    }
}

pub(crate) fn verify_host_key(endpoint: &str, public_key: &PublicKey) -> anyhow::Result<bool> {
    HostPubKey {}.verify_or_update(endpoint, public_key)
}

pub(crate) fn load_known_hosts() -> anyhow::Result<BTreeMap<String, String>> {
    HostPubKey {}.load_all()
}

pub(crate) fn merge_known_hosts(known_hosts: &BTreeMap<String, String>) -> anyhow::Result<usize> {
    HostPubKey {}.merge_all(known_hosts)
}
