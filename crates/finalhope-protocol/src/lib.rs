//! Transport-independent message envelope, version 1 (ADR-0005, ADR-0006).
//!
//! The signature covers the exact `signed` bytes. Relays pass those bytes on
//! unchanged and may only lower `hop_limit`, which sits outside the signature.

pub mod packet;

use finalhope_identity::{Identity, PublicKey};
use prost::Message;

pub const PROTOCOL_VERSION: u32 = 1;
pub const MAX_ENVELOPE_BYTES: usize = 64 * 1024;
pub const MAX_HOPS: u32 = 8;
pub const MAX_LIFETIME_MS: u64 = 7 * 24 * 60 * 60 * 1000;
pub const CLOCK_TOLERANCE_MS: u64 = 5 * 60 * 1000;

const SIGNING_CONTEXT: &[u8] = b"FINAL-HOPE envelope v1\0";

pub type Id = [u8; 16];

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EnvelopeError {
    #[error("envelope is larger than allowed")]
    TooLarge,
    #[error("envelope is malformed")]
    Malformed,
    #[error("unsupported protocol version")]
    UnsupportedVersion,
    #[error("unknown message kind")]
    UnknownKind,
    #[error("unknown encryption profile")]
    UnknownCipherSuite,
    #[error("this kind of message must be encrypted")]
    EncryptionRequired,
    #[error("invalid lifetime")]
    InvalidLifetime,
    #[error("invalid hop budget")]
    InvalidHops,
    #[error("signature is not valid")]
    BadSignature,
    #[error("no hops left")]
    HopsExhausted,
    #[error("secure random data is unavailable")]
    Randomness,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text = 1,
    DeliveryAck = 2,
    EmergencySos = 3,
}

impl Kind {
    fn from_wire(value: u32) -> Result<Self, EnvelopeError> {
        match value {
            1 => Ok(Self::Text),
            2 => Ok(Self::DeliveryAck),
            3 => Ok(Self::EmergencySos),
            _ => Err(EnvelopeError::UnknownKind),
        }
    }

