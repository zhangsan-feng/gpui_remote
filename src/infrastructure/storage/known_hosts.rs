use std::{collections::BTreeMap, fs};

use anyhow::{Context as _, Result};
use russh::keys::ssh_key::{HashAlg, PublicKey};

pub struct HostPubKey {}

impl HostPubKey {
    pub fn verify_or_update(&self, endpoint: &str, public_key: &PublicKey) -> Result<bool> {
        let path = crate::infrastructure::paths::get()
            .data
            .join("known_hosts.json");
        let mut known_hosts = if path.exists() {
            serde_json::from_slice::<BTreeMap<String, String>>(
                &fs::read(&path).context("读取 known_hosts 失败")?,
            )
            .context("解析 known_hosts 失败")?
        } else {
            BTreeMap::new()
        };
        let fingerprint = public_key.fingerprint(HashAlg::Sha256).to_string();
        if let Some(expected) = known_hosts.get(endpoint)
            && expected == &fingerprint
        {
            return Ok(true);
        }
        if let Some(expected) = known_hosts.get(endpoint) {
            log::warn!(
                "SSH host key changed for {endpoint}; updating known host fingerprint from {expected} to {fingerprint}"
            );
        }

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).context("创建 known_hosts 目录失败")?;
        }
        known_hosts.insert(endpoint.to_owned(), fingerprint);
        fs::write(
            &path,
            serde_json::to_vec_pretty(&known_hosts).context("序列化 known_hosts 失败")?,
        )
        .context("保存 known_hosts 失败")?;
        Ok(true)
    }

    pub fn load_all(&self) -> Result<BTreeMap<String, String>> {
        let path = crate::infrastructure::paths::get()
            .data
            .join("known_hosts.json");
        if !path.exists() {
            return Ok(BTreeMap::new());
        }
        serde_json::from_slice::<BTreeMap<String, String>>(
            &fs::read(&path).context("读取 known_hosts 失败")?,
        )
        .context("解析 known_hosts 失败")
    }

    pub fn merge_all(&self, incoming: &BTreeMap<String, String>) -> Result<usize> {
        let path = crate::infrastructure::paths::get()
            .data
            .join("known_hosts.json");
        let mut known_hosts = self.load_all()?;
        let mut added = 0usize;
        for (endpoint, fingerprint) in incoming {
            if !known_hosts.contains_key(endpoint) {
                known_hosts.insert(endpoint.clone(), fingerprint.clone());
                added += 1;
            }
        }
        if added == 0 {
            return Ok(0);
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).context("创建 known_hosts 目录失败")?;
        }
        fs::write(
            &path,
            serde_json::to_vec_pretty(&known_hosts).context("序列化 known_hosts 失败")?,
        )
        .context("保存 known_hosts 失败")?;
        Ok(added)
    }
}
