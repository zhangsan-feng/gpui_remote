use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, KeyInit},
};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use zeroize::Zeroizing;

pub(crate) const ENCRYPTED_PREFIX: &str = "enc:v1:";
const SYNC_BLOB_MAGIC: &[u8; 8] = b"GRSYNC01";
const NONCE_LEN: usize = 12;
const SALT_LEN: usize = 16;

pub(crate) fn is_encrypted(value: &str) -> bool {
    value.starts_with(ENCRYPTED_PREFIX)
}

pub(crate) fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    rand::fill(&mut bytes);
    bytes
}

pub(crate) fn derive_kek_argon2id(
    password: &str,
    salt: &[u8],
) -> Result<Zeroizing<[u8; 32]>, String> {
    let params = Params::new(19 * 1024, 2, 1, Some(32))
        .map_err(|error| format!("初始化 Argon2id 参数失败: {error}"))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; 32]);
    argon2
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|error| format!("派生主密钥失败: {error}"))?;
    Ok(key)
}

pub(crate) fn encrypt_raw_bytes(key: &[u8; 32], plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let cipher =
        Aes256Gcm::new_from_slice(key).map_err(|error| format!("初始化加密器失败: {error}"))?;
    let nonce_bytes = random_bytes::<NONCE_LEN>();
    let nonce = Nonce::from(nonce_bytes);
    let ciphertext = cipher
        .encrypt(&nonce, plaintext)
        .map_err(|_| "AES-256-GCM 加密失败".to_owned())?;
    let mut out = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub(crate) fn decrypt_raw_bytes(key: &[u8; 32], blob: &[u8]) -> Result<Vec<u8>, String> {
    if blob.len() <= NONCE_LEN {
        return Err("密文数据长度无效".to_owned());
    }
    let cipher =
        Aes256Gcm::new_from_slice(key).map_err(|error| format!("初始化解密器失败: {error}"))?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    nonce_bytes.copy_from_slice(&blob[..NONCE_LEN]);
    let nonce = Nonce::from(nonce_bytes);
    cipher
        .decrypt(&nonce, &blob[NONCE_LEN..])
        .map_err(|_| "解密失败，密钥不匹配或数据已损坏".to_owned())
}

pub(crate) fn encrypt_string_with_key(key: &[u8; 32], plaintext: &str) -> Result<String, String> {
    if plaintext.is_empty() {
        return Ok(String::new());
    }
    let encrypted = encrypt_raw_bytes(key, plaintext.as_bytes())?;
    Ok(format!("{ENCRYPTED_PREFIX}{}", BASE64.encode(encrypted)))
}

pub(crate) fn decrypt_string_with_key(key: &[u8; 32], stored: &str) -> Result<String, String> {
    if stored.is_empty() {
        return Ok(String::new());
    }
    let Some(encoded) = stored.strip_prefix(ENCRYPTED_PREFIX) else {
        // Legacy plaintext stored before vault encryption was enabled.
        return Ok(stored.to_owned());
    };
    let blob = BASE64
        .decode(encoded)
        .map_err(|error| format!("解码密文 Base64 失败: {error}"))?;
    let plaintext = decrypt_raw_bytes(key, &blob)?;
    String::from_utf8(plaintext).map_err(|error| format!("解密结果不是有效 UTF-8: {error}"))
}

pub(crate) fn encrypt_sync_payload(passphrase: &str, plaintext: &[u8]) -> Result<Vec<u8>, String> {
    if passphrase.is_empty() {
        return Err("同步密码不能为空".to_owned());
    }
    let salt = random_bytes::<SALT_LEN>();
    let key = derive_kek_argon2id(passphrase, &salt)?;
    let encrypted = encrypt_raw_bytes(&key, plaintext)?;
    let mut out = Vec::with_capacity(SYNC_BLOB_MAGIC.len() + SALT_LEN + encrypted.len());
    out.extend_from_slice(SYNC_BLOB_MAGIC);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&encrypted);
    Ok(out)
}

pub(crate) fn decrypt_sync_payload(passphrase: &str, blob: &[u8]) -> Result<Vec<u8>, String> {
    if passphrase.is_empty() {
        return Err("同步密码不能为空".to_owned());
    }
    let header_len = SYNC_BLOB_MAGIC.len() + SALT_LEN;
    if blob.len() <= header_len + NONCE_LEN {
        return Err("同步加密包格式无效".to_owned());
    }
    if &blob[..SYNC_BLOB_MAGIC.len()] != SYNC_BLOB_MAGIC {
        return Err("同步加密包协议头不匹配".to_owned());
    }
    let salt = &blob[SYNC_BLOB_MAGIC.len()..header_len];
    let key = derive_kek_argon2id(passphrase, salt)?;
    decrypt_raw_bytes(&key, &blob[header_len..])
        .map_err(|_| "同步密码错误或同步数据包已损坏".to_owned())
}
