//! End-to-end encryption between two people (ADR-0008) and sealing of data
//! stored on this device (ADR-0011).
//!
//! Olm, through `vodozemac`, encrypts messages. Nothing here keeps state in
//! memory: callers store the returned bytes in the same step as the message.

use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use finalhope_identity::{Identity, PublicKey};
use prost::Message;
use serde::{Serialize, de::DeserializeOwned};
use vodozemac::{
    Curve25519PublicKey,
    olm::{self, OlmMessage, SessionConfig},
};
use zeroize::Zeroizing;

const BUNDLE_CONTEXT: &[u8] = b"FINAL-HOPE prekeys v1\0";
const NONCE_BYTES: usize = 24;
pub const MAX_BUNDLE_BYTES: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum E2eeError {
    #[error("the message could not be decrypted")]
    Undecryptable,
    #[error("the other device's keys are not valid")]
    BadKeys,
    #[error("stored data could not be opened")]
    Damaged,
    #[error("secure random data is unavailable")]
    Randomness,
}

/// Seals values before they are written to the database.
pub struct Vault(XChaCha20Poly1305);

impl Vault {
    pub fn new(key: &[u8; 32]) -> Self {
        Self(XChaCha20Poly1305::new(key.into()))
    }

    /// `place` names the row the value belongs to, so a sealed value that was
    /// copied to another row does not open.
    pub fn seal(&self, place: &[u8], plain: &[u8]) -> Result<Vec<u8>, E2eeError> {
        let mut nonce = [0; NONCE_BYTES];
        getrandom::fill(&mut nonce).map_err(|_| E2eeError::Randomness)?;
        let payload = Payload {
            msg: plain,
            aad: place,
        };
        let sealed = self
            .0
            .encrypt(&XNonce::from(nonce), payload)
            .map_err(|_| E2eeError::Damaged)?;
        Ok([nonce.as_slice(), &sealed].concat())
    }

    pub fn open(&self, place: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, E2eeError> {
        let (nonce, msg) = sealed
            .split_first_chunk::<NONCE_BYTES>()
            .ok_or(E2eeError::Damaged)?;
        self.0
            .decrypt(&XNonce::from(*nonce), Payload { msg, aad: place })
            .map(Zeroizing::new)
            .map_err(|_| E2eeError::Damaged)
    }
}

/// Public keys another device needs to start an encrypted session with us.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bundle {
    identity_key: Curve25519PublicKey,
    session_key: Curve25519PublicKey,
}

#[derive(Clone, PartialEq, Message)]
struct WireBundle {
    #[prost(bytes = "vec", tag = "1")]
    identity_key: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    session_key: Vec<u8>,
    #[prost(bytes = "vec", tag = "3")]
    signature: Vec<u8>,
}

fn bundle_input(identity_key: &[u8], session_key: &[u8]) -> Vec<u8> {
    [BUNDLE_CONTEXT, identity_key, session_key].concat()
}

impl Bundle {
    /// Accepts the keys only if `owner` signed them.
    pub fn decode(bytes: &[u8], owner: &PublicKey) -> Result<Self, E2eeError> {
        if bytes.len() > MAX_BUNDLE_BYTES {
            return Err(E2eeError::BadKeys);
        }
        let wire = WireBundle::decode(bytes).map_err(|_| E2eeError::BadKeys)?;
        let key = |bytes: &[u8]| {
            <[u8; 32]>::try_from(bytes)
                .map(Curve25519PublicKey::from_bytes)
                .map_err(|_| E2eeError::BadKeys)
        };
        let bundle = Self {
            identity_key: key(&wire.identity_key)?,
            session_key: key(&wire.session_key)?,
        };
        let input = bundle_input(&wire.identity_key, &wire.session_key);
        if !owner.verify(&input, &wire.signature) {
            return Err(E2eeError::BadKeys);
        }
        Ok(bundle)
    }
}

fn save(value: &impl Serialize) -> Result<Zeroizing<Vec<u8>>, E2eeError> {
    serde_json::to_vec(value)
        .map(Zeroizing::new)
        .map_err(|_| E2eeError::Damaged)
}

fn restore<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, E2eeError> {
    serde_json::from_slice(bytes).map_err(|_| E2eeError::Damaged)
}

/// This device's long-term encryption keys. `save` returns secrets: seal them.
pub struct Account(olm::Account);

