//! App lock: a 4- or 6-digit PIN that the app asks for when it opens.
//!
//! It keeps people out of the app on a device that is already unlocked. It encrypts nothing:
//! the messages stay exactly as protected as before. Only a slow hash of the PIN is kept, and
//! wrong guesses make the next try wait longer, also across restarts.

use argon2::{Algorithm, Argon2, Params, Version};

use crate::{Core, CoreError, now_ms};

/// "<digits> <salt> <hash>", in hex. Empty or missing: no lock.
const LOCK: &str = "app_lock";
/// "<wrong tries in a row> <time of the last one>".
const TRIES: &str = "app_lock_tries";
const SALT: usize = 16;
/// Argon2id, about a quarter of a second on an old phone.
const MEMORY_KIB: u32 = 19 * 1024;
const PASSES: u32 = 2;
/// Wrong tries before the next one has to wait.
const FREE_TRIES: u32 = 5;
const FIRST_WAIT_MS: i64 = 30_000;

/// How long after the last wrong try the next one may come.
fn wait_after(wrong: u32) -> i64 {
    match wrong.checked_sub(FREE_TRIES) {
        None => 0,
        // 30 s, then twice as long each time, up to 32 minutes.
        Some(over) => FIRST_WAIT_MS << over.min(6),
    }
}

fn hash(pin: &str, salt: &[u8]) -> Result<[u8; 32], CoreError> {
    let params = Params::new(MEMORY_KIB, PASSES, 1, Some(32)).map_err(|_| CoreError::NotAllowed)?;
    let mut out = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(pin.as_bytes(), salt, &mut out)
        .map_err(|_| CoreError::NotAllowed)?;
    Ok(out)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len() / 2)
        .map(|n| u8::from_str_radix(&text[n * 2..n * 2 + 2], 16).ok())
        .collect()
}

struct Lock {
    digits: u8,
    salt: Vec<u8>,
    hash: Vec<u8>,
}

impl Core {
    fn lock(&self) -> Result<Option<Lock>, CoreError> {
        let Some(text) = self.storage.setting(LOCK)? else {
            return Ok(None);
        };
        let mut parts = text.split(' ');
        let (Some(digits), Some(salt), Some(hash)) = (parts.next(), parts.next(), parts.next()) else {
            return Ok(None);
        };
        Ok(match (digits.parse(), unhex(salt), unhex(hash)) {
            (Ok(digits), Some(salt), Some(hash)) => Some(Lock { digits, salt, hash }),
            _ => None,
        })
    }

    fn tries(&self) -> Result<(u32, i64), CoreError> {
        let text = self.storage.setting(TRIES)?.unwrap_or_default();
        let mut parts = text.split(' ').map(str::parse::<i64>);
        Ok(match (parts.next(), parts.next()) {
            (Some(Ok(wrong)), Some(Ok(at))) => (u32::try_from(wrong).unwrap_or(0), at),
            _ => (0, 0),
        })
    }

    /// The number of digits of the PIN, if the app is locked with one.
    pub fn app_lock_digits(&self) -> Result<Option<u8>, CoreError> {
        Ok(self.lock()?.map(|lock| lock.digits))
    }

    /// When the next try may come, after too many wrong ones. 0 means now.
    pub fn app_lock_retry_at_ms(&self) -> Result<i64, CoreError> {
        let (wrong, at) = self.tries()?;
        Ok(match wait_after(wrong) {
            0 => 0,
            wait => at + wait,
        })
    }

    /// Checks a PIN. Wrong tries are counted, and after a few the next one has to wait.
    pub fn unlock(&self, pin: &str) -> Result<(), CoreError> {
        let Some(lock) = self.lock()? else {
            return Ok(());
        };
        if now_ms() < self.app_lock_retry_at_ms()? {
            return Err(CoreError::PinWait);
        }
        if hash(pin, &lock.salt)?[..] == lock.hash[..] {
            self.storage.set_setting(TRIES, "")?;
            return Ok(());
        }
        let (wrong, _) = self.tries()?;
        self.storage
            .set_setting(TRIES, &format!("{} {}", wrong.saturating_add(1), now_ms()))?;
        Err(CoreError::PinWrong)
    }

