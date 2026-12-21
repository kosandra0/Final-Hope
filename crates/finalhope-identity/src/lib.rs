//! Device identity: an Ed25519 signing key made and kept on this device.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use sha2::{Digest, Sha256, Sha512};
use zeroize::Zeroizing;

pub const PUBLIC_KEY_LENGTH: usize = 32;
pub const SIGNATURE_LENGTH: usize = 64;

const KEY_FILE: &str = "identity.key";
const MAX_KEY_FILE_BYTES: u64 = 16 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("the operating system could not provide secure random data")]
    Randomness,
    #[error("the identity key could not be protected or unlocked by the operating system")]
    Protection,
    #[error("the identity key file is damaged")]
    Damaged,
    #[error("an identity key already exists")]
    AlreadyExists,
    #[error("the identity key file could not be read or written")]
    Io(#[from] io::Error),
}

/// Seals secrets with a facility of the operating system.
pub trait KeyProtector: Send + Sync {
    fn protect(&self, secret: &[u8]) -> Result<Vec<u8>, IdentityError>;
    fn unprotect(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, IdentityError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PublicKey([u8; PUBLIC_KEY_LENGTH]);

impl PublicKey {
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let bytes: [u8; PUBLIC_KEY_LENGTH] = bytes.try_into().ok()?;
        let key = VerifyingKey::from_bytes(&bytes).ok()?;
        (!key.is_weak()).then_some(Self(bytes))
    }

    pub fn as_bytes(&self) -> &[u8; PUBLIC_KEY_LENGTH] {
        &self.0
    }

    pub fn verify(&self, message: &[u8], signature: &[u8]) -> bool {
        let Ok(signature) = Signature::from_slice(signature) else {
            return false;
        };
        VerifyingKey::from_bytes(&self.0)
            .is_ok_and(|key| key.verify_strict(message, &signature).is_ok())
    }

    /// Short code for telling identities apart on screen. It is too short to
    /// verify a person; verification will compare the full key.
    pub fn short_code(&self) -> String {
        Sha256::digest(self.0)[..8]
            .chunks(2)
            .map(|pair| format!("{:02X}{:02X}", pair[0], pair[1]))
            .collect::<Vec<_>>()
            .join("-")
    }
}

/// Sixty digits that two people can compare to rule out an impostor. Both
/// devices show the same number.
pub fn safety_number(one: &PublicKey, other: &PublicKey) -> String {
    let (first, second) = if one <= other {
        (one, other)
    } else {
        (other, one)
    };
    let mut hash = Sha512::new();
    hash.update(b"FINAL-HOPE safety number v1\0");
    hash.update(first.0);
    hash.update(second.0);
    hash.finalize()[..60]
        .chunks(5)
        .map(|part| {
            let value = part
                .iter()
                .fold(0u64, |value, byte| value << 8 | u64::from(*byte));
            format!("{:05}", value % 100_000)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Deliberately has no `Debug`, so the private key cannot be logged.
pub struct Identity(SigningKey);

impl Identity {
    pub fn generate() -> Result<Self, IdentityError> {
        let mut seed = Zeroizing::new([0u8; 32]);
        getrandom::fill(seed.as_mut_slice()).map_err(|_| IdentityError::Randomness)?;
        Ok(Self::from_seed(&seed))
    }

    pub fn from_seed(seed: &[u8; 32]) -> Self {
        Self(SigningKey::from_bytes(seed))
    }

    pub fn public_key(&self) -> PublicKey {
        PublicKey(self.0.verifying_key().to_bytes())
    }

    /// The private key itself, for a transport that proves the same identity.
    pub fn secret(&self) -> Zeroizing<[u8; 32]> {
        Zeroizing::new(self.0.to_bytes())
    }

    pub fn sign(&self, message: &[u8]) -> [u8; SIGNATURE_LENGTH] {
        self.0.sign(message).to_bytes()
    }

    /// A secret for local use, such as sealing stored data. Each purpose gets
    /// an unrelated key, and none of them reveals the identity key.
    pub fn derive_key(&self, purpose: &[u8]) -> Zeroizing<[u8; 32]> {
        let seed = Zeroizing::new(self.0.to_bytes());
        let mut key = Zeroizing::new([0; 32]);
        hkdf::Hkdf::<Sha256>::new(None, seed.as_slice())
            .expand(purpose, key.as_mut_slice())
            .expect("32 bytes is a valid HKDF length");
        key
    }
}

/// Keeps the sealed private key in its own file, outside the database.
pub struct KeyStore {
    path: PathBuf,
    protector: Box<dyn KeyProtector>,
}

impl KeyStore {
    pub fn new(directory: &Path, protector: Box<dyn KeyProtector>) -> Self {
        Self {
            path: directory.join(KEY_FILE),
            protector,
        }
    }

    pub fn load(&self) -> Result<Option<Identity>, IdentityError> {
        match fs::metadata(&self.path) {
            Ok(meta) if meta.len() > MAX_KEY_FILE_BYTES => return Err(IdentityError::Damaged),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        }
        let seed = self.protector.unprotect(&fs::read(&self.path)?)?;
        let seed: &[u8; 32] = seed
            .as_slice()
            .try_into()
            .map_err(|_| IdentityError::Damaged)?;
        Ok(Some(Identity::from_seed(seed)))
    }

    /// Creates the identity. Never replaces an existing key.
    pub fn create(&self) -> Result<Identity, IdentityError> {
        self.keep(Identity::generate()?)
    }

    /// Keeps an identity restored from a backup. Never replaces an existing key.
    pub fn import(&self, seed: &[u8; 32]) -> Result<Identity, IdentityError> {
        self.keep(Identity::from_seed(seed))
    }

    fn keep(&self, identity: Identity) -> Result<Identity, IdentityError> {
        if self.path.try_exists()? {
            return Err(IdentityError::AlreadyExists);
        }
        let sealed = self
            .protector
            .protect(Zeroizing::new(identity.0.to_bytes()).as_slice())?;
        // Finish the file under another name, so a crash cannot leave half a key.
        let temporary = self.path.with_extension("key.tmp");
        let mut file = fs::File::create(&temporary)?;
        file.write_all(&sealed)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, &self.path)?;
        Ok(identity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures_verify_only_for_the_signed_message_and_key() {
        let identity = Identity::generate().unwrap();
        let other = Identity::generate().unwrap();
        let signature = identity.sign(b"hello");
        assert!(identity.public_key().verify(b"hello", &signature));
        assert!(!identity.public_key().verify(b"hellp", &signature));
        assert!(!other.public_key().verify(b"hello", &signature));
        assert!(!identity.public_key().verify(b"hello", &signature[..63]));
    }

    #[test]
    fn matches_rfc_8032_test_1() {
        let seed = [
            0x9d, 0x61, 0xb1, 0x9d, 0xef, 0xfd, 0x5a, 0x60, 0xba, 0x84, 0x4a, 0xf4, 0x92, 0xec,
            0x2c, 0xc4, 0x44, 0x49, 0xc5, 0x69, 0x7b, 0x32, 0x69, 0x19, 0x70, 0x3b, 0xac, 0x03,
            0x1c, 0xae, 0x7f, 0x60,
        ];
        let public = [
            0xd7, 0x5a, 0x98, 0x01, 0x82, 0xb1, 0x0a, 0xb7, 0xd5, 0x4b, 0xfe, 0xd3, 0xc9, 0x64,
            0x07, 0x3a, 0x0e, 0xe1, 0x72, 0xf3, 0xda, 0xa6, 0x23, 0x25, 0xaf, 0x02, 0x1a, 0x68,
            0xf7, 0x07, 0x51, 0x1a,
        ];
        assert_eq!(Identity::from_seed(&seed).public_key().as_bytes(), &public);
    }

    #[test]
    fn derived_keys_differ_by_purpose_and_identity() {
        let one = Identity::from_seed(&[1; 32]);
        assert_eq!(one.derive_key(b"a"), one.derive_key(b"a"));
        assert_ne!(one.derive_key(b"a"), one.derive_key(b"b"));
        assert_ne!(
            one.derive_key(b"a"),
            Identity::from_seed(&[2; 32]).derive_key(b"a")
        );
        assert_ne!(one.derive_key(b"a").as_slice(), [1; 32]);
    }

    #[test]
    fn both_sides_see_the_same_safety_number() {
        let [a, b, c] = [1, 2, 3].map(|n| Identity::from_seed(&[n; 32]).public_key());
        let number = safety_number(&a, &b);
        assert_eq!(number, safety_number(&b, &a));
        assert_ne!(number, safety_number(&a, &c));
        assert_eq!(number.len(), 12 * 5 + 11);
        assert!(number.chars().all(|c| c.is_ascii_digit() || c == ' '));
    }

    #[test]
    fn rejects_bad_public_keys() {
        assert!(PublicKey::from_bytes(&[0; 31]).is_none());
        assert!(PublicKey::from_bytes(&[0; 32]).is_none(), "small-order key");
    }
}
