//! Encrypted backup of the identity key and the database (ADR-0036).
//! The person chooses the passphrase and where the file goes. Nothing is uploaded.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use zeroize::Zeroizing;

use crate::CoreError;

const MAGIC: &[u8] = b"FINAL-HOPE backup\n";
const FORMAT: u8 = 1;
const SALT: usize = 16;
const NONCE: usize = 24;
const HEADER: usize = MAGIC.len() + 1 + 4 + 4 + SALT + NONCE;
const SEED: usize = 32;
/// Argon2id memory in KiB and passes. Slow on purpose, but fine for old phones.
const MEMORY_KIB: u32 = 64 * 1024;
const PASSES: u32 = 3;
/// Limits for files made elsewhere, so a crafted file can't use all memory.
const MOST_MEMORY_KIB: u32 = 256 * 1024;
const MOST_PASSES: u32 = 10;
pub const MOST_BACKUP_BYTES: usize = 512 * 1024 * 1024;
pub const LEAST_PASSPHRASE_CHARS: usize = 12;

/// What a backup holds once opened.
pub struct Opened {
    pub seed: Zeroizing<[u8; SEED]>,
    pub database: Zeroizing<Vec<u8>>,
}

pub fn seal(passphrase: &str, seed: &[u8; SEED], database: &[u8]) -> Result<Vec<u8>, CoreError> {
    if passphrase.chars().count() < LEAST_PASSPHRASE_CHARS {
        return Err(CoreError::BackupPassphraseShort);
    }
    let mut salt = [0u8; SALT];
    let mut nonce = [0u8; NONCE];
    getrandom::fill(&mut salt).map_err(|_| CoreError::BackupRandomness)?;
    getrandom::fill(&mut nonce).map_err(|_| CoreError::BackupRandomness)?;
    let mut file = Vec::with_capacity(HEADER + SEED + database.len() + 16);
    file.extend_from_slice(MAGIC);
    file.push(FORMAT);
    file.extend_from_slice(&MEMORY_KIB.to_le_bytes());
    file.extend_from_slice(&PASSES.to_le_bytes());
    file.extend_from_slice(&salt);
    file.extend_from_slice(&nonce);
    let key = derive(passphrase, &salt, MEMORY_KIB, PASSES)?;
    let mut plain = Zeroizing::new(Vec::with_capacity(SEED + database.len()));
    plain.extend_from_slice(seed);
    plain.extend_from_slice(database);
    let sealed = XChaCha20Poly1305::new((&*key).into())
        .encrypt(
            &XNonce::from(nonce),
            Payload { msg: &plain, aad: &file },
        )
        .map_err(|_| CoreError::BackupDamaged)?;
    file.extend_from_slice(&sealed);
    Ok(file)
}

pub fn open(passphrase: &str, file: &[u8]) -> Result<Opened, CoreError> {
    if file.len() > MOST_BACKUP_BYTES {
        return Err(CoreError::BackupDamaged);
    }
    if file.len() < MAGIC.len() + 1 || &file[..MAGIC.len()] != MAGIC {
        return Err(CoreError::BackupNotOne);
    }
    if file[MAGIC.len()] != FORMAT {
        return Err(if file[MAGIC.len()] > FORMAT {
            CoreError::BackupNewer
        } else {
            CoreError::BackupDamaged
        });
    }
    if file.len() < HEADER + SEED + 16 {
        return Err(CoreError::BackupDamaged);
    }
    let number = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().expect("4 bytes"));
    let memory = number(MAGIC.len() + 1);
    let passes = number(MAGIC.len() + 5);
    if !(8..=MOST_MEMORY_KIB).contains(&memory) || !(1..=MOST_PASSES).contains(&passes) {
        return Err(CoreError::BackupDamaged);
    }
    let salt = &file[MAGIC.len() + 9..MAGIC.len() + 9 + SALT];
    let nonce = &file[MAGIC.len() + 9 + SALT..HEADER];
    let key = derive(passphrase, salt, memory, passes)?;
    let plain = Zeroizing::new(
        XChaCha20Poly1305::new((&*key).into())
            .decrypt(
                &XNonce::try_from(nonce).map_err(|_| CoreError::BackupDamaged)?,
                Payload {
                    msg: &file[HEADER..],
                    aad: &file[..HEADER],
                },
            )
            // A wrong passphrase and a changed file look the same here.
            .map_err(|_| CoreError::BackupWrong)?,
    );
    let mut seed = Zeroizing::new([0u8; SEED]);
    seed.copy_from_slice(&plain[..SEED]);
    Ok(Opened {
        seed,
        database: Zeroizing::new(plain[SEED..].to_vec()),
    })
}

fn derive(passphrase: &str, salt: &[u8], memory: u32, passes: u32) -> Result<Zeroizing<[u8; 32]>, CoreError> {
    let params = Params::new(memory, passes, 1, Some(32)).map_err(|_| CoreError::BackupDamaged)?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(passphrase.as_bytes(), salt, key.as_mut_slice())
        .map_err(|_| CoreError::BackupDamaged)?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORDS: &str = "river lamp seven doors";

    #[test]
    fn a_backup_opens_with_its_passphrase_only() {
        let file = seal(WORDS, &[7; SEED], b"database").unwrap();
        let opened = open(WORDS, &file).unwrap();
        assert_eq!(*opened.seed, [7; SEED]);
        assert_eq!(opened.database.as_slice(), b"database");
        assert!(matches!(open("river lamp seven doorz", &file), Err(CoreError::BackupWrong)));
    }

    #[test]
    fn short_passphrases_are_refused() {
        assert!(matches!(seal("short words", &[1; SEED], b""), Err(CoreError::BackupPassphraseShort)));
    }

    #[test]
    fn changed_cut_and_foreign_files_are_refused() {
        let file = seal(WORDS, &[2; SEED], b"some data").unwrap();
        for at in [MAGIC.len() + 9, HEADER - 1, HEADER, file.len() - 1] {
            let mut changed = file.clone();
            changed[at] ^= 1;
            assert!(open(WORDS, &changed).is_err(), "changed byte {at}");
        }
        assert!(matches!(open(WORDS, &file[..file.len() - 5]), Err(CoreError::BackupWrong)));
        assert!(matches!(open(WORDS, &file[..HEADER]), Err(CoreError::BackupDamaged)));
        assert!(matches!(open(WORDS, b"PNG and more"), Err(CoreError::BackupNotOne)));
        let mut newer = file.clone();
        newer[MAGIC.len()] = FORMAT + 1;
        assert!(matches!(open(WORDS, &newer), Err(CoreError::BackupNewer)));
        let mut greedy = file;
        greedy[MAGIC.len() + 1..MAGIC.len() + 5].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(open(WORDS, &greedy), Err(CoreError::BackupDamaged)));
    }
}
