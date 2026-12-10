use super::session_repository::{SessionStorageRepository, read_sessions};
use crate::{
    domain::{
        network_config::{NamedConfig, NetworkConfigs},
        session::{ProxyConfig, SshReverseTunnelConfig},
    },
    infrastructure::security,
};
use anyhow::Result;
use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, params};

const KIND_PROXY: &str = "proxy";
const KIND_TUNNEL: &str = "tunnel";

impl SessionStorageRepository {
    pub(crate) fn load_network_configs(&self) -> Result<NetworkConfigs> {
        let mut drive = self.lock_drive();
        let transaction = drive.connection.transaction()?;
        ensure_uuid_network_configs_table(&transaction)?;

        let existing = read_configs(&transaction)?;
        let configs = if existing.proxies.is_empty() && existing.tunnels.is_empty() {
            let version: u32 =
                transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
            if version == 0 {
                let legacy = collect_legacy_configs(&transaction)?;
                if !legacy.proxies.is_empty() || !legacy.tunnels.is_empty() {
                    write_configs(&transaction, &legacy)?;
                    link_legacy_sessions(&transaction, &legacy)?;
                }
                transaction.pragma_update(None, "user_version", 1)?;
                legacy
            } else {
                existing
            }
        } else {
            let version: u32 =
                transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
            if version == 0 {
                link_legacy_sessions(&transaction, &existing)?;
                transaction.pragma_update(None, "user_version", 1)?;
            }
            existing
        };

        transaction.commit()?;
        Ok(configs)
    }

    pub(crate) fn save_network_configs(
        &self,
        configs: &NetworkConfigs,
        deleted: Option<(bool, String)>,
    ) -> Result<()> {
        let mut drive = self.lock_drive();
        let transaction = drive.connection.transaction()?;
        ensure_uuid_network_configs_table(&transaction)?;
        if let Some((proxy, id)) = deleted {
            let previous = read_configs(&transaction)?;
            if proxy {
                if let Some(entry) = previous.proxies.iter().find(|entry| entry.id == id) {
                    let proxy = &entry.config;
                    let vault = security::vault().map_err(anyhow::Error::msg)?;
                    let encrypted_password = vault
                        .encrypt_secret(&proxy.password)
                        .map_err(anyhow::Error::msg)?;
                    let now = Utc::now().to_rfc3339();
                    transaction.execute(
                        "UPDATE sessions SET proxy_config_id = NULL, proxy_host = ?2,
                         proxy_port = ?3, proxy_username = ?4, proxy_password = ?5,
                         proxy_protocol = ?6, updated_at = ?7 WHERE proxy_config_id = ?1",
                        params![
                            id,
                            proxy.host,
                            proxy.port,
                            proxy.username,
                            encrypted_password,
                            proxy.protocol.storage_key(),
                            now,
                        ],
                    )?;
                }
            } else if let Some(entry) = previous.tunnels.iter().find(|entry| entry.id == id) {
                let tunnel = &entry.config;
                let now = Utc::now().to_rfc3339();
                transaction.execute(
                    "UPDATE sessions SET ssh_tunnel_config_id = NULL, ssh_tunnel_remote_port = ?2,
                     ssh_tunnel_forward_address = ?3, ssh_tunnel_forward_port = ?4,
                     updated_at = ?5 WHERE ssh_tunnel_config_id = ?1",
                    params![
                        id,
                        tunnel.remote_port,
                        tunnel.forward_address,
                        tunnel.forward_port,
                        now,
                    ],
                )?;
            }
        }
        write_configs(&transaction, configs)?;
        transaction.commit()?;
        Ok(())
    }
}

