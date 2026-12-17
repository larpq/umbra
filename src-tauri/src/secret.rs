//! Cookie encryption with Windows DPAPI. The encrypted blob can only be
//! decrypted by the same Windows user on the same PC, and it never leaves
//! the machine.

use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine};

#[cfg(windows)]
mod imp {
    use anyhow::{anyhow, Result};
    use windows_sys::Win32::Foundation::{LocalFree, HLOCAL};
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    const ENTROPY: &[u8] = b"umbra-launcher/v1";

    fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        }
    }

    pub fn protect(plain: &[u8]) -> Result<Vec<u8>> {
        let input = blob(plain);
        let entropy = blob(ENTROPY);
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = unsafe {
            CryptProtectData(
                &input,
                std::ptr::null(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(anyhow!("Windows could not encrypt the cookie"));
        }
        let v = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() };
        unsafe { LocalFree(out.pbData as HLOCAL) };
        Ok(v)
    }

    pub fn unprotect(enc: &[u8]) -> Result<Vec<u8>> {
        let input = blob(enc);
        let entropy = blob(ENTROPY);
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(anyhow!(
                "Could not decrypt this account. It was saved by another Windows user or PC; sign in again."
            ));
        }
        let v = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() };
        unsafe { LocalFree(out.pbData as HLOCAL) };
        Ok(v)
    }
}

#[cfg(not(windows))]
mod imp {
    use anyhow::{anyhow, Result};
    // Umbra is a Windows app. Refuse to store cookies anywhere we can't
    // encrypt them properly.
    pub fn protect(_: &[u8]) -> Result<Vec<u8>> {
        Err(anyhow!("Saving accounts is only supported on Windows"))
    }
    pub fn unprotect(_: &[u8]) -> Result<Vec<u8>> {
        Err(anyhow!("Saving accounts is only supported on Windows"))
    }
}

pub fn encrypt(cookie: &str) -> Result<String> {
    Ok(B64.encode(imp::protect(cookie.as_bytes())?))
}

pub fn decrypt(stored: &str) -> Result<String> {
    let raw = B64.decode(stored).map_err(|_| anyhow!("Stored account data is damaged"))?;
    String::from_utf8(imp::unprotect(&raw)?).map_err(|_| anyhow!("Stored account data is damaged"))
}
