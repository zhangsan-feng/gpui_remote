mod auth;
pub(crate) mod bridge;
mod core;
mod external;
mod server;
mod tools;

pub(crate) use external::AgentMcpRuntime;

pub(super) struct McpRuntime {
    service: AgentMcpRuntime,
    receiver: std::sync::Mutex<Option<bridge::McpBridgeReceiver>>,
}

impl McpRuntime {
    pub(super) fn new() -> Self {
        let (endpoint, receiver) = bridge::new();
        Self {
            service: AgentMcpRuntime::new(endpoint),
            receiver: std::sync::Mutex::new(Some(receiver)),
        }
    }
}

use serde::{Deserialize, Serialize};

const DEFAULT_HOST: &str = "0.0.0.0";
const DEFAULT_PORT: u16 = 37_666;
fn settings_path() -> std::path::PathBuf {
    crate::infrastructure::paths::get().data.join("mcp.json")
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct McpSettings {
    pub id: String,
    pub enabled: bool,
    pub token_enabled: bool,
    pub host: String,
    pub port: u16,
    #[serde(skip)]
    pub token: String,
    pub updated_at: String,
}

impl std::fmt::Debug for McpSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpSettings")
            .field("id", &self.id)
            .field("enabled", &self.enabled)
            .field("token_enabled", &self.token_enabled)
            .field("host", &self.host)
            .field("port", &self.port)
            .field(
                "token",
                &if self.token.is_empty() {
                    ""
                } else {
                    "[REDACTED]"
                },
            )
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

impl Default for McpSettings {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            enabled: true,
            token_enabled: false,
            host: DEFAULT_HOST.to_owned(),
            port: DEFAULT_PORT,
            token: String::new(),
            updated_at: String::new(),
        }
    }
}
