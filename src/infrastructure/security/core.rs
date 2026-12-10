use std::{fs, path::PathBuf, sync::RwLock};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use zeroize::Zeroizing;

use crate::domain::security::{VaultProtectionMode, VaultStatus};

use super::{CredentialVault, VaultMetadata, VaultState, cipher, os_protect};

const VAULT_VERSION: u32 = 1;
const VAULT_CHECK_PLAINTEXT: &str = "gpui_remote:vault:ok:v1";
const MIN_MASTER_PASSWORD_LEN: usize = 6;

fn vault_path() -> PathBuf {
    crate::infrastructure::paths::get().data.join("vault.json")
}

impl CredentialVault {
    pub(super) fn load_or_create() -> Result<Self, String> {
        let path = vault_path();
        if !path.exists() {
            let dek = Zeroizing::new(cipher::random_bytes::<32>());
            let wrapped = os_protect::protect(dek.as_ref())?;
            let check = cipher::encrypt_string_with_key(&dek, VAULT_CHECK_PLAINTEXT)?;
            let metadata = VaultMetadata {
                version: VAULT_VERSION,
                mode: VaultProtectionMode::OsKeyStore,
                wrapped_dek: BASE64.encode(wrapped),
                salt: None,
                check,
            };
            save_metadata(&metadata)?;
            log::info!(
                "credential_vault_initialized: mode=os_key_store, backend={}",
                os_protect::backend_name()
            );
            return Ok(Self {
                state: RwLock::new(VaultState {
                    mode: VaultProtectionMode::OsKeyStore,
                    dek: Some(dek),
                    metadata,
                }),
            });
        }

        let bytes = fs::read(&path)
            .map_err(|error| format!("读取凭据库元数据 {} 失败: {error}", path.display()))?;
        let metadata: VaultMetadata = serde_json::from_slice(&bytes)
            .map_err(|error| format!("解析凭据库元数据失败: {error}"))?;

        let dek = match metadata.mode {
            VaultProtectionMode::OsKeyStore => {
                let wrapped = BASE64
                    .decode(&metadata.wrapped_dek)
                    .map_err(|error| format!("解码系统保护密钥失败: {error}"))?;
                let raw = Zeroizing::new(os_protect::unprotect(&wrapped)?);
                let dek = slice_to_key(&raw)?;
                verify_check(&dek, &metadata.check)?;
                Some(dek)
            }
            VaultProtectionMode::MasterPassword => None,
        };

        log::info!(
            "credential_vault_loaded: mode={:?}, locked={}",
            metadata.mode,
            dek.is_none()
        );
        Ok(Self {
            state: RwLock::new(VaultState {
                mode: metadata.mode,
                dek,
                metadata,
            }),
        })
    }

    pub(crate) fn status(&self) -> VaultStatus {
        let state = self.state.read().unwrap_or_else(|e| e.into_inner());
        VaultStatus {
            mode: state.mode,
            locked: state.dek.is_none(),
            protection_backend: os_protect::backend_name(),
        }
    }

    pub(crate) fn is_unlocked(&self) -> bool {
        self.state
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .dek
            .is_some()
    }

    pub(crate) fn encrypt_secret(&self, plaintext: &str) -> Result<String, String> {
        if plaintext.is_empty() {
            return Ok(String::new());
        }
        let state = self.state.read().unwrap_or_else(|e| e.into_inner());
        let dek = state
            .dek
            .as_ref()
            .ok_or_else(|| "凭据库已锁定，请先在「设置 → 凭据与安全」中输入主密码解锁".to_owned())?;
        cipher::encrypt_string_with_key(dek, plaintext)
    }

    pub(crate) fn decrypt_secret(&self, stored: &str) -> Result<String, String> {
        if stored.is_empty() || !cipher::is_encrypted(stored) {
            return Ok(stored.to_owned());
        }
        let state = self.state.read().unwrap_or_else(|e| e.into_inner());
        let dek = state
            .dek
            .as_ref()
            .ok_or_else(|| "凭据库已锁定，请先在「设置 → 凭据与安全」中输入主密码解锁".to_owned())?;
        cipher::decrypt_string_with_key(dek, stored)
    }

