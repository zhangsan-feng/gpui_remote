use std::{
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
};

use anyhow::{Context as _, Result};
use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params, types::Type};
use uuid::Uuid;

use crate::{
    domain::session::{
        ConnectionProtocol, NewSession, ProxyConfig, SessionGroup, SessionGroupPlacement,
        SessionGroupTarget, SessionProfile, SftpSessionState, SshReverseTunnelConfig,
    },
    domain::sftp::{TransferIgnorePaths, TransferIgnoreRules},
    infrastructure::{security, storage::derive::sqlite_drive::SqliteDrive},
};

mod local_paths;

const SIDEBAR_ORDER: &str = "sidebar_position ASC, created_at DESC, rowid ASC";
const GROUP_ORDER: &str = "sidebar_position ASC, name COLLATE NOCASE, id";

#[derive(Clone)]
pub struct SessionStorageRepository {
    drive: Arc<Mutex<SqliteDrive>>,
}

impl SessionStorageRepository {
    pub fn new() -> Result<Self> {
        let drive = SqliteDrive::new()?;
        let repo = Self {
            drive: Arc::new(Mutex::new(drive)),
        };
        if let Err(error) = repo.migrate_plaintext_credentials() {
            log::warn!("启动时迁移明文凭据失败: {error:#}");
        }
        Ok(repo)
    }

    pub(super) fn lock_drive(&self) -> MutexGuard<'_, SqliteDrive> {
        self.drive
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn list_sessions(&self) -> Result<Vec<SessionProfile>> {
        read_sessions(&self.lock_drive().connection)
    }

