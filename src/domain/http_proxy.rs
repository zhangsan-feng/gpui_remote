use std::{fmt, net::SocketAddr};

use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct HttpProxySettings {
    pub(crate) id: String,
    pub(crate) enabled: bool,
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) username: String,
    pub(crate) password: String,
    pub(crate) updated_at: String,
}

impl fmt::Debug for HttpProxySettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpProxySettings")
            .field("id", &self.id)
            .field("enabled", &self.enabled)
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
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

impl Default for HttpProxySettings {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            enabled: false,
            host: "0.0.0.0".to_owned(),
            port: 8080,
            username: String::new(),
            password: String::new(),
            updated_at: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HttpProxyConnection {
    pub(crate) id: u64,
    pub(crate) client: SocketAddr,
    pub(crate) proxy: SocketAddr,
    pub(crate) destination: SocketAddr,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct HttpProxyStatus {
    pub(crate) running: bool,
    pub(crate) address: Option<String>,
    pub(crate) active_connections: usize,
    pub(crate) connections: Vec<HttpProxyConnection>,
    pub(crate) error: Option<String>,
}