    pub(crate) fn decrypt_secret_or_empty_if_locked(&self, stored: &str) -> Result<String, String> {
        if stored.is_empty() || !cipher::is_encrypted(stored) {
            return Ok(stored.to_owned());
        }
        let state = self.state.read().unwrap_or_else(|e| e.into_inner());
        let Some(dek) = state.dek.as_ref() else {
            return Ok(String::new());
        };
        cipher::decrypt_string_with_key(dek, stored)
    }

    pub(crate) fn unlock_with_master_password(&self, password: &str) -> Result<VaultStatus, String> {
        if password.is_empty() {
            return Err("请输入主密码".to_owned());
        }
        let mut state = self.state.write().unwrap_or_else(|e| e.into_inner());
        if state.mode != VaultProtectionMode::MasterPassword {
            return Ok(VaultStatus {
                mode: state.mode,
                locked: state.dek.is_none(),
                protection_backend: os_protect::backend_name(),
            });
        }
        let dek = unwrap_master_dek(&state.metadata, password)?;
        state.dek = Some(dek);
        log::info!("credential_vault_unlocked");
        Ok(VaultStatus {
            mode: state.mode,
            locked: false,
            protection_backend: os_protect::backend_name(),
        })
    }

    pub(crate) fn lock(&self) -> Result<VaultStatus, String> {
        let mut state = self.state.write().unwrap_or_else(|e| e.into_inner());
        if state.mode != VaultProtectionMode::MasterPassword {
            return Err("当前未启用主密码保护，无法锁定".to_owned());
        }
        state.dek = None;
        log::info!("credential_vault_locked");
        Ok(VaultStatus {
            mode: state.mode,
            locked: true,
            protection_backend: os_protect::backend_name(),
        })
    }

    pub(crate) fn enable_master_password(&self, new_password: &str) -> Result<VaultStatus, String> {
        validate_master_password(new_password)?;
        let mut state = self.state.write().unwrap_or_else(|e| e.into_inner());
        if state.mode == VaultProtectionMode::MasterPassword {
            return Err("主密码已启用，如需更换请使用修改主密码".to_owned());
        }
        let dek = state
            .dek
            .clone()
            .ok_or_else(|| "凭据库当前未解锁".to_owned())?;
        let salt = cipher::random_bytes::<16>();
        let kek = cipher::derive_kek_argon2id(new_password, &salt)?;
        let wrapped = cipher::encrypt_raw_bytes(&kek, dek.as_ref())?;
        let check = cipher::encrypt_string_with_key(&dek, VAULT_CHECK_PLAINTEXT)?;
        let metadata = VaultMetadata {
            version: VAULT_VERSION,
            mode: VaultProtectionMode::MasterPassword,
            wrapped_dek: BASE64.encode(wrapped),
            salt: Some(BASE64.encode(salt)),
            check,
        };
        save_metadata(&metadata)?;
        state.mode = VaultProtectionMode::MasterPassword;
        state.metadata = metadata;
        log::info!("credential_vault_mode_changed: mode=master_password");
        Ok(VaultStatus {
            mode: state.mode,
            locked: false,
            protection_backend: os_protect::backend_name(),
        })
    }

    pub(crate) fn change_master_password(
        &self,
        current_password: &str,
        new_password: &str,
    ) -> Result<VaultStatus, String> {
        validate_master_password(new_password)?;
        let mut state = self.state.write().unwrap_or_else(|e| e.into_inner());
        if state.mode != VaultProtectionMode::MasterPassword {
            return Err("当前未启用主密码保护".to_owned());
        }
        let dek = unwrap_master_dek(&state.metadata, current_password)?;
        let salt = cipher::random_bytes::<16>();
        let kek = cipher::derive_kek_argon2id(new_password, &salt)?;
        let wrapped = cipher::encrypt_raw_bytes(&kek, dek.as_ref())?;
        let check = cipher::encrypt_string_with_key(&dek, VAULT_CHECK_PLAINTEXT)?;
        let metadata = VaultMetadata {
            version: VAULT_VERSION,
            mode: VaultProtectionMode::MasterPassword,
            wrapped_dek: BASE64.encode(wrapped),
            salt: Some(BASE64.encode(salt)),
            check,
        };
        save_metadata(&metadata)?;
        state.dek = Some(dek);
        state.metadata = metadata;
        log::info!("credential_vault_master_password_changed");
        Ok(VaultStatus {
            mode: state.mode,
            locked: false,
            protection_backend: os_protect::backend_name(),
        })
    }