    fn may_be_unencrypted(self) -> bool {
        matches!(self, Self::EmergencySos)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CipherSuite {
    /// Signed but readable by anyone. Only for public emergency events.
    None = 0,
    /// The one-to-one profile of ADR-0008. The payload is opaque here.
    OneToOneV1 = 1,
}

impl CipherSuite {
    fn from_wire(value: u32) -> Result<Self, EnvelopeError> {
        match value {
            0 => Ok(Self::None),
            1 => Ok(Self::OneToOneV1),
            _ => Err(EnvelopeError::UnknownCipherSuite),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Body {
    pub message_id: Id,
    pub conversation_id: Id,
    pub sender: PublicKey,
    /// `None` only for a public emergency event.
    pub recipient: Option<PublicKey>,
    pub created_at_ms: u64,
    pub expires_at_ms: u64,
    pub kind: Kind,
    pub max_hops: u32,
    pub cipher_suite: CipherSuite,
    pub payload: Vec<u8>,
}

/// An envelope whose signature and fields have been checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Envelope {
    body: Body,
    hop_limit: u32,
    signed: Vec<u8>,
    signature: Vec<u8>,
}

#[derive(Clone, PartialEq, Message)]
struct WireEnvelope {
    #[prost(uint32, tag = "1")]
    hop_limit: u32,
    #[prost(bytes = "vec", tag = "2")]
    signed: Vec<u8>,
    #[prost(bytes = "vec", tag = "3")]
    signature: Vec<u8>,
}

#[derive(Clone, PartialEq, Message)]
struct WireBody {
    #[prost(uint32, tag = "1")]
    protocol_version: u32,
    #[prost(bytes = "vec", tag = "2")]
    message_id: Vec<u8>,
    #[prost(bytes = "vec", tag = "3")]
    conversation_id: Vec<u8>,
    #[prost(bytes = "vec", tag = "4")]
    sender: Vec<u8>,
    #[prost(bytes = "vec", tag = "5")]
    recipient: Vec<u8>,
    #[prost(uint64, tag = "6")]
    created_at_ms: u64,
    #[prost(uint64, tag = "7")]
    expires_at_ms: u64,
    #[prost(uint32, tag = "8")]
    kind: u32,
    #[prost(uint32, tag = "9")]
    max_hops: u32,
    #[prost(uint32, tag = "10")]
    cipher_suite: u32,
    #[prost(bytes = "vec", tag = "11")]
    payload: Vec<u8>,
}

pub fn random_id() -> Result<Id, EnvelopeError> {
    let mut id = [0; 16];
    getrandom::fill(&mut id).map_err(|_| EnvelopeError::Randomness)?;
    Ok(id)
}

impl Body {
    fn check(&self) -> Result<(), EnvelopeError> {
        if self.cipher_suite == CipherSuite::None && !self.kind.may_be_unencrypted() {
            return Err(EnvelopeError::EncryptionRequired);
        }
        if self.recipient.is_none() && !self.kind.may_be_unencrypted() {
            return Err(EnvelopeError::Malformed);
        }
        match self.expires_at_ms.checked_sub(self.created_at_ms) {
            Some(lifetime) if (1..=MAX_LIFETIME_MS).contains(&lifetime) => {}
            _ => return Err(EnvelopeError::InvalidLifetime),
        }
        if self.max_hops > MAX_HOPS {
            return Err(EnvelopeError::InvalidHops);
        }
        Ok(())
    }

    fn to_wire(&self) -> WireBody {
        WireBody {
            protocol_version: PROTOCOL_VERSION,
            message_id: self.message_id.to_vec(),
            conversation_id: self.conversation_id.to_vec(),
            sender: self.sender.as_bytes().to_vec(),
            recipient: self
                .recipient
                .map(|key| key.as_bytes().to_vec())
                .unwrap_or_default(),
            created_at_ms: self.created_at_ms,
            expires_at_ms: self.expires_at_ms,
            kind: self.kind as u32,
            max_hops: self.max_hops,
            cipher_suite: self.cipher_suite as u32,
            payload: self.payload.clone(),
        }
    }

    fn from_wire(wire: WireBody) -> Result<Self, EnvelopeError> {
        if wire.protocol_version != PROTOCOL_VERSION {
            return Err(EnvelopeError::UnsupportedVersion);
        }
        let id = |bytes: Vec<u8>| Id::try_from(bytes).map_err(|_| EnvelopeError::Malformed);
        let key = |bytes: &[u8]| PublicKey::from_bytes(bytes).ok_or(EnvelopeError::Malformed);
        let body = Self {
            message_id: id(wire.message_id)?,
            conversation_id: id(wire.conversation_id)?,
            sender: key(&wire.sender)?,
            recipient: if wire.recipient.is_empty() {
                None
            } else {
                Some(key(&wire.recipient)?)
            },
            created_at_ms: wire.created_at_ms,
            expires_at_ms: wire.expires_at_ms,
            kind: Kind::from_wire(wire.kind)?,
            max_hops: wire.max_hops,
            cipher_suite: CipherSuite::from_wire(wire.cipher_suite)?,
            payload: wire.payload,
        };
        body.check()?;
        Ok(body)
    }
}

fn signing_input(signed: &[u8]) -> Vec<u8> {
    [SIGNING_CONTEXT, signed].concat()
}

impl Envelope {
    pub fn seal(body: Body, identity: &Identity) -> Result<Self, EnvelopeError> {
        if body.sender != identity.public_key() {
            return Err(EnvelopeError::BadSignature);
        }
        body.check()?;
        let signed = body.to_wire().encode_to_vec();
        let envelope = Self {
            hop_limit: body.max_hops,
            signature: identity.sign(&signing_input(&signed)).to_vec(),
            signed,
            body,
        };
        if envelope.encode().len() > MAX_ENVELOPE_BYTES {
            return Err(EnvelopeError::TooLarge);
        }
        Ok(envelope)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, EnvelopeError> {
        if bytes.len() > MAX_ENVELOPE_BYTES {
            return Err(EnvelopeError::TooLarge);
        }
        let wire = WireEnvelope::decode(bytes).map_err(|_| EnvelopeError::Malformed)?;
        let body =
            WireBody::decode(wire.signed.as_slice()).map_err(|_| EnvelopeError::Malformed)?;
        let body = Body::from_wire(body)?;
        if wire.hop_limit > body.max_hops {
            return Err(EnvelopeError::InvalidHops);
        }
        if !body
            .sender
            .verify(&signing_input(&wire.signed), &wire.signature)
        {
            return Err(EnvelopeError::BadSignature);
        }
        Ok(Self {
            body,
            hop_limit: wire.hop_limit,
            signed: wire.signed,
            signature: wire.signature,
        })
    }

    pub fn encode(&self) -> Vec<u8> {
        WireEnvelope {
            hop_limit: self.hop_limit,
            signed: self.signed.clone(),
            signature: self.signature.clone(),
        }
        .encode_to_vec()
    }

    pub fn body(&self) -> &Body {
        &self.body
    }

    pub fn hop_limit(&self) -> u32 {
        self.hop_limit
    }

    pub fn is_expired(&self, now_ms: u64) -> bool {
        now_ms > self.body.expires_at_ms.saturating_add(CLOCK_TOLERANCE_MS)
    }

    /// The copy a relay may pass on, with one hop used.
    pub fn forwarded(&self) -> Result<Self, EnvelopeError> {
        let hop_limit = self
            .hop_limit
            .checked_sub(1)
            .ok_or(EnvelopeError::HopsExhausted)?;
        Ok(Self {
            hop_limit,
            ..self.clone()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VECTOR: &str = include_str!("../../../protocol/test-vectors/envelope-v1.hex");

    fn alice() -> Identity {
        Identity::from_seed(&[1; 32])
    }

    fn body() -> Body {
        Body {
            message_id: [0x11; 16],
            conversation_id: [0x22; 16],
            sender: alice().public_key(),
            recipient: Some(Identity::from_seed(&[2; 32]).public_key()),
            created_at_ms: 1_800_000_000_000,
            expires_at_ms: 1_800_000_600_000,
            kind: Kind::Text,
            max_hops: 3,
            cipher_suite: CipherSuite::OneToOneV1,
            payload: b"opaque ciphertext".to_vec(),
        }
    }

    /// Signs a raw body, bypassing the checks in `seal`.
    fn forge(change: impl FnOnce(&mut WireBody)) -> Result<Envelope, EnvelopeError> {
        let mut wire = body().to_wire();
        change(&mut wire);
        let signed = wire.encode_to_vec();
        let bytes = WireEnvelope {
            hop_limit: 0,
            signature: alice().sign(&signing_input(&signed)).to_vec(),
            signed,
        }
        .encode_to_vec();
        Envelope::decode(&bytes)
    }

    #[test]
    fn round_trips() {
        let envelope = Envelope::seal(body(), &alice()).unwrap();
        let decoded = Envelope::decode(&envelope.encode()).unwrap();
        assert_eq!(decoded, envelope);
        assert_eq!(decoded.body(), &body());
    }

    #[test]
    fn matches_the_shared_test_vector() {
        let bytes = Envelope::seal(body(), &alice()).unwrap().encode();
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, VECTOR.trim());
    }

    #[test]
    fn any_changed_byte_is_rejected_or_only_lowers_hops() {
        let envelope = Envelope::seal(body(), &alice()).unwrap();
        let bytes = envelope.encode();
        for index in 0..bytes.len() {
            for mask in [0x01, 0x80, 0xff] {
                let mut changed = bytes.clone();
                changed[index] ^= mask;
                if let Ok(decoded) = Envelope::decode(&changed) {
                    assert_eq!(decoded.body(), envelope.body());
                    assert!(decoded.hop_limit() <= envelope.hop_limit());
                }
            }
        }
    }

    #[test]
    fn truncated_and_random_input_never_panics() {
        let bytes = Envelope::seal(body(), &alice()).unwrap().encode();
        for end in 0..bytes.len() {
            assert!(Envelope::decode(&bytes[..end]).is_err());
        }
        for size in 0..512 {
            let mut noise = vec![0; size];
            getrandom::fill(&mut noise).unwrap();
            assert!(Envelope::decode(&noise).is_err());
        }
    }

    #[test]
    fn relays_lower_hops_and_keep_signed_bytes() {
        let original = Envelope::seal(body(), &alice()).unwrap();
        let mut hop = original.clone();
        for expected in [2, 1, 0] {
            hop = Envelope::decode(&hop.forwarded().unwrap().encode()).unwrap();
            assert_eq!(hop.hop_limit(), expected);
            assert_eq!(hop.signed, original.signed);
        }
        assert_eq!(hop.forwarded(), Err(EnvelopeError::HopsExhausted));
    }

    #[test]
    fn hops_cannot_exceed_the_signed_maximum() {
        let envelope = Envelope::seal(body(), &alice()).unwrap();
        let bytes = WireEnvelope {
            hop_limit: 4,
            signed: envelope.signed,
            signature: envelope.signature,
        }
        .encode_to_vec();
        assert_eq!(Envelope::decode(&bytes), Err(EnvelopeError::InvalidHops));
    }

    #[test]
    fn private_text_cannot_be_unencrypted() {
        let mut plain = body();
        plain.cipher_suite = CipherSuite::None;
        assert_eq!(
            Envelope::seal(plain, &alice()),
            Err(EnvelopeError::EncryptionRequired)
        );
        assert_eq!(
            forge(|b| b.cipher_suite = 0),
            Err(EnvelopeError::EncryptionRequired)
        );
    }

    #[test]
    fn validly_signed_but_invalid_fields_are_rejected() {
        assert!(forge(|_| {}).is_ok());
        use EnvelopeError::*;
        assert_eq!(forge(|b| b.protocol_version = 2), Err(UnsupportedVersion));
        assert_eq!(forge(|b| b.kind = 99), Err(UnknownKind));
        assert_eq!(forge(|b| b.cipher_suite = 99), Err(UnknownCipherSuite));
        assert_eq!(forge(|b| b.max_hops = MAX_HOPS + 1), Err(InvalidHops));
        assert_eq!(forge(|b| b.message_id = vec![1; 15]), Err(Malformed));
        assert_eq!(forge(|b| b.recipient.clear()), Err(Malformed));
        assert_eq!(
            forge(|b| b.expires_at_ms = b.created_at_ms),
            Err(InvalidLifetime)
        );
        assert_eq!(forge(|b| b.expires_at_ms = u64::MAX), Err(InvalidLifetime));
    }

    #[test]
    fn cannot_sign_as_someone_else_or_exceed_the_size_limit() {
        let mallory = Identity::from_seed(&[3; 32]);
        assert_eq!(
            Envelope::seal(body(), &mallory),
            Err(EnvelopeError::BadSignature)
        );
        let mut large = body();
        large.payload = vec![0; MAX_ENVELOPE_BYTES];
        assert_eq!(
            Envelope::seal(large, &alice()),
            Err(EnvelopeError::TooLarge)
        );
        assert_eq!(
            Envelope::decode(&vec![0; MAX_ENVELOPE_BYTES + 1]),
            Err(EnvelopeError::TooLarge)
        );
    }

    #[test]
    fn expiry_allows_for_clock_differences() {
        let envelope = Envelope::seal(body(), &alice()).unwrap();
        let limit = body().expires_at_ms + CLOCK_TOLERANCE_MS;
        assert!(!envelope.is_expired(limit));
        assert!(envelope.is_expired(limit + 1));
    }
}