    /// Turns the lock on, changes the PIN, or turns it off (`pin` is `None`).
    /// While a PIN is set, `current` has to be that PIN.
    pub fn set_app_lock(&self, current: Option<&str>, pin: Option<&str>) -> Result<(), CoreError> {
        if let Some(pin) = pin {
            let digits_only = pin.bytes().all(|byte| byte.is_ascii_digit());
            if !digits_only || !matches!(pin.len(), 4 | 6) {
                return Err(CoreError::PinInvalid);
            }
        }
        if self.lock()?.is_some() {
            self.unlock(current.ok_or(CoreError::PinWrong)?)?;
        }
        let Some(pin) = pin else {
            self.storage.set_setting(TRIES, "")?;
            return Ok(self.storage.set_setting(LOCK, "")?);
        };
        let mut salt = [0u8; SALT];
        getrandom::fill(&mut salt).map_err(|_| CoreError::BackupRandomness)?;
        let hash = hash(pin, &salt)?;
        let digits = pin.len();
        Ok(self
            .storage
            .set_setting(LOCK, &format!("{digits} {} {}", hex(&salt), hex(&hash)))?)
    }
}

#[cfg(test)]
mod tests {
    use finalhope_identity::{IdentityError, KeyProtector};
    use zeroize::Zeroizing;

    use super::*;

    struct Plain;

    impl KeyProtector for Plain {
        fn protect(&self, secret: &[u8]) -> Result<Vec<u8>, IdentityError> {
            Ok(secret.to_vec())
        }
        fn unprotect(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, IdentityError> {
            Ok(Zeroizing::new(sealed.to_vec()))
        }
    }

    fn reopen(folder: &tempfile::TempDir) -> Core {
        Core::open(folder.path(), Box::new(Plain)).unwrap()
    }

    fn core() -> (tempfile::TempDir, Core) {
        let folder = tempfile::tempdir().unwrap();
        let core = reopen(&folder);
        (folder, core)
    }

    #[test]
    fn the_app_lock_takes_only_its_own_pin() {
        let (_folder, core) = core();
        assert_eq!(core.app_lock_digits().unwrap(), None);
        core.unlock("0000").unwrap();
        for bad in ["123", "12345", "1234567", "12a4", "١٢٣٤", ""] {
            assert!(matches!(core.set_app_lock(None, Some(bad)), Err(CoreError::PinInvalid)), "{bad}");
        }
        core.set_app_lock(None, Some("2580")).unwrap();
        assert_eq!(core.app_lock_digits().unwrap(), Some(4));
        let stored = core.storage.setting(LOCK).unwrap().unwrap();
        assert!(!stored.contains("2580"), "only a hash is kept");
        assert!(matches!(core.unlock("2581"), Err(CoreError::PinWrong)));
        core.unlock("2580").unwrap();

        // Changing it or turning it off needs the PIN.
        assert!(matches!(core.set_app_lock(None, Some("135790")), Err(CoreError::PinWrong)));
        assert!(matches!(core.set_app_lock(Some("0000"), None), Err(CoreError::PinWrong)));
        core.set_app_lock(Some("2580"), Some("135790")).unwrap();
        assert_eq!(core.app_lock_digits().unwrap(), Some(6));
        core.unlock("135790").unwrap();
        core.set_app_lock(Some("135790"), None).unwrap();
        assert_eq!(core.app_lock_digits().unwrap(), None);
    }

    #[test]
    fn guessing_makes_the_next_try_wait_even_after_a_restart() {
        let (folder, core) = core();
        core.set_app_lock(None, Some("2580")).unwrap();
        for _ in 0..FREE_TRIES {
            assert!(matches!(core.unlock("1111"), Err(CoreError::PinWrong)));
        }
        assert!(core.app_lock_retry_at_ms().unwrap() > now_ms());
        // Even the right PIN waits now.
        assert!(matches!(core.unlock("2580"), Err(CoreError::PinWait)));
        drop(core);
        let core = reopen(&folder);
        assert!(matches!(core.unlock("2580"), Err(CoreError::PinWait)));
        assert_eq!(wait_after(FREE_TRIES - 1), 0);
        assert_eq!(wait_after(FREE_TRIES), 30_000);
        assert_eq!(wait_after(FREE_TRIES + 1), 60_000);
        assert_eq!(wait_after(u32::MAX), 30_000 << 6);
    }
}