pub(super) fn ensure_uuid_network_configs_table(connection: &Connection) -> Result<()> {
    let table_exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'network_configs')",
        [],
        |row| row.get(0),
    )?;
    if !table_exists {
        create_uuid_table(connection)?;
        return Ok(());
    }
    let has_kind_column: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('network_configs') WHERE name = 'kind')",
        [],
        |row| row.get(0),
    )?;
    if has_kind_column {
        return Ok(());
    }

    // Legacy single-row JSON table (id = 1): migrate into UUID-keyed rows.
    let legacy_json: Option<String> = connection
        .query_row(
            "SELECT value FROM network_configs WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let legacy_configs = match legacy_json {
        Some(raw) => serde_json::from_str::<NetworkConfigs>(&raw).unwrap_or_default(),
        None => NetworkConfigs::default(),
    };
    connection.execute_batch("DROP TABLE network_configs;")?;
    create_uuid_table(connection)?;

    let now = Utc::now().to_rfc3339();
    for mut entry in legacy_configs.proxies {
        let old_id = entry.id.clone();
        entry.id = ensure_valid_uuid(&entry.id);
        if entry.id != old_id {
            connection.execute(
                "UPDATE sessions SET proxy_config_id = ?2 WHERE proxy_config_id = ?1",
                params![old_id, entry.id],
            )?;
        }
        let updated_at = if entry.updated_at.is_empty() {
            now.clone()
        } else {
            entry.updated_at.clone()
        };
        connection.execute(
            "INSERT OR REPLACE INTO network_configs (id, kind, name, value, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                entry.id,
                KIND_PROXY,
                entry.name,
                serde_json::to_string(&entry.config)?,
                updated_at
            ],
        )?;
    }
    for mut entry in legacy_configs.tunnels {
        let old_id = entry.id.clone();
        entry.id = ensure_valid_uuid(&entry.id);
        if entry.id != old_id {
            connection.execute(
                "UPDATE sessions SET ssh_tunnel_config_id = ?2 WHERE ssh_tunnel_config_id = ?1",
                params![old_id, entry.id],
            )?;
        }
        let updated_at = if entry.updated_at.is_empty() {
            now.clone()
        } else {
            entry.updated_at.clone()
        };
        connection.execute(
            "INSERT OR REPLACE INTO network_configs (id, kind, name, value, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                entry.id,
                KIND_TUNNEL,
                entry.name,
                serde_json::to_string(&entry.config)?,
                updated_at
            ],
        )?;
    }
    log::info!("migrated legacy network_configs table to UUID-keyed rows");
    Ok(())
}

fn create_uuid_table(connection: &Connection) -> Result<()> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS network_configs (
            id TEXT PRIMARY KEY NOT NULL,
            kind TEXT NOT NULL,
            name TEXT NOT NULL,
            value TEXT NOT NULL,
            updated_at TEXT NOT NULL DEFAULT ''
         );",
    )?;
    Ok(())
}

pub(super) fn ensure_valid_uuid(id: &str) -> String {
    if uuid::Uuid::parse_str(id.trim()).is_ok() {
        id.trim().to_owned()
    } else {
        uuid::Uuid::new_v4().to_string()
    }
}

fn collect_legacy_configs(connection: &Connection) -> Result<NetworkConfigs> {
    let mut configs = NetworkConfigs::default();
    let now = Utc::now().to_rfc3339();
    for session in read_sessions(connection)? {
        if let Some(config) = session.proxy {
            if !configs.proxies.iter().any(|p| p.config == config) {
                configs.proxies.push(NamedConfig {
                    id: uuid::Uuid::new_v4().to_string(),
                    name: unique_name(
                        format!("{}:{}", config.host, config.port),
                        configs.proxies.iter().map(|p| p.name.as_str()),
                    ),
                    config,
                    updated_at: now.clone(),
                });
            }
        }
        if let Some(config) = session.ssh_reverse_tunnel {
            if !configs.tunnels.iter().any(|p| p.config == config) {
                configs.tunnels.push(NamedConfig {
                    id: uuid::Uuid::new_v4().to_string(),
                    name: unique_name(
                        format!(
                            "{} → {}:{}",
                            config.remote_port, config.forward_address, config.forward_port
                        ),
                        configs.tunnels.iter().map(|p| p.name.as_str()),
                    ),
                    config,
                    updated_at: now.clone(),
                });
            }
        }
    }
    Ok(configs)
}

fn link_legacy_sessions(connection: &Connection, configs: &NetworkConfigs) -> Result<()> {
    for session in read_sessions(connection)? {
        if let Some(proxy) = session.proxy.as_ref()
            && let Some(entry) = configs.proxies.iter().find(|entry| &entry.config == proxy)
        {
            connection.execute(
                "UPDATE sessions SET proxy_config_id = ?2, proxy_host = NULL, proxy_port = NULL,
                 proxy_username = NULL, proxy_password = NULL, proxy_protocol = 'socks5'
                 WHERE id = ?1 AND proxy_config_id IS NULL",
                params![session.id, entry.id],
            )?;
        }
        if let Some(tunnel) = session.ssh_reverse_tunnel.as_ref()
            && let Some(entry) = configs.tunnels.iter().find(|entry| &entry.config == tunnel)
        {
            connection.execute(
                "UPDATE sessions SET ssh_tunnel_config_id = ?2, ssh_tunnel_remote_port = NULL,
                 ssh_tunnel_forward_address = NULL, ssh_tunnel_forward_port = NULL
                 WHERE id = ?1 AND ssh_tunnel_config_id IS NULL",
                params![session.id, entry.id],
            )?;
        }
    }
    Ok(())
}

