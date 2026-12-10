use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultProtectionMode {
    #[default]
    OsKeyStore,
    MasterPassword,
}

impl VaultProtectionMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::OsKeyStore => "系统凭据保护（默认无感）",
            Self::MasterPassword => "主密码加密保护（Argon2id + AES-256-GCM）",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VaultStatus {
    pub mode: VaultProtectionMode,
    pub locked: bool,
    pub protection_backend: &'static str,
}