    pub(crate) fn session_sidebar(&self) -> Result<(Vec<SessionProfile>, Vec<SessionGroup>)> {
        let mut drive = self.lock_drive();
        let transaction = drive.connection.transaction()?;
        let sessions = read_sessions_ordered(&transaction, SIDEBAR_ORDER)?;
        let groups = {
            let mut statement = transaction.prepare(&format!(
                "SELECT id, name, parent_id FROM session_groups ORDER BY {GROUP_ORDER}"
            ))?;
            statement
                .query_map([], |row| {
                    Ok(SessionGroup {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        parent_id: row.get(2)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        transaction.commit()?;
        Ok((sessions, groups))
    }

    pub(crate) fn create_session_group(
        &self,
        parent_id: Option<&str>,
        name: &str,
    ) -> Result<String> {
        let mut drive = self.lock_drive();
        let transaction = drive
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id = insert_session_group(&transaction, parent_id, name)?;
        transaction.commit()?;
        Ok(id)
    }

    pub(crate) fn rename_session_group(&self, id: &str, name: &str) -> Result<()> {
        let mut drive = self.lock_drive();
        let transaction = drive
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let parent_id = session_group_parent(&transaction, id)?;
        ensure_group_name_available(&transaction, parent_id.as_deref(), name, Some(id))?;
        let now = Utc::now().to_rfc3339();
        transaction.execute(
            "UPDATE session_groups SET name = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, name, now],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub(crate) fn delete_session_group(&self, id: &str) -> Result<Option<String>> {
        let mut drive = self.lock_drive();
        let transaction = drive
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let parent_id = session_group_parent(&transaction, id)?;
        let conflict: Option<String> = transaction
            .query_row(
                "SELECT child.name FROM session_groups AS child
             JOIN session_groups AS sibling ON child.name = sibling.name COLLATE NOCASE
             WHERE child.parent_id = ?1 AND sibling.parent_id IS ?2 AND sibling.id != ?1
             LIMIT 1",
                params![id, parent_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(name) = conflict {
            anyhow::bail!("上一级已有同名分组「{name}」，请先重命名子分组");
        }

        transaction.execute(
            &format!(
                "WITH positions AS MATERIALIZED (
                 SELECT id, ROW_NUMBER() OVER (ORDER BY {SIDEBAR_ORDER}) + (
                     SELECT COALESCE(MAX(sidebar_position), -1) FROM sessions WHERE group_id IS ?2
                 ) AS position
                 FROM sessions WHERE group_id = ?1
             )
             UPDATE sessions SET group_id = ?2, sidebar_position = positions.position
             FROM positions WHERE sessions.id = positions.id"
            ),
            params![id, parent_id],
        )?;
        // Free the deleted group's name before promoting its children.
        transaction.execute_batch("PRAGMA defer_foreign_keys = ON;")?;
        transaction.execute("DELETE FROM session_groups WHERE id = ?1", [id])?;
        transaction.execute(
            &format!(
                "WITH positions AS MATERIALIZED (
                    SELECT id, ROW_NUMBER() OVER (ORDER BY {GROUP_ORDER}) + (
                        SELECT COALESCE(MAX(sidebar_position), -1)
                        FROM session_groups WHERE parent_id IS ?2
                    ) AS position FROM session_groups WHERE parent_id = ?1
                )
                UPDATE session_groups SET parent_id = ?2, sidebar_position = positions.position,
                    updated_at = ?3 FROM positions WHERE session_groups.id = positions.id"
            ),
            params![id, parent_id, Utc::now().to_rfc3339()],
        )?;
        transaction.commit()?;
        Ok(parent_id)
    }

    pub(crate) fn place_session_group(
        &self,
        id: &str,
        placement: SessionGroupPlacement,
    ) -> Result<Option<String>> {
        let mut drive = self.lock_drive();
        let transaction = drive
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let name: String = transaction
            .query_row(
                "SELECT name FROM session_groups WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()?
            .context("拖拽分组已不存在")?;
        let (parent_id, anchor) = match placement {
            SessionGroupPlacement::Inside(parent_id) => (parent_id, None),
            SessionGroupPlacement::Beside { id: anchor, after } => {
                anyhow::ensure!(id != anchor, "不能将分组移到自身旁边");
                (
                    session_group_parent(&transaction, &anchor)?,
                    Some((anchor, after)),
                )
            }
        };
        if let Some(parent) = parent_id.as_deref() {
            require_session_group(&transaction, parent)?;
            anyhow::ensure!(
                !group_parent_would_cycle(&transaction, id, parent)?,
                "不能将分组移入自身或其子分组"
            );
        }
        ensure_group_name_available(&transaction, parent_id.as_deref(), &name, Some(id))?;

        let mut siblings = {
            let mut statement = transaction.prepare(&format!(
                "SELECT id FROM session_groups WHERE parent_id IS ?1 AND id != ?2 ORDER BY {GROUP_ORDER}"
            ))?;
            statement
                .query_map(params![parent_id, id], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let index = match anchor {
            Some((anchor, after)) => {
                siblings
                    .iter()
                    .position(|id| *id == anchor)
                    .context("目标分组已不存在")?
                    + usize::from(after)
            }
            None => siblings.len(),
        };
        siblings.insert(index, id.to_owned());

        let now = Utc::now().to_rfc3339();
        {
            let mut statement = transaction.prepare(
                "UPDATE session_groups SET parent_id = ?2, sidebar_position = ?3, updated_at = ?4
                 WHERE id = ?1 AND (parent_id IS NOT ?2 OR sidebar_position IS NOT ?3)",
            )?;
            for (position, sibling_id) in (0_i64..).zip(siblings) {
                statement.execute(params![sibling_id, parent_id, position, now])?;
            }
        }
        transaction.commit()?;
        Ok(parent_id)
    }

    pub(crate) fn move_session_to_group(
        &self,
        session_id: &str,
        target: SessionGroupTarget,
    ) -> Result<Option<String>> {
        let mut drive = self.lock_drive();
        let transaction = drive
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let group_id = match target {
            SessionGroupTarget::Existing(id) => {
                if let Some(id) = id.as_deref() {
                    require_session_group(&transaction, id)?;
                }
                id
            }
            SessionGroupTarget::New { parent_id, name } => Some(insert_session_group(
                &transaction,
                parent_id.as_deref(),
                &name,
            )?),
        };
        let now = Utc::now().to_rfc3339();
        let affected = transaction.execute(
            "UPDATE sessions
             SET group_id = ?2,
                 updated_at = ?3,
                 sidebar_position = CASE WHEN group_id IS ?2 THEN sidebar_position ELSE (
                     SELECT COALESCE(MAX(sidebar_position), -1) + 1 FROM sessions WHERE group_id IS ?2
                 ) END
             WHERE id = ?1",
            params![session_id, group_id, now],
        )?;
        anyhow::ensure!(affected != 0, "连接配置已不存在");
        transaction.commit()?;
        Ok(group_id)
    }

    pub(crate) fn reorder_sidebar_session(
        &self,
        group_id: Option<&str>,
        session_id: &str,
        target_id: &str,
        after: bool,
    ) -> Result<()> {
        let mut drive = self.lock_drive();
        let transaction = drive
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut siblings = {
            let mut statement = transaction.prepare(&format!(
                "SELECT id FROM sessions WHERE group_id IS ?1 ORDER BY {SIDEBAR_ORDER}"
            ))?;
            statement
                .query_map([group_id], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let source = siblings
            .iter()
            .position(|id| id == session_id)
            .context("拖拽会话已不存在或已移到其他分组")?;
        let session = siblings.remove(source);
        let target = siblings
            .iter()
            .position(|id| id == target_id)
            .context("目标会话已不存在或已移到其他分组")?;
        siblings.insert(target + usize::from(after), session);
        {
            let mut statement = transaction.prepare(
                "UPDATE sessions SET sidebar_position = ?2 WHERE id = ?1 AND sidebar_position != ?2",
            )?;
            for (position, id) in (0_i64..).zip(siblings) {
                statement.execute(params![id, position])?;
            }
        }
        transaction.commit()?;
        log::debug!(
            "Sidebar session order saved: session_id={session_id}, target_id={target_id}, after={after}"
        );
        Ok(())
    }

    pub fn find_session(&self, id: &str) -> Result<Option<SessionProfile>> {
        let drive = self.lock_drive();
        drive
            .connection
            .query_row(
                "SELECT id, protocol, name, host, port, username, password,
                        private_key_path, proxy_host, proxy_port, proxy_username,
                        proxy_password, created_at, ssh_tunnel_remote_port,
                        ssh_tunnel_forward_address, ssh_tunnel_forward_port, group_id, proxy_protocol,
                        proxy_config_id, ssh_tunnel_config_id
                 FROM sessions WHERE id = ?1",
                [id],
                |row| map_session(row, true),
            )
            .optional()
            .context("find top_session in SQLite")
    }

    pub fn insert_session(&self, draft: NewSession) -> Result<SessionProfile> {
        let vault = security::vault().map_err(anyhow::Error::msg)?;
        let profile = SessionProfile {
            id: Uuid::new_v4().to_string(),
            group_id: None,
            connection_protocol: draft.connection_protocol,
            protocol: draft.connection_protocol.default_workspace_protocol(),
            name: draft.name.trim().to_owned(),
            host: draft.host.trim().to_owned(),
            port: draft.port,
            username: draft.username.trim().to_owned(),
            password: draft.password,
            private_key_path: normalize_private_key_path(draft.private_key_path),
            proxy_config_id: draft.proxy_config_id,
            ssh_tunnel_config_id: draft.ssh_tunnel_config_id,
            proxy: draft.proxy,
            ssh_reverse_tunnel: draft.ssh_reverse_tunnel,
            created_at: Utc::now().to_rfc3339(),
        };
        let encrypted_password = vault
            .encrypt_secret(&profile.password)
            .map_err(anyhow::Error::msg)?;
        let encrypted_proxy_password = profile
            .proxy
            .as_ref()
            .map(|value| vault.encrypt_secret(&value.password))
            .transpose()
            .map_err(anyhow::Error::msg)?;
        let proxy = profile.proxy.as_ref();
        let tunnel = profile.ssh_reverse_tunnel.as_ref();
        let drive = self.lock_drive();
        drive.connection.execute(
            "INSERT INTO sessions (
                id, protocol, name, host, port, username, password,
                private_key_path, proxy_host, proxy_port, proxy_username,
                proxy_password, created_at, updated_at, ssh_tunnel_remote_port,
                ssh_tunnel_forward_address, ssh_tunnel_forward_port, proxy_protocol,
                proxy_config_id, ssh_tunnel_config_id
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
            params![
                profile.id,
                profile.connection_protocol.storage_key(),
                profile.name,
                profile.host,
                profile.port,
                profile.username,
                encrypted_password,
                profile.private_key_path,
                proxy.map(|value| value.host.as_str()),
                proxy.map(|value| value.port),
                proxy.map(|value| value.username.as_str()),
                encrypted_proxy_password.as_deref(),
                profile.created_at,
                profile.created_at,
                tunnel.map(|value| value.remote_port),
                tunnel.map(|value| value.forward_address.as_str()),
                tunnel.map(|value| value.forward_port),
                proxy.map_or("socks5", |value| value.protocol.storage_key()),
                profile.proxy_config_id,
                profile.ssh_tunnel_config_id,
            ],
        )?;
        Ok(profile)
    }

    pub fn update_session(&self, id: &str, draft: NewSession) -> Result<SessionProfile> {
        let vault = security::vault().map_err(anyhow::Error::msg)?;
        let drive = self.lock_drive();
        let (created_at, group_id) = drive
            .connection
            .query_row(
                "SELECT created_at, group_id FROM sessions WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .context("find top_session to update")?;
        let profile = SessionProfile {
            id: id.to_owned(),
            group_id,
            connection_protocol: draft.connection_protocol,
            protocol: draft.connection_protocol.default_workspace_protocol(),
            name: draft.name.trim().to_owned(),
            host: draft.host.trim().to_owned(),
            port: draft.port,
            username: draft.username.trim().to_owned(),
            password: draft.password,
            private_key_path: normalize_private_key_path(draft.private_key_path),
            proxy_config_id: draft.proxy_config_id,
            ssh_tunnel_config_id: draft.ssh_tunnel_config_id,
            proxy: draft.proxy,
            ssh_reverse_tunnel: draft.ssh_reverse_tunnel,
            created_at,
        };
        let encrypted_password = vault
            .encrypt_secret(&profile.password)
            .map_err(anyhow::Error::msg)?;
        let encrypted_proxy_password = profile
            .proxy
            .as_ref()
            .map(|value| vault.encrypt_secret(&value.password))
            .transpose()
            .map_err(anyhow::Error::msg)?;
        let proxy = profile.proxy.as_ref();
        let tunnel = profile.ssh_reverse_tunnel.as_ref();
        let updated_at = Utc::now().to_rfc3339();
        drive.connection.execute(
            "UPDATE sessions SET
                protocol = ?2, name = ?3, host = ?4, port = ?5,
                username = ?6, password = ?7, private_key_path = ?8,
                proxy_host = ?9, proxy_port = ?10, proxy_username = ?11,
                proxy_password = ?12, ssh_tunnel_remote_port = ?13,
                ssh_tunnel_forward_address = ?14, ssh_tunnel_forward_port = ?15,
                proxy_protocol = ?16, proxy_config_id = ?17, ssh_tunnel_config_id = ?18,
                updated_at = ?19
             WHERE id = ?1",
            params![
                profile.id,
                profile.connection_protocol.storage_key(),
                profile.name,
                profile.host,
                profile.port,
                profile.username,
                encrypted_password,
                profile.private_key_path,
                proxy.map(|value| value.host.as_str()),
                proxy.map(|value| value.port),
                proxy.map(|value| value.username.as_str()),
                encrypted_proxy_password.as_deref(),
                tunnel.map(|value| value.remote_port),
                tunnel.map(|value| value.forward_address.as_str()),
                tunnel.map(|value| value.forward_port),
                proxy.map_or("socks5", |value| value.protocol.storage_key()),
                profile.proxy_config_id,
                profile.ssh_tunnel_config_id,
                updated_at,
            ],
        )?;
        Ok(profile)
    }

    pub fn delete_session(&self, id: &str) -> Result<()> {
        let drive = self.lock_drive();
        let affected = drive
            .connection
            .execute("DELETE FROM sessions WHERE id = ?1", [id])
            .context("delete top_session from SQLite")?;
        if affected == 0 {
            anyhow::bail!("连接配置不存在: {id}");
        }
        Ok(())
    }

    pub fn read_sftp_state(&self, id: &str) -> Result<Option<SftpSessionState>> {
        let drive = self.lock_drive();
        let mut state = drive
            .connection
            .query_row(
                "SELECT sftp_local_path, sftp_remote_path FROM sessions WHERE id = ?1",
                [id],
                |row| {
                    let local_path = row
                        .get::<_, Option<String>>(0)?
                        .filter(|path| !path.is_empty())
                        .map(|path| dunce::simplified(Path::new(&path)).to_owned());
                    let remote_path = row
                        .get::<_, Option<String>>(1)?
                        .filter(|path| !path.is_empty());
                    Ok(SftpSessionState {
                        local_path,
                        remote_path,
                        ..SftpSessionState::default()
                    })
                },
            )
            .optional()
            .context("read SFTP session state from SQLite")?;
        if let Some(state) = &mut state {
            state.ignore_rules = read_transfer_ignores(&drive.connection, id)?;
        }
        Ok(state)
    }

    pub(crate) fn update_transfer_ignores(
        &self,
        id: &str,
        paths: TransferIgnorePaths,
        ignored: bool,
    ) -> Result<TransferIgnoreRules> {
        let (is_upload, paths) = match paths {
            TransferIgnorePaths::Upload(paths) => (
                true,
                paths
                    .into_iter()
                    .map(|path| {
                        dunce::simplified(&path)
                            .to_owned()
                            .into_os_string()
                            .into_string()
                            .map_err(|_| anyhow::anyhow!("本地忽略路径不是有效 UTF-8"))
                    })
                    .collect::<Result<Vec<_>>>()?,
            ),
            TransferIgnorePaths::Download(paths) => (false, paths),
        };
        let mut drive = self.lock_drive();
        let transaction = drive
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if is_upload {
            local_paths::normalize_upload_rules(&transaction, id)?;
        }
        let statement = if ignored {
            "INSERT INTO session_transfer_ignores (session_id, is_upload, path) VALUES (?1, ?2, ?3)
             ON CONFLICT(session_id, is_upload, path) DO NOTHING"
        } else {
            "DELETE FROM session_transfer_ignores WHERE session_id = ?1 AND is_upload = ?2 AND path = ?3"
        };
        {
            let mut statement = transaction.prepare(statement)?;
            for path in paths {
                statement.execute(params![id, is_upload, path])?;
            }
        }
        let rules = read_transfer_ignores(&transaction, id)?;
        transaction.commit()?;
        Ok(rules)
    }

    pub fn update_sftp_local_path(&self, id: &str, path: &Path) -> Result<()> {
        let drive = self.lock_drive();
        drive
            .connection
            .execute(
                "UPDATE sessions SET sftp_local_path = ?2 WHERE id = ?1",
                params![id, dunce::simplified(path).display().to_string()],
            )
            .context("save SFTP local directory to SQLite")?;
        Ok(())
    }

    pub fn update_sftp_remote_path(&self, id: &str, path: &str) -> Result<()> {
        let drive = self.lock_drive();
        drive
            .connection
            .execute(
                "UPDATE sessions SET sftp_remote_path = ?2 WHERE id = ?1",
                params![id, path],
            )
            .context("save SFTP remote directory to SQLite")?;
        Ok(())
    }
}

fn read_transfer_ignores(connection: &Connection, id: &str) -> Result<TransferIgnoreRules> {
    let mut statement = connection
        .prepare("SELECT is_upload, path FROM session_transfer_ignores WHERE session_id = ?1")?;
    let mut rows = statement.query([id])?;
    let mut rules = TransferIgnoreRules::default();
    while let Some(row) = rows.next()? {
        let path = row.get::<_, String>(1)?;
        if row.get(0)? {
            rules
                .uploads
                .insert(dunce::simplified(Path::new(&path)).to_owned());
        } else {
            rules.downloads.insert(path);
        }
    }
    Ok(rules)
}

fn require_session_group(connection: &Connection, id: &str) -> Result<()> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM session_groups WHERE id = ?1)",
        [id],
        |row| row.get(0),
    )?;
    anyhow::ensure!(exists, "目标分组已不存在");
    Ok(())
}

fn session_group_parent(connection: &Connection, id: &str) -> Result<Option<String>> {
    connection
        .query_row(
            "SELECT parent_id FROM session_groups WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .optional()?
        .context("分组已不存在")
}

pub(super) fn group_parent_would_cycle(
    connection: &Connection,
    id: &str,
    parent: &str,
) -> Result<bool> {
    Ok(connection.query_row(
        "WITH RECURSIVE ancestors(id) AS (
            SELECT ?2 UNION
            SELECT session_groups.parent_id FROM session_groups JOIN ancestors USING (id)
            WHERE session_groups.parent_id IS NOT NULL
         ) SELECT EXISTS(SELECT 1 FROM ancestors WHERE id = ?1)",
        params![id, parent],
        |row| row.get(0),
    )?)
}

fn insert_session_group(
    connection: &Connection,
    parent_id: Option<&str>,
    name: &str,
) -> Result<String> {
    if let Some(parent_id) = parent_id {
        require_session_group(connection, parent_id)?;
    }
    ensure_group_name_available(connection, parent_id, name, None)?;
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    connection.execute(
        "INSERT INTO session_groups (id, name, parent_id, updated_at, sidebar_position)
         VALUES (?1, ?2, ?3, ?4, (
             SELECT COALESCE(MAX(sidebar_position), -1) + 1 FROM session_groups WHERE parent_id IS ?3
         ))",
        params![id, name, parent_id, now],
    )?;
    Ok(id)
}

fn ensure_group_name_available(
    connection: &Connection,
    parent_id: Option<&str>,
    name: &str,
    group_id: Option<&str>,
) -> Result<()> {
    let duplicated: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM session_groups
         WHERE parent_id IS ?1 AND name = ?2 COLLATE NOCASE AND id IS NOT ?3)",
        params![parent_id, name, group_id],
        |row| row.get(0),
    )?;
    anyhow::ensure!(!duplicated, "该层级已有同名分组");
    Ok(())
}

pub(super) fn read_sessions(connection: &Connection) -> Result<Vec<SessionProfile>> {
    read_sessions_ordered(connection, "created_at DESC")
}

fn read_sessions_ordered(connection: &Connection, order: &str) -> Result<Vec<SessionProfile>> {
    let mut statement = connection.prepare(&format!(
        "SELECT id, protocol, name, host, port, username, password,
                private_key_path, proxy_host, proxy_port, proxy_username,
                proxy_password, created_at, ssh_tunnel_remote_port,
                ssh_tunnel_forward_address, ssh_tunnel_forward_port, group_id, proxy_protocol,
                proxy_config_id, ssh_tunnel_config_id
         FROM sessions ORDER BY {order}"
    ))?;
    let rows = statement.query_map([], |row| map_session(row, false))?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .context("read sessions from SQLite")
}

fn decrypt_column(column: usize, stored: &str, strict: bool) -> rusqlite::Result<String> {
    let vault = security::vault().map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            Type::Text,
            std::io::Error::other(error).into(),
        )
    })?;
    let result = if strict {
        vault.decrypt_secret(stored)
    } else {
        vault.decrypt_secret_or_empty_if_locked(stored)
    };
    result.map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            Type::Text,
            std::io::Error::new(std::io::ErrorKind::PermissionDenied, error).into(),
        )
    })
}

fn map_session(row: &Row<'_>, strict_decrypt: bool) -> rusqlite::Result<SessionProfile> {
    let connection_protocol = row
        .get::<_, String>(1)?
        .parse::<ConnectionProtocol>()
        .map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                1,
                Type::Text,
                std::io::Error::new(std::io::ErrorKind::InvalidData, error).into(),
            )
        })?;
    let private_key_path: Option<String> = row.get(7)?;
    let proxy_host: Option<String> = row.get(8)?;
    let proxy = if let Some(host) = proxy_host {
        let raw_proxy_password = row.get::<_, Option<String>>(11)?.unwrap_or_default();
        let proxy_password = decrypt_column(11, &raw_proxy_password, strict_decrypt)?;
        Some(ProxyConfig {
            protocol: row
                .get::<_, String>(17)?
                .parse()
                .map_err(|error: std::io::Error| {
                    rusqlite::Error::FromSqlConversionFailure(17, Type::Text, error.into())
                })?,
            host,
            port: row.get::<_, Option<u16>>(9)?.unwrap_or(1080),
            username: row.get::<_, Option<String>>(10)?.unwrap_or_default(),
            password: proxy_password,
        })
    } else {
        None
    };
    let ssh_reverse_tunnel = match (
        row.get::<_, Option<u16>>(13)?,
        row.get::<_, Option<String>>(14)?,
        row.get::<_, Option<u16>>(15)?,
    ) {
        (Some(remote_port), Some(forward_address), Some(forward_port)) => {
            Some(SshReverseTunnelConfig {
                remote_port,
                forward_address,
                forward_port,
            })
        }
        _ => None,
    };
    let raw_password: String = row.get(6)?;
    let password = decrypt_column(6, &raw_password, strict_decrypt)?;
    Ok(SessionProfile {
        id: row.get(0)?,
        group_id: row.get(16)?,
        connection_protocol,
        protocol: connection_protocol.default_workspace_protocol(),
        name: row.get(2)?,
        host: row.get(3)?,
        port: row.get(4)?,
        username: row.get(5)?,
        password,
        private_key_path,
        proxy_config_id: row.get(18)?,
        ssh_tunnel_config_id: row.get(19)?,
        proxy,
        ssh_reverse_tunnel,
        created_at: row.get(12)?,
    })
}

fn normalize_private_key_path(path: Option<String>) -> Option<String> {
    path.and_then(|path| {
        let path = path.trim().to_owned();
        (!path.is_empty()).then_some(path)
    })
}