pub(super) fn read_configs(connection: &Connection) -> Result<NetworkConfigs> {
    let vault = security::vault().map_err(anyhow::Error::msg)?;
    let mut configs = NetworkConfigs::default();
    let mut stmt = connection.prepare(
        "SELECT id, kind, name, value, updated_at FROM network_configs ORDER BY rowid ASC",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let kind: String = row.get(1)?;
        let name: String = row.get(2)?;
        let value: String = row.get(3)?;
        let updated_at: String = row.get(4)?;
        if kind == KIND_PROXY {
            let mut config: ProxyConfig = serde_json::from_str(&value)?;
            config.password = vault
                .decrypt_secret_or_empty_if_locked(&config.password)
                .map_err(anyhow::Error::msg)?;
            configs.proxies.push(NamedConfig {
                id,
                name,
                config,
                updated_at,
            });
        } else if kind == KIND_TUNNEL {
            let config: SshReverseTunnelConfig = serde_json::from_str(&value)?;
            configs.tunnels.push(NamedConfig {
                id,
                name,
                config,
                updated_at,
            });
        }
    }
    Ok(configs)
}

pub(super) fn read_configs_strict(connection: &Connection) -> Result<NetworkConfigs> {
    let vault = security::vault().map_err(anyhow::Error::msg)?;
    let mut configs = NetworkConfigs::default();
    let mut stmt = connection.prepare(
        "SELECT id, kind, name, value, updated_at FROM network_configs ORDER BY rowid ASC",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let kind: String = row.get(1)?;
        let name: String = row.get(2)?;
        let value: String = row.get(3)?;
        let updated_at: String = row.get(4)?;
        if kind == KIND_PROXY {
            let mut config: ProxyConfig = serde_json::from_str(&value)?;
            config.password = vault
                .decrypt_secret(&config.password)
                .map_err(anyhow::Error::msg)?;
            configs.proxies.push(NamedConfig {
                id,
                name,
                config,
                updated_at,
            });
        } else if kind == KIND_TUNNEL {
            let config: SshReverseTunnelConfig = serde_json::from_str(&value)?;
            configs.tunnels.push(NamedConfig {
                id,
                name,
                config,
                updated_at,
            });
        }
    }
    Ok(configs)
}

fn write_configs(connection: &Connection, configs: &NetworkConfigs) -> Result<()> {
    let vault = security::vault().map_err(anyhow::Error::msg)?;
    let now = Utc::now().to_rfc3339();
    connection.execute("DELETE FROM network_configs", [])?;
    let mut stmt = connection.prepare(
        "INSERT INTO network_configs (id, kind, name, value, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for entry in &configs.proxies {
        let mut encrypted = entry.config.clone();
        encrypted.password = vault
            .encrypt_secret(&encrypted.password)
            .map_err(anyhow::Error::msg)?;
        let id = ensure_valid_uuid(&entry.id);
        let updated_at = if entry.updated_at.is_empty() {
            now.clone()
        } else {
            entry.updated_at.clone()
        };
        stmt.execute(params![
            id,
            KIND_PROXY,
            entry.name,
            serde_json::to_string(&encrypted)?,
            updated_at,
        ])?;
    }
    for entry in &configs.tunnels {
        let id = ensure_valid_uuid(&entry.id);
        let updated_at = if entry.updated_at.is_empty() {
            now.clone()
        } else {
            entry.updated_at.clone()
        };
        stmt.execute(params![
            id,
            KIND_TUNNEL,
            entry.name,
            serde_json::to_string(&entry.config)?,
            updated_at,
        ])?;
    }
    Ok(())
}

fn unique_name<'a>(base: String, names: impl Iterator<Item = &'a str>) -> String {
    let names: Vec<_> = names.collect();
    if !names.contains(&base.as_str()) {
        return base;
    }
    let mut suffix = 2;
    loop {
        let name = format!("{base} ({suffix})");
        if !names.contains(&name.as_str()) {
            return name;
        }
        suffix += 1;
    }
}
