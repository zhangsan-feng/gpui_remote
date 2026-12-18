use std::{fmt, path::PathBuf, str::FromStr};

#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProxyConfig {
    #[serde(default)]
    pub protocol: ProxyProtocol,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
}

impl fmt::Debug for ProxyConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProxyConfig")
            .field("protocol", &self.protocol)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field(
                "password",
                &if self.password.is_empty() {
                    ""
                } else {
                    "[REDACTED]"
                },
            )
            .finish()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyProtocol {
    #[default]
    Socks5,
    Http,
}

impl ProxyProtocol {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Socks5 => "SOCKS5",
            Self::Http => "HTTP",
        }
    }

    pub const fn storage_key(self) -> &'static str {
        match self {
            Self::Socks5 => "socks5",
            Self::Http => "http",
        }
    }
}

impl FromStr for ProxyProtocol {
    type Err = std::io::Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "socks5" => Ok(Self::Socks5),
            "http" => Ok(Self::Http),
            _ => Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "未知的代理协议",
            )),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SshReverseTunnelConfig {
    pub remote_port: u16,
    pub forward_address: String,
    pub forward_port: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    Ssh,
    Sftp,
    Ftp,
    Ftps,
    Mysql,
    Pgsql,
    Redis,
}

impl Protocol {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ssh => "SSH",
            Self::Sftp => "SFTP",
            Self::Ftp => "FTP",
            Self::Ftps => "FTPS",
            Self::Mysql => "mysql",
            Self::Pgsql => "pgsql",
            Self::Redis => "redis",
        }
    }

    pub const fn is_file_transfer(self) -> bool {
        matches!(self, Self::Sftp | Self::Ftp | Self::Ftps)
    }
}

impl fmt::Display for Protocol {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for Protocol {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_uppercase().as_str() {
            "SSH" => Ok(Self::Ssh),
            "SFTP" => Ok(Self::Sftp),
            "FTP" => Ok(Self::Ftp),
            "FTPS" => Ok(Self::Ftps),
            "MYSQL" => Ok(Self::Mysql),
            "PGSQL" | "POSTGRES" | "POSTGRESQL" => Ok(Self::Pgsql),
            "REDIS" => Ok(Self::Redis),
            protocol => Err(format!("不支持的连接协议: {protocol}")),
        }
    }
}

/// A saved connection profile groups the protocols that share one set of
/// connection credentials. SSH and SFTP intentionally belong to one profile;
/// the workspace `Protocol` above describes which view was opened from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionProtocol {
    SshAndSftp,
    Ftp,
    Ftps,
    Mysql,
    Pgsql,
    Redis,
}

impl ConnectionProtocol {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SshAndSftp => "SSH",
            Self::Ftp => "FTP",
            Self::Ftps => "FTPS",
            Self::Mysql => "mysql",
            Self::Pgsql => "pgsql",
            Self::Redis => "redis",
        }
    }

    pub const fn storage_key(self) -> &'static str {
        match self {
            Self::SshAndSftp => "SSH_AND_SFTP",
            Self::Ftp => "FTP",
            Self::Ftps => "FTPS",
            Self::Mysql => "MYSQL",
            Self::Pgsql => "PGSQL",
            Self::Redis => "REDIS",
        }
    }

    pub const fn supports(self, protocol: Protocol) -> bool {
        match self {
            Self::SshAndSftp => matches!(protocol, Protocol::Ssh | Protocol::Sftp),
            Self::Ftp => matches!(protocol, Protocol::Ftp),
            Self::Ftps => matches!(protocol, Protocol::Ftps),
            Self::Mysql => matches!(protocol, Protocol::Mysql),
            Self::Pgsql => matches!(protocol, Protocol::Pgsql),
            Self::Redis => matches!(protocol, Protocol::Redis),
        }
    }

    pub const fn default_workspace_protocol(self) -> Protocol {
        match self {
            Self::SshAndSftp => Protocol::Ssh,
            Self::Ftp => Protocol::Ftp,
            Self::Ftps => Protocol::Ftps,
            Self::Mysql => Protocol::Mysql,
            Self::Pgsql => Protocol::Pgsql,
            Self::Redis => Protocol::Redis,
        }
    }

    pub const fn is_ftp(self) -> bool {
        matches!(self, Self::Ftp | Self::Ftps)
    }
}

