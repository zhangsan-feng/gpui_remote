pub(crate) mod cipher;
mod core;
mod external;
mod os_protect;

use std::sync::{OnceLock, RwLock};

use zeroize::Zeroizing;

use crate::domain::security::VaultProtectionMode;

static VAULT: OnceLock<CredentialVault> = OnceLock::new();

pub(crate) fn initialize() -> Result<(), String> {
    if VAULT.get().is_some() {
        return Ok(());
    }
    let vault = CredentialVault::load_or_create()?;
    let _ = VAULT.set(vault);
    Ok(())
}

pub(crate) fn vault() -> Result<&'static CredentialVault, String> {
    VAULT
        .get()
        .ok_or_else(|| "凭据加密库尚未初始化".to_owned())
}

pub(crate) struct CredentialVault {
    state: RwLock<VaultState>,
}

struct VaultState {
    mode: VaultProtectionMode,
    dek: Option<Zeroizing<[u8; 32]>>,
    metadata: VaultMetadata,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct VaultMetadata {
    version: u32,
    mode: VaultProtectionMode,
    wrapped_dek: String,
    salt: Option<String>,
    check: String,
}
