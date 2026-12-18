use std::collections::{HashMap, HashSet};

use anyhow::Result;
use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};

use crate::{
    domain::{
        lan_sync::{SyncedSessionGroup, SyncedSessionRow, SyncedTransferIgnore},
        network_config::NetworkConfigs,
        session::ProxyConfig,
    },
    infrastructure::security::{self, cipher},
};

use super::{
    network_config::{ensure_uuid_network_configs_table, ensure_valid_uuid, read_configs_strict},
    session_repository::{SessionStorageRepository, group_parent_would_cycle},
};

pub(crate) struct SqliteSyncSnapshot {
    pub(crate) groups: Vec<SyncedSessionGroup>,
    pub(crate) sessions: Vec<SyncedSessionRow>,
    pub(crate) ignores: Vec<SyncedTransferIgnore>,
    pub(crate) network_configs: NetworkConfigs,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SqliteMergeStats {
    pub(crate) groups_added: usize,
    pub(crate) groups_updated: usize,
    pub(crate) sessions_added: usize,
    pub(crate) sessions_updated: usize,
    pub(crate) proxies_added: usize,
    pub(crate) proxies_updated: usize,
    pub(crate) tunnels_added: usize,
    pub(crate) tunnels_updated: usize,
    pub(crate) ignores_added: usize,
}

impl SessionStorageRepository {
    pub(crate) fn migrate_plaintext_credentials(&self) -> Result<usize> {
        let vault = security::vault().map_err(anyhow::Error::msg)?;
        let mut drive = self.lock_drive();
        let transaction = drive
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure_uuid_network_configs_table(&transaction)?;
        migrate_non_uuid_ids(&transaction)?;

        if !vault.is_unlocked() {
            transaction.commit()?;
            return Ok(0);
        }

        let mut migrated = 0usize;

        let session_rows: Vec<(String, String, Option<String>)> = {
            let mut stmt =
                transaction.prepare("SELECT id, password, proxy_password FROM sessions")?;
            stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };

        for (id, password, proxy_password) in session_rows {
            let need_pw = !password.is_empty() && !cipher::is_encrypted(&password);
            let need_proxy_pw = proxy_password
                .as_deref()
                .is_some_and(|value| !value.is_empty() && !cipher::is_encrypted(value));
            if !need_pw && !need_proxy_pw {
                continue;
            }
            let enc_pw = if need_pw {
                vault.encrypt_secret(&password).map_err(anyhow::Error::msg)?
            } else {
                password
            };
            let enc_proxy_pw = match proxy_password {
                Some(value) if need_proxy_pw => Some(
                    vault.encrypt_secret(&value).map_err(anyhow::Error::msg)?,
                ),
                other => other,
            };
            transaction.execute(
                "UPDATE sessions SET password = ?2, proxy_password = ?3 WHERE id = ?1",
                params![id, enc_pw, enc_proxy_pw],
            )?;
            migrated += 1;
        }

        let proxy_rows: Vec<(String, String)> = {
            let mut stmt =
                transaction.prepare("SELECT id, value FROM network_configs WHERE kind = 'proxy'")?;
            stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (id, raw_json) in proxy_rows {
            if let Ok(mut proxy) = serde_json::from_str::<ProxyConfig>(&raw_json)
                && !proxy.password.is_empty()
                && !cipher::is_encrypted(&proxy.password)
            {
                proxy.password = vault
                    .encrypt_secret(&proxy.password)
                    .map_err(anyhow::Error::msg)?;
                transaction.execute(
                    "UPDATE network_configs SET value = ?2 WHERE id = ?1",
                    params![id, serde_json::to_string(&proxy)?],
                )?;
                migrated += 1;
            }
        }

        transaction.commit()?;
        if migrated > 0 {
            log::info!("credential_migration_completed: encrypted_records={migrated}");
        }
        Ok(migrated)
    }

    pub(crate) fn export_sqlite_snapshot(&self) -> Result<SqliteSyncSnapshot> {
        let vault = security::vault().map_err(anyhow::Error::msg)?;
        if !vault.is_unlocked() {
            anyhow::bail!("凭据库已锁定，请先在「设置 → 凭据与安全」中解锁后再执行配置同步");
        }
        let mut drive = self.lock_drive();
        let transaction = drive.connection.transaction()?;
        ensure_uuid_network_configs_table(&transaction)?;

        let groups = {
            let mut stmt = transaction.prepare(
                "SELECT id, name, parent_id, updated_at, sidebar_position FROM session_groups ORDER BY rowid ASC",
            )?;
            stmt.query_map([], |row| {
                Ok(SyncedSessionGroup {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    parent_id: row.get(2)?,
                    updated_at: row.get(3)?,
                    sidebar_position: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
        };

        let raw_sessions = {
            let mut stmt = transaction.prepare(
                "SELECT id, protocol, name, host, port, username, password,
                        private_key_path, proxy_host, proxy_port, proxy_username,
                        proxy_password, proxy_protocol, proxy_config_id, ssh_tunnel_config_id,
                        ssh_tunnel_remote_port, ssh_tunnel_forward_address, ssh_tunnel_forward_port,
                        sftp_local_path, sftp_remote_path, created_at, updated_at, group_id, sidebar_position
                 FROM sessions ORDER BY sidebar_position ASC, created_at DESC, rowid ASC",
            )?;
            stmt.query_map([], |row| {
                Ok(SyncedSessionRow {
                    id: row.get(0)?,
                    protocol: row.get(1)?,
                    name: row.get(2)?,
                    host: row.get(3)?,
                    port: row.get(4)?,
                    username: row.get(5)?,
                    password: row.get(6)?,
                    private_key_path: row.get(7)?,
                    proxy_host: row.get(8)?,
                    proxy_port: row.get(9)?,
                    proxy_username: row.get(10)?,
                    proxy_password: row.get(11)?,
                    proxy_protocol: row.get(12)?,
                    proxy_config_id: row.get(13)?,
                    ssh_tunnel_config_id: row.get(14)?,
                    ssh_tunnel_remote_port: row.get(15)?,
                    ssh_tunnel_forward_address: row.get(16)?,
                    ssh_tunnel_forward_port: row.get(17)?,
                    sftp_local_path: row.get(18)?,
                    sftp_remote_path: row.get(19)?,
                    created_at: row.get(20)?,
                    updated_at: row.get(21)?,
                    group_id: row.get(22)?,
                    sidebar_position: row.get(23)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
        };

        let mut sessions = Vec::with_capacity(raw_sessions.len());
        for mut row in raw_sessions {
            row.password = vault
                .decrypt_secret(&row.password)
                .map_err(anyhow::Error::msg)?;
            if let Some(proxy_pw) = row.proxy_password.take() {
                row.proxy_password = Some(
                    vault
                        .decrypt_secret(&proxy_pw)
                        .map_err(anyhow::Error::msg)?,
                );
            }
            sessions.push(row);
        }

        let ignores = {
            let mut stmt = transaction
                .prepare("SELECT session_id, is_upload, path FROM session_transfer_ignores")?;
            stmt.query_map([], |row| {
                Ok(SyncedTransferIgnore {
                    session_id: row.get(0)?,
                    is_upload: row.get(1)?,
                    path: row.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
        };

        let network_configs = read_configs_strict(&transaction)?;
        transaction.commit()?;
        Ok(SqliteSyncSnapshot {
            groups,
            sessions,
            ignores,
            network_configs,
        })
    }

    /// Incrementally merge incoming SQLite snapshot by UUID without deleting or blindly
    /// overwriting existing local records.
    pub(crate) fn merge_sqlite_snapshot(
        &self,
        snapshot: SqliteSyncSnapshot,
    ) -> Result<SqliteMergeStats> {
        let vault = security::vault().map_err(anyhow::Error::msg)?;
        if !vault.is_unlocked() {
            anyhow::bail!("凭据库已锁定，请先在「设置 → 凭据与安全」中解锁后再应用同步配置");
        }
        let mut drive = self.lock_drive();
        let transaction = drive
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure_uuid_network_configs_table(&transaction)?;

        let mut stats = SqliteMergeStats::default();
        let now = Utc::now().to_rfc3339();

        // 1. Incrementally merge network_configs (proxies & tunnels) by UUID.
        let mut proxy_id_remap = HashMap::<String, String>::new();
        let mut tunnel_id_remap = HashMap::<String, String>::new();
        let local_network = read_configs_strict(&transaction)?;

        for incoming in snapshot.network_configs.proxies {
            let original_id = incoming.id.clone();
            let target_id = ensure_valid_uuid(&incoming.id);
            if let Some(local) = local_network.proxies.iter().find(|p| p.id == target_id) {
                if is_newer(&incoming.updated_at, &local.updated_at) {
                    let mut encrypted = incoming.config.clone();
                    encrypted.password = vault
                        .encrypt_secret(&encrypted.password)
                        .map_err(anyhow::Error::msg)?;
                    transaction.execute(
                        "UPDATE network_configs SET name = ?2, value = ?3, updated_at = ?4 WHERE id = ?1",
                        params![
                            target_id,
                            incoming.name,
                            serde_json::to_string(&encrypted)?,
                            incoming.updated_at,
                        ],
                    )?;
                    stats.proxies_updated += 1;
                }
                proxy_id_remap.insert(original_id, local.id.clone());
            } else if let Some(same_name) =
                local_network.proxies.iter().find(|p| p.name == incoming.name)
            {
                // Preserve local proxy config untouched; remap incoming session references to it.
                proxy_id_remap.insert(original_id, same_name.id.clone());
            } else {
                let mut encrypted = incoming.config.clone();
                encrypted.password = vault
                    .encrypt_secret(&encrypted.password)
                    .map_err(anyhow::Error::msg)?;
                let updated_at = if incoming.updated_at.is_empty() {
                    now.clone()
                } else {
                    incoming.updated_at.clone()
                };
                transaction.execute(
                    "INSERT INTO network_configs (id, kind, name, value, updated_at)
                     VALUES (?1, 'proxy', ?2, ?3, ?4)",
                    params![
                        target_id,
                        incoming.name,
                        serde_json::to_string(&encrypted)?,
                        updated_at,
                    ],
                )?;
                proxy_id_remap.insert(original_id, target_id);
                stats.proxies_added += 1;
            }
        }

        for incoming in snapshot.network_configs.tunnels {
            let original_id = incoming.id.clone();
            let target_id = ensure_valid_uuid(&incoming.id);
            if let Some(local) = local_network.tunnels.iter().find(|t| t.id == target_id) {
                if is_newer(&incoming.updated_at, &local.updated_at) {
                    transaction.execute(
                        "UPDATE network_configs SET name = ?2, value = ?3, updated_at = ?4 WHERE id = ?1",
                        params![
                            target_id,
                            incoming.name,
                            serde_json::to_string(&incoming.config)?,
                            incoming.updated_at,
                        ],
                    )?;
                    stats.tunnels_updated += 1;
                }
                tunnel_id_remap.insert(original_id, local.id.clone());
            } else if let Some(same_name) =
                local_network.tunnels.iter().find(|t| t.name == incoming.name)
            {
                tunnel_id_remap.insert(original_id, same_name.id.clone());
            } else {
                let updated_at = if incoming.updated_at.is_empty() {
                    now.clone()
                } else {
                    incoming.updated_at.clone()
                };
                transaction.execute(
                    "INSERT INTO network_configs (id, kind, name, value, updated_at)
                     VALUES (?1, 'tunnel', ?2, ?3, ?4)",
                    params![
                        target_id,
                        incoming.name,
                        serde_json::to_string(&incoming.config)?,
                        updated_at,
                    ],
                )?;
                tunnel_id_remap.insert(original_id, target_id);
                stats.tunnels_added += 1;
            }
        }

        // 2. Incrementally merge session_groups in topological parent-first order.
        let mut group_id_remap = HashMap::<String, String>::new();
        let ordered_groups = sort_groups_parent_first(snapshot.groups);
        for incoming in ordered_groups {
            let original_id = incoming.id.clone();
            let target_id = ensure_valid_uuid(&incoming.id);
            let mapped_parent = incoming.parent_id.as_deref().and_then(|pid| {
                let candidate = group_id_remap
                    .get(pid)
                    .cloned()
                    .unwrap_or_else(|| pid.to_owned());
                let exists: bool = transaction
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM session_groups WHERE id = ?1)",
                        [&candidate],
                        |row| row.get(0),
                    )
                    .unwrap_or(false);
                exists.then_some(candidate)
            });

            let existing_by_id: Option<(String, Option<String>, String)> = transaction
                .query_row(
                    "SELECT name, parent_id, updated_at FROM session_groups WHERE id = ?1",
                    [&target_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;

            if let Some((_local_name, _local_parent, local_updated_at)) = existing_by_id {
                if is_newer(&incoming.updated_at, &local_updated_at) {
                    let conflict: bool = transaction.query_row(
                        "SELECT EXISTS(SELECT 1 FROM session_groups
                         WHERE parent_id IS ?1 AND name = ?2 COLLATE NOCASE AND id != ?3)",
                        params![mapped_parent, incoming.name, target_id],
                        |row| row.get(0),
                    )?;
                    let would_cycle = match mapped_parent.as_deref() {
                        Some(parent) => group_parent_would_cycle(&transaction, &target_id, parent)?,
                        None => false,
                    };
                    if !conflict && !would_cycle {
                        transaction.execute(
                            "UPDATE session_groups SET name = ?2, parent_id = ?3, updated_at = ?4,
                                sidebar_position = COALESCE(?5, CASE WHEN parent_id IS ?3 THEN sidebar_position END)
                             WHERE id = ?1",
                            params![target_id, incoming.name, mapped_parent, incoming.updated_at, incoming.sidebar_position],
                        )?;
                        stats.groups_updated += 1;
                    }
                }
                group_id_remap.insert(original_id, target_id);
            } else {
                // Check if local already has a sibling group with the same name.
                let sibling_id: Option<String> = transaction
                    .query_row(
                        "SELECT id FROM session_groups
                         WHERE parent_id IS ?1 AND name = ?2 COLLATE NOCASE LIMIT 1",
                        params![mapped_parent, incoming.name],
                        |row| row.get(0),
                    )
                    .optional()?;
                if let Some(existing_id) = sibling_id {
                    group_id_remap.insert(original_id, existing_id);
                } else {
                    let updated_at = if incoming.updated_at.is_empty() {
                        now.clone()
                    } else {
                        incoming.updated_at.clone()
                    };
                    transaction.execute(
                        "INSERT INTO session_groups (id, name, parent_id, updated_at, sidebar_position)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![target_id, incoming.name, mapped_parent, updated_at, incoming.sidebar_position],
                    )?;
                    group_id_remap.insert(original_id, target_id);
                    stats.groups_added += 1;
                }
            }
        }

        // 3. Incrementally merge sessions by UUID.
        let mut session_id_remap = HashMap::<String, String>::new();
        for row in snapshot.sessions {
            let original_id = row.id.clone();
            let target_id = ensure_valid_uuid(&row.id);
            session_id_remap.insert(original_id, target_id.clone());

            let mapped_group_id = row.group_id.as_deref().and_then(|gid| {
                let candidate = group_id_remap
                    .get(gid)
                    .cloned()
                    .unwrap_or_else(|| gid.to_owned());
                let exists: bool = transaction
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM session_groups WHERE id = ?1)",
                        [&candidate],
                        |r| r.get(0),
                    )
                    .unwrap_or(false);
                exists.then_some(candidate)
            });
            let mapped_proxy_id = row
                .proxy_config_id
                .as_deref()
                .map(|pid| {
                    proxy_id_remap
                        .get(pid)
                        .cloned()
                        .unwrap_or_else(|| pid.to_owned())
                });
            let mapped_tunnel_id = row
                .ssh_tunnel_config_id
                .as_deref()
                .map(|tid| {
                    tunnel_id_remap
                        .get(tid)
                        .cloned()
                        .unwrap_or_else(|| tid.to_owned())
                });

            let incoming_updated = if row.updated_at.is_empty() {
                row.created_at.clone()
            } else {
                row.updated_at.clone()
            };

            let existing_updated: Option<String> = transaction
                .query_row(
                    "SELECT CASE WHEN updated_at != '' THEN updated_at ELSE created_at END
                     FROM sessions WHERE id = ?1",
                    [&target_id],
                    |r| r.get(0),
                )
                .optional()?;

            if let Some(local_updated) = existing_updated {
                if is_newer(&incoming_updated, &local_updated) {
                    let encrypted_pw = vault
                        .encrypt_secret(&row.password)
                        .map_err(anyhow::Error::msg)?;
                    let encrypted_proxy_pw = match row.proxy_password.as_deref() {
                        Some(pw) => Some(vault.encrypt_secret(pw).map_err(anyhow::Error::msg)?),
                        None => None,
                    };
                    transaction.execute(
                        "UPDATE sessions SET
                            protocol = ?2, name = ?3, host = ?4, port = ?5,
                            username = ?6, password = ?7, private_key_path = ?8,
                            proxy_host = ?9, proxy_port = ?10, proxy_username = ?11,
                            proxy_password = ?12, proxy_protocol = ?13,
                            proxy_config_id = ?14, ssh_tunnel_config_id = ?15,
                            ssh_tunnel_remote_port = ?16, ssh_tunnel_forward_address = ?17,
                            ssh_tunnel_forward_port = ?18, sftp_local_path = ?19,
                            sftp_remote_path = ?20, group_id = ?21, updated_at = ?22
                         WHERE id = ?1",
                        params![
                            target_id,
                            row.protocol,
                            row.name,
                            row.host,
                            row.port,
                            row.username,
                            encrypted_pw,
                            row.private_key_path,
                            row.proxy_host,
                            row.proxy_port,
                            row.proxy_username,
                            encrypted_proxy_pw,
                            row.proxy_protocol,
                            mapped_proxy_id,
                            mapped_tunnel_id,
                            row.ssh_tunnel_remote_port,
                            row.ssh_tunnel_forward_address,
                            row.ssh_tunnel_forward_port,
                            row.sftp_local_path,
                            row.sftp_remote_path,
                            mapped_group_id,
                            incoming_updated,
                        ],
                    )?;
                    stats.sessions_updated += 1;
                }
            } else {
                let next_position: i64 = transaction.query_row(
                    "SELECT COALESCE(MAX(sidebar_position), -1) + 1 FROM sessions WHERE group_id IS ?1",
                    [&mapped_group_id],
                    |r| r.get(0),
                )?;
                let encrypted_pw = vault
                    .encrypt_secret(&row.password)
                    .map_err(anyhow::Error::msg)?;
                let encrypted_proxy_pw = match row.proxy_password.as_deref() {
                    Some(pw) => Some(vault.encrypt_secret(pw).map_err(anyhow::Error::msg)?),
                    None => None,
                };
                transaction.execute(
                    "INSERT INTO sessions (
                        id, protocol, name, host, port, username, password,
                        private_key_path, proxy_host, proxy_port, proxy_username,
                        proxy_password, proxy_protocol, proxy_config_id, ssh_tunnel_config_id,
                        ssh_tunnel_remote_port, ssh_tunnel_forward_address, ssh_tunnel_forward_port,
                        sftp_local_path, sftp_remote_path, created_at, updated_at, group_id, sidebar_position
                     ) VALUES (
                        ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13,
                        ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24
                     )",
                    params![
                        target_id,
                        row.protocol,
                        row.name,
                        row.host,
                        row.port,
                        row.username,
                        encrypted_pw,
                        row.private_key_path,
                        row.proxy_host,
                        row.proxy_port,
                        row.proxy_username,
                        encrypted_proxy_pw,
                        row.proxy_protocol,
                        mapped_proxy_id,
                        mapped_tunnel_id,
                        row.ssh_tunnel_remote_port,
                        row.ssh_tunnel_forward_address,
                        row.ssh_tunnel_forward_port,
                        row.sftp_local_path,
                        row.sftp_remote_path,
                        row.created_at,
                        incoming_updated,
                        mapped_group_id,
                        next_position,
                    ],
                )?;
                stats.sessions_added += 1;
            }
        }

        // 4. Union SFTP transfer ignore rules.
        {
            let mut stmt = transaction.prepare(
                "INSERT INTO session_transfer_ignores (session_id, is_upload, path)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(session_id, is_upload, path) DO NOTHING",
            )?;
            for ignore in snapshot.ignores {
                let mapped_sid = session_id_remap
                    .get(&ignore.session_id)
                    .cloned()
                    .unwrap_or(ignore.session_id);
                let exists: bool = transaction.query_row(
                    "SELECT EXISTS(SELECT 1 FROM sessions WHERE id = ?1)",
                    [&mapped_sid],
                    |r| r.get(0),
                )?;
                if exists {
                    let inserted = stmt.execute(params![mapped_sid, ignore.is_upload, ignore.path])?;
                    stats.ignores_added += inserted;
                }
            }
        }

        transaction.pragma_update(None, "user_version", 1)?;
        transaction.commit()?;
        Ok(stats)
    }
}

fn is_newer(incoming: &str, local: &str) -> bool {
    !incoming.is_empty() && (local.is_empty() || incoming > local)
}

fn sort_groups_parent_first(groups: Vec<SyncedSessionGroup>) -> Vec<SyncedSessionGroup> {
    let mut remaining = groups;
    let mut placed_ids = HashSet::new();
    let mut ordered = Vec::with_capacity(remaining.len());

    loop {
        let before = remaining.len();
        let mut next_remaining = Vec::new();
        for group in remaining {
            let parent_ready = group
                .parent_id
                .as_ref()
                .is_none_or(|pid| placed_ids.contains(pid));
            if parent_ready {
                placed_ids.insert(group.id.clone());
                ordered.push(group);
            } else {
                next_remaining.push(group);
            }
        }
        remaining = next_remaining;
        if remaining.is_empty() || remaining.len() == before {
            ordered.extend(remaining);
            break;
        }
    }
    ordered
}

fn migrate_non_uuid_ids(transaction: &rusqlite::Transaction<'_>) -> Result<()> {
    transaction.execute_batch("PRAGMA defer_foreign_keys = ON;")?;

    let group_ids: Vec<String> = {
        let mut stmt = transaction.prepare("SELECT id FROM session_groups")?;
        stmt.query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for old_id in group_ids {
        if uuid::Uuid::parse_str(old_id.trim()).is_err() {
            let new_id = uuid::Uuid::new_v4().to_string();
            transaction.execute(
                "UPDATE session_groups SET id = ?2 WHERE id = ?1",
                params![old_id, new_id],
            )?;
            transaction.execute(
                "UPDATE session_groups SET parent_id = ?2 WHERE parent_id = ?1",
                params![old_id, new_id],
            )?;
            transaction.execute(
                "UPDATE sessions SET group_id = ?2 WHERE group_id = ?1",
                params![old_id, new_id],
            )?;
        }
    }

    let session_ids: Vec<String> = {
        let mut stmt = transaction.prepare("SELECT id FROM sessions")?;
        stmt.query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for old_id in session_ids {
        if uuid::Uuid::parse_str(old_id.trim()).is_err() {
            let new_id = uuid::Uuid::new_v4().to_string();
            transaction.execute(
                "UPDATE sessions SET id = ?2 WHERE id = ?1",
                params![old_id, new_id],
            )?;
            transaction.execute(
                "UPDATE session_transfer_ignores SET session_id = ?2 WHERE session_id = ?1",
                params![old_id, new_id],
            )?;
        }
    }
    Ok(())
}