    pub(crate) fn disable_master_password(
        &self,
        current_password: &str,
    ) -> Result<VaultStatus, String> {
        let mut state = self.state.write().unwrap_or_else(|e| e.into_inner());
        if state.mode != VaultProtectionMode::MasterPassword {
            return Err("当前未启用主密码保护".to_owned());
        }
        let dek = unwrap_master_dek(&state.metadata, current_password)?;
        let wrapped = os_protect::protect(dek.as_ref())?;
        let check = cipher::encrypt_string_with_key(&dek, VAULT_CHECK_PLAINTEXT)?;
        let metadata = VaultMetadata {
            version: VAULT_VERSION,
            mode: VaultProtectionMode::OsKeyStore,
            wrapped_dek: BASE64.encode(wrapped),
            salt: None,
            check,
        };
        save_metadata(&metadata)?;
        state.mode = VaultProtectionMode::OsKeyStore;
        state.dek = Some(dek);
        state.metadata = metadata;
        log::info!("credential_vault_mode_changed: mode=os_key_store");
        Ok(VaultStatus {
            mode: state.mode,
            locked: false,
            protection_backend: os_protect::backend_name(),
        })
    }
}

fn validate_master_password(password: &str) -> Result<(), String> {
    if password.chars().count() < MIN_MASTER_PASSWORD_LEN {
        return Err(format!("主密码长度至少需要 {MIN_MASTER_PASSWORD_LEN} 位"));
    }
    Ok(())
}

fn unwrap_master_dek(
    metadata: &VaultMetadata,
    password: &str,
) -> Result<Zeroizing<[u8; 32]>, String> {
    let salt_b64 = metadata
        .salt
        .as_deref()
        .ok_or_else(|| "凭据库缺少主密码盐值".to_owned())?;
    let salt = BASE64
        .decode(salt_b64)
        .map_err(|error| format!("解码主密码盐值失败: {error}"))?;
    let wrapped = BASE64
        .decode(&metadata.wrapped_dek)
        .map_err(|error| format!("解码主密钥密文失败: {error}"))?;
    let kek = cipher::derive_kek_argon2id(password, &salt)?;
    let raw = Zeroizing::new(
        cipher::decrypt_raw_bytes(&kek, &wrapped).map_err(|_| "主密码错误".to_owned())?,
    );
    let dek = slice_to_key(&raw)?;
    verify_check(&dek, &metadata.check).map_err(|_| "主密码错误".to_owned())?;
    Ok(dek)
}

fn slice_to_key(raw: &[u8]) -> Result<Zeroizing<[u8; 32]>, String> {
    if raw.len() != 32 {
        return Err("凭据库数据密钥长度无效".to_owned());
    }
    let mut key = Zeroizing::new([0u8; 32]);
    key.copy_from_slice(raw);
    Ok(key)
}

fn verify_check(dek: &[u8; 32], check: &str) -> Result<(), String> {
    let decoded = cipher::decrypt_string_with_key(dek, check)?;
    if decoded != VAULT_CHECK_PLAINTEXT {
        return Err("凭据库校验失败".to_owned());
    }
    Ok(())
}

fn save_metadata(metadata: &VaultMetadata) -> Result<(), String> {
    let path = vault_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("创建凭据库目录失败: {error}"))?;
    }
    let bytes = serde_json::to_vec_pretty(metadata)
        .map_err(|error| format!("序列化凭据库元数据失败: {error}"))?;
    let temp = path.with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4()));
    fs::write(&temp, bytes).map_err(|error| format!("写入凭据库元数据失败: {error}"))?;
    if let Err(error) = fs::rename(&temp, &path) {
        let _ = fs::remove_file(&temp);
        return Err(format!("替换凭据库元数据失败: {error}"));
    }
    Ok(())
}