impl fmt::Display for ConnectionProtocol {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for ConnectionProtocol {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_uppercase().as_str() {
            // SSH and SFTP were previously persisted as separate profile
            // protocols. Read both legacy values as the combined profile.
            "SSH" | "SFTP" | "SSH+SFTP" | "SSH + SFTP" | "SSH_AND_SFTP" => Ok(Self::SshAndSftp),
            "FTP" => Ok(Self::Ftp),
            "FTPS" => Ok(Self::Ftps),
            "MYSQL" => Ok(Self::Mysql),
            "PGSQL" | "POSTGRES" | "POSTGRESQL" => Ok(Self::Pgsql),
            "REDIS" => Ok(Self::Redis),
            protocol => Err(format!("不支持的连接协议: {protocol}")),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct SessionProfile {
    pub id: String,
    pub group_id: Option<String>,
    pub connection_protocol: ConnectionProtocol,
    /// The protocol of the currently opened workspace view.
    pub protocol: Protocol,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub private_key_path: Option<String>,
    pub proxy_config_id: Option<String>,
    pub ssh_tunnel_config_id: Option<String>,
    pub proxy: Option<ProxyConfig>,
    pub ssh_reverse_tunnel: Option<SshReverseTunnelConfig>,
    pub created_at: String,
}

impl fmt::Debug for SessionProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionProfile")
            .field("id", &self.id)
            .field("group_id", &self.group_id)
            .field("connection_protocol", &self.connection_protocol)
            .field("protocol", &self.protocol)
            .field("name", &self.name)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field(
                "password",
                &if self.password.is_empty() {
                    ""
                } else {
                    "[REDACTED]"
                },
            )
            .field("private_key_path", &self.private_key_path)
            .field("proxy_config_id", &self.proxy_config_id)
            .field("ssh_tunnel_config_id", &self.ssh_tunnel_config_id)
            .field("proxy", &self.proxy)
            .field("ssh_reverse_tunnel", &self.ssh_reverse_tunnel)
            .field("created_at", &self.created_at)
            .finish()
    }
}

#[derive(Clone, Debug)]
pub(crate) struct SessionGroup {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) parent_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SessionGroupPlacement {
    Inside(Option<String>),
    Beside { id: String, after: bool },
}

pub(crate) enum SessionGroupTarget {
    Existing(Option<String>),
    New {
        parent_id: Option<String>,
        name: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SftpSessionState {
    pub local_path: Option<PathBuf>,
    pub remote_path: Option<String>,
    pub(crate) ignore_rules: super::sftp::TransferIgnoreRules,
}

#[derive(Clone, PartialEq, Eq)]
pub struct NewSession {
    pub connection_protocol: ConnectionProtocol,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub private_key_path: Option<String>,
    pub proxy_config_id: Option<String>,
    pub ssh_tunnel_config_id: Option<String>,
    pub proxy: Option<ProxyConfig>,
    pub ssh_reverse_tunnel: Option<SshReverseTunnelConfig>,
}

impl fmt::Debug for NewSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewSession")
            .field("connection_protocol", &self.connection_protocol)
            .field("name", &self.name)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field(
                "password",
                &if self.password.is_empty() {
                    ""
                } else {
                    "[REDACTED]"
                },
            )
            .field("private_key_path", &self.private_key_path)
            .field("proxy_config_id", &self.proxy_config_id)
            .field("ssh_tunnel_config_id", &self.ssh_tunnel_config_id)
            .field("proxy", &self.proxy)
            .field("ssh_reverse_tunnel", &self.ssh_reverse_tunnel)
            .finish()
    }
}

impl NewSession {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.host.trim().is_empty() {
            return Err("请输入主机地址");
        }
        if self.username.trim().is_empty() {
            return Err("请输入用户名");
        }
        if self.port == 0 {
            return Err("端口必须大于 0");
        }
        if self.connection_protocol.is_ftp()
            && (self.proxy.is_some() || self.proxy_config_id.is_some())
        {
            return Err("FTP 和 FTPS 目前仅支持直连");
        }
        if self.proxy.as_ref().is_some_and(|proxy| proxy.port == 0) {
            return Err("代理端口必须大于 0");
        }
        if (self.ssh_tunnel_config_id.is_some() || self.ssh_reverse_tunnel.is_some())
            && self.connection_protocol != ConnectionProtocol::SshAndSftp
        {
            return Err("SSH 隧道仅支持 SSH/SFTP 连接");
        }
        if let Some(tunnel) = &self.ssh_reverse_tunnel {
            if tunnel.remote_port == 0 {
                return Err("SSH 隧道远端端口必须大于 0");
            }
            if tunnel.forward_address.trim().is_empty() {
                return Err("请输入 SSH 隧道转发地址");
            }
            if tunnel.forward_port == 0 {
                return Err("SSH 隧道转发端口必须大于 0");
            }
        }
        Ok(())
    }
}