impl Account {
    pub fn generate() -> Self {
        let mut account = olm::Account::new();
        account.generate_fallback_key();
        Self(account)
    }

    pub fn restore(bytes: &[u8]) -> Result<Self, E2eeError> {
        restore(bytes).map(|pickle| Self(olm::Account::from_pickle(pickle)))
    }

    pub fn save(&self) -> Result<Zeroizing<Vec<u8>>, E2eeError> {
        save(&self.0.pickle())
    }

    /// Replaces the key that starts sessions. The previous one still works
    /// until the next rotation.
    pub fn rotate(&mut self) {
        self.0.generate_fallback_key();
    }

    pub fn bundle(&self, identity: &Identity) -> Result<Vec<u8>, E2eeError> {
        // Never marked as published, so the current key is always listed here.
        let session_key = *self
            .0
            .fallback_key()
            .values()
            .next()
            .ok_or(E2eeError::Damaged)?;
        let identity_key = self.0.curve25519_key();
        let input = bundle_input(identity_key.as_bytes(), session_key.as_bytes());
        Ok(WireBundle {
            identity_key: identity_key.to_vec(),
            session_key: session_key.to_vec(),
            signature: identity.sign(&input).to_vec(),
        }
        .encode_to_vec())
    }

    pub fn start_session(&self, peer: &Bundle) -> Result<Session, E2eeError> {
        self.0
            .create_outbound_session(
                SessionConfig::version_1(),
                peer.identity_key,
                peer.session_key,
            )
            .map(Session)
            .map_err(|_| E2eeError::BadKeys)
    }

    /// Accepts the first message of a session the other side started.
    pub fn accept_session(
        &mut self,
        peer: &Bundle,
        ciphertext: &[u8],
    ) -> Result<(Session, Zeroizing<Vec<u8>>), E2eeError> {
        let OlmMessage::PreKey(first) = parse(ciphertext)? else {
            return Err(E2eeError::Undecryptable);
        };
        let accepted = self
            .0
            .create_inbound_session(SessionConfig::version_1(), peer.identity_key, &first)
            .map_err(|_| E2eeError::Undecryptable)?;
        Ok((
            Session(accepted.session),
            Zeroizing::new(accepted.plaintext),
        ))
    }
}

/// A ratcheting session with one device. `save` returns secrets: seal them.
pub struct Session(olm::Session);

impl Session {
    pub fn restore(bytes: &[u8]) -> Result<Self, E2eeError> {
        restore(bytes).map(|pickle| Self(olm::Session::from_pickle(pickle)))
    }

    pub fn save(&self) -> Result<Zeroizing<Vec<u8>>, E2eeError> {
        save(&self.0.pickle())
    }

    pub fn id(&self) -> String {
        self.0.session_id()
    }

    pub fn encrypt(&mut self, plain: &[u8]) -> Result<Vec<u8>, E2eeError> {
        let message = self.0.encrypt(plain).map_err(|_| E2eeError::BadKeys)?;
        let (kind, body) = message.to_parts();
        Ok([&[kind as u8], body.as_slice()].concat())
    }

    pub fn decrypt(&mut self, ciphertext: &[u8]) -> Result<Zeroizing<Vec<u8>>, E2eeError> {
        self.0
            .decrypt(&parse(ciphertext)?)
            .map(Zeroizing::new)
            .map_err(|_| E2eeError::Undecryptable)
    }
}

