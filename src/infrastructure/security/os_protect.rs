#[cfg(windows)]
const DPAPI_ENTROPY: &[u8] = b"gpui_remote.credential_vault.v1";

pub(super) const fn backend_name() -> &'static str {
    #[cfg(windows)]
    {
        "Windows DPAPI (当前系统用户隔离)"
    }
    #[cfg(not(windows))]
    {
        "本机受限密钥文件 (0600)"
    }
}

#[cfg(windows)]
pub(super) fn protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    use std::ptr;
    use windows::Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData},
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(plain.len()).map_err(|_| "密钥数据长度超出范围".to_owned())?,
        pbData: plain.as_ptr() as *mut u8,
    };
    let entropy = CRYPT_INTEGER_BLOB {
        cbData: DPAPI_ENTROPY.len() as u32,
        pbData: DPAPI_ENTROPY.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();

    // SAFETY: input and entropy point to valid immutable slices for the duration of the call;
    // output buffer allocated by DPAPI is freed via LocalFree before returning.
    unsafe {
        CryptProtectData(
            &input,
            windows::core::PCWSTR::null(),
            Some(&entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|error| format!("Windows DPAPI 加密主密钥失败: {error}"))?;
        let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
        let protected = slice.to_vec();
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        let _ = ptr::null::<u8>();
        Ok(protected)
    }
}

#[cfg(windows)]
pub(super) fn unprotect(protected: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData,
        },
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(protected.len()).map_err(|_| "密文数据长度超出范围".to_owned())?,
        pbData: protected.as_ptr() as *mut u8,
    };
    let entropy = CRYPT_INTEGER_BLOB {
        cbData: DPAPI_ENTROPY.len() as u32,
        pbData: DPAPI_ENTROPY.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();

    // SAFETY: input and entropy point to valid slices; output allocated by DPAPI is copied then
    // zeroed and released via LocalFree.
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            Some(&entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|error| format!("Windows DPAPI 解密主密钥失败: {error}"))?;
        let slice = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let plain = slice.to_vec();
        slice.fill(0);
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        Ok(plain)
    }
}

#[cfg(not(windows))]
fn local_kek_path() -> std::path::PathBuf {
    crate::infrastructure::paths::get()
        .data
        .join(".vault_os_key")
}

#[cfg(not(windows))]
fn load_or_create_local_kek() -> Result<zeroize::Zeroizing<[u8; 32]>, String> {
    use std::fs;
    let path = local_kek_path();
    if path.exists() {
        let raw = fs::read(&path).map_err(|error| format!("读取本机保护密钥失败: {error}"))?;
        if raw.len() != 32 {
            return Err("本机保护密钥文件格式无效".to_owned());
        }
        let mut key = zeroize::Zeroizing::new([0u8; 32]);
        key.copy_from_slice(&raw);
        return Ok(key);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("创建密钥目录失败: {error}"))?;
    }
    let key = zeroize::Zeroizing::new(super::cipher::random_bytes::<32>());
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    use std::io::Write;
    let mut file = options
        .open(&path)
        .map_err(|error| format!("创建本机保护密钥失败: {error}"))?;
    file.write_all(key.as_ref())
        .map_err(|error| format!("写入本机保护密钥失败: {error}"))?;
    Ok(key)
}

#[cfg(not(windows))]
pub(super) fn protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    let kek = load_or_create_local_kek()?;
    super::cipher::encrypt_raw_bytes(&kek, plain)
}

#[cfg(not(windows))]
pub(super) fn unprotect(protected: &[u8]) -> Result<Vec<u8>, String> {
    let kek = load_or_create_local_kek()?;
    super::cipher::decrypt_raw_bytes(&kek, protected)
}
