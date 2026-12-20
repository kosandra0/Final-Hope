//! Seals the identity key with Windows DPAPI, so only this Windows account
//! can unlock it. This does not defend against malware in the same account.
#![allow(unsafe_code)]

use std::ptr;

use finalhope_identity::{IdentityError, KeyProtector};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};
use zeroize::{Zeroize, Zeroizing};

/// Ties sealed data to this purpose. It is not a secret.
const PURPOSE: &[u8] = b"FINAL-HOPE identity key v1";

pub struct Protector;

impl KeyProtector for Protector {
    fn protect(&self, secret: &[u8]) -> Result<Vec<u8>, IdentityError> {
        run(secret, true).map(|sealed| sealed.to_vec())
    }

    fn unprotect(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, IdentityError> {
        run(sealed, false)
    }
}

fn blob(data: &[u8]) -> Result<CRYPT_INTEGER_BLOB, IdentityError> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(data.len()).map_err(|_| IdentityError::Protection)?,
        pbData: data.as_ptr().cast_mut(),
    })
}

fn run(data: &[u8], protect: bool) -> Result<Zeroizing<Vec<u8>>, IdentityError> {
    let input = blob(data)?;
    let purpose = blob(PURPOSE)?;
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };
    // SAFETY: `input` and `purpose` point to slices that outlive the call and
    // are only read. Optional arguments may be null. `output` is writable.
    let succeeded = unsafe {
        if protect {
            CryptProtectData(
                &input,
                ptr::null(),
                &purpose,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                &purpose,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    if succeeded == 0 || output.pbData.is_null() {
        return Err(IdentityError::Protection);
    }
    // SAFETY: on success Windows returns a buffer of `cbData` bytes that we own
    // and must release with `LocalFree`. It is not used after that.
    unsafe {
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = Zeroizing::new(bytes.to_vec());
        bytes.zeroize();
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seals_and_unlocks_and_rejects_changes() {
        let secret = [7u8; 32];
        let mut sealed = Protector.protect(&secret).unwrap();
        assert!(!sealed.windows(32).any(|part| part == secret));
        assert_eq!(Protector.unprotect(&sealed).unwrap().as_slice(), secret);
        let middle = sealed.len() / 2;
        sealed[middle] ^= 1;
        assert!(Protector.unprotect(&sealed).is_err());
        assert!(Protector.unprotect(b"").is_err());
    }
}