fn parse(ciphertext: &[u8]) -> Result<OlmMessage, E2eeError> {
    let (kind, body) = ciphertext.split_first().ok_or(E2eeError::Undecryptable)?;
    OlmMessage::from_parts(usize::from(*kind), body).map_err(|_| E2eeError::Undecryptable)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Person {
        identity: Identity,
        account: Account,
    }

    impl Person {
        fn new(seed: u8) -> Self {
            Self {
                identity: Identity::from_seed(&[seed; 32]),
                account: Account::generate(),
            }
        }

        fn bundle(&self) -> Bundle {
            let bytes = self.account.bundle(&self.identity).unwrap();
            assert!(bytes.len() <= MAX_BUNDLE_BYTES);
            Bundle::decode(&bytes, &self.identity.public_key()).unwrap()
        }
    }

    #[test]
    fn a_conversation_survives_saving_and_restoring() {
        let (alice, mut bob) = (Person::new(1), Person::new(2));
        let mut outgoing = alice.account.start_session(&bob.bundle()).unwrap();
        let first = outgoing.encrypt(b"hello").unwrap();
        assert!(!first.windows(5).any(|part| part == b"hello"));
        bob.account = Account::restore(&bob.account.save().unwrap()).unwrap();
        let (mut incoming, plain) = bob.account.accept_session(&alice.bundle(), &first).unwrap();
        assert_eq!(plain.as_slice(), b"hello");
        for turn in 0..20u8 {
            outgoing = Session::restore(&outgoing.save().unwrap()).unwrap();
            incoming = Session::restore(&incoming.save().unwrap()).unwrap();
            let reply = incoming.encrypt(&[turn]).unwrap();
            assert_eq!(outgoing.decrypt(&reply).unwrap().as_slice(), [turn]);
            assert!(outgoing.decrypt(&reply).is_err(), "replayed message");
            let back = outgoing.encrypt(&[turn, 1]).unwrap();
            assert_eq!(incoming.decrypt(&back).unwrap().as_slice(), [turn, 1]);
        }
        assert_eq!(outgoing.id(), incoming.id());
    }

    #[test]
    fn out_of_order_messages_open_and_changed_ones_do_not() {
        let (alice, mut bob) = (Person::new(1), Person::new(2));
        let mut outgoing = alice.account.start_session(&bob.bundle()).unwrap();
        let sent: Vec<_> = (0..4u8).map(|n| outgoing.encrypt(&[n]).unwrap()).collect();
        let (mut incoming, plain) = bob
            .account
            .accept_session(&alice.bundle(), &sent[2])
            .unwrap();
        assert_eq!(plain.as_slice(), [2]);
        let mut changed = sent[0].clone();
        *changed.last_mut().unwrap() ^= 1;
        assert!(incoming.decrypt(&changed).is_err());
        for n in [3, 0, 1] {
            assert_eq!(incoming.decrypt(&sent[n]).unwrap().as_slice(), [n as u8]);
        }
    }

    #[test]
    fn a_relay_or_impostor_cannot_open_or_swap_keys() {
        let (alice, bob, mut eve) = (Person::new(1), Person::new(2), Person::new(3));
        let mut session = alice.account.start_session(&bob.bundle()).unwrap();
        let sent = session.encrypt(b"secret").unwrap();
        assert!(eve.account.accept_session(&alice.bundle(), &sent).is_err());
        let eves = eve.account.bundle(&eve.identity).unwrap();
        assert_eq!(
            Bundle::decode(&eves, &bob.identity.public_key()),
            Err(E2eeError::BadKeys)
        );
        for input in [&[][..], &[0], &[1, 2, 3], &[9; 40]] {
            assert!(session.decrypt(input).is_err());
            assert!(Bundle::decode(input, &bob.identity.public_key()).is_err());
        }
    }

    #[test]
    fn one_rotation_keeps_old_keys_usable_and_two_do_not() {
        let (alice, mut bob) = (Person::new(1), Person::new(2));
        let old = bob.bundle();
        let first = |bundle: &Bundle| {
            let mut session = alice.account.start_session(bundle).unwrap();
            session.encrypt(b"x").unwrap()
        };
        bob.account.rotate();
        assert_ne!(bob.bundle(), old);
        assert!(
            bob.account
                .accept_session(&alice.bundle(), &first(&old))
                .is_ok()
        );
        bob.account.rotate();
        assert!(
            bob.account
                .accept_session(&alice.bundle(), &first(&old))
                .is_err()
        );
    }

    #[test]
    fn sealed_values_open_only_unchanged_in_their_own_place() {
        let vault = Vault::new(&[7; 32]);
        let sealed = vault.seal(b"row 1", b"private").unwrap();
        assert_ne!(sealed, vault.seal(b"row 1", b"private").unwrap());
        assert_eq!(
            vault.open(b"row 1", &sealed).unwrap().as_slice(),
            b"private"
        );
        assert!(vault.open(b"row 2", &sealed).is_err());
        assert!(Vault::new(&[8; 32]).open(b"row 1", &sealed).is_err());
        for index in 0..sealed.len() {
            let mut changed = sealed.clone();
            changed[index] ^= 1;
            assert!(vault.open(b"row 1", &changed).is_err());
        }
        assert!(vault.open(b"row 1", &[0; 5]).is_err());
    }
}
