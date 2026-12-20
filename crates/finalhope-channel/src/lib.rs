//! Authenticated, encrypted link between two devices (ADR-0007).
//!
//! Noise XX over any byte stream. Each side proves its FINAL-HOPE identity by
//! signing its Noise key inside the encrypted handshake. This protects one link
//! only; messages carry their own end-to-end encryption.

use std::{
    io::{self, Read, Write},
    sync::Arc,
};

use finalhope_identity::{Identity, PUBLIC_KEY_LENGTH, PublicKey, SIGNATURE_LENGTH};
use snow::{Builder, HandshakeState, StatelessTransportState};

/// Both sides must use the same pattern and prologue, so another version fails
/// the handshake instead of being misread.
const PATTERN: &str = "Noise_XX_25519_ChaChaPoly_SHA256";
const PROLOGUE: &[u8] = b"FINAL-HOPE channel v1";
const BINDING_CONTEXT: &[u8] = b"FINAL-HOPE noise key v1\0";

/// One envelope of the largest size, with room for its wrapping.
pub const MAX_PACKET_BYTES: usize = 64 * 1024 + 256;
const MAX_NOISE_BYTES: usize = 65_535;
const TAG_BYTES: usize = 16;
const PROOF_BYTES: usize = PUBLIC_KEY_LENGTH + SIGNATURE_LENGTH;
const LAST: u8 = 0;
const MORE: u8 = 1;

#[derive(Debug, thiserror::Error)]
pub enum ChannelError {
    #[error("the link was closed or timed out")]
    Io(#[from] io::Error),
    #[error("the secure handshake or a frame was not valid")]
    Noise(#[from] snow::Error),
    #[error("the other device could not prove its identity")]
    BadIdentity,
    #[error("the packet is larger than allowed")]
    TooLarge,
    #[error("the frame is malformed")]
    Malformed,
}

pub struct Sender<W> {
    writer: W,
    state: Arc<StatelessTransportState>,
    nonce: u64,
}

pub struct Receiver<R> {
    reader: R,
    state: Arc<StatelessTransportState>,
    nonce: u64,
}

pub struct Channel<R, W> {
    pub peer: PublicKey,
    /// The same on both sides, and different for every channel.
    pub tag: Vec<u8>,
    pub sender: Sender<W>,
    pub receiver: Receiver<R>,
}

/// Runs the handshake. The caller must set time limits on the stream.
pub fn connect<R: Read, W: Write>(
    mut reader: R,
    mut writer: W,
    identity: &Identity,
    initiator: bool,
) -> Result<Channel<R, W>, ChannelError> {
    let builder = Builder::new(PATTERN.parse()?);
    let keys = builder.generate_keypair()?;
    let builder = builder
        .prologue(PROLOGUE)?
        .local_private_key(&keys.private)?;
    let proof = [
        identity.public_key().as_bytes().as_slice(),
        &identity.sign(&binding(&keys.public)),
    ]
    .concat();

    let (state, peer) = if initiator {
        let mut noise = builder.build_initiator()?;
        send_step(&mut noise, &mut writer, &[])?;
        let peer = check(&receive_step(&mut noise, &mut reader)?, &noise)?;
        send_step(&mut noise, &mut writer, &proof)?;
        (noise, peer)
    } else {
        let mut noise = builder.build_responder()?;
        if !receive_step(&mut noise, &mut reader)?.is_empty() {
            return Err(ChannelError::Malformed);
        }
        send_step(&mut noise, &mut writer, &proof)?;
        let peer = check(&receive_step(&mut noise, &mut reader)?, &noise)?;
        (noise, peer)
    };
    let tag = state.get_handshake_hash().to_vec();
    let state = Arc::new(state.into_stateless_transport_mode()?);
    Ok(Channel {
        peer,
        tag,
        sender: Sender {
            writer,
            state: Arc::clone(&state),
            nonce: 0,
        },
        receiver: Receiver {
            reader,
            state,
            nonce: 0,
        },
    })
}

fn binding(noise_key: &[u8]) -> Vec<u8> {
    [BINDING_CONTEXT, noise_key].concat()
}

fn check(proof: &[u8], noise: &HandshakeState) -> Result<PublicKey, ChannelError> {
    if proof.len() != PROOF_BYTES {
        return Err(ChannelError::BadIdentity);
    }
    let (key, signature) = proof.split_at(PUBLIC_KEY_LENGTH);
    let key = PublicKey::from_bytes(key).ok_or(ChannelError::BadIdentity)?;
    let noise_key = noise.get_remote_static().ok_or(ChannelError::BadIdentity)?;
    if key.verify(&binding(noise_key), signature) {
        Ok(key)
    } else {
        Err(ChannelError::BadIdentity)
    }
}

fn send_step(
    noise: &mut HandshakeState,
    writer: &mut impl Write,
    payload: &[u8],
) -> Result<(), ChannelError> {
    let mut message = [0; 512];
    let length = noise.write_message(payload, &mut message)?;
    write_frame(writer, &message[..length])
}

fn receive_step(
    noise: &mut HandshakeState,
    reader: &mut impl Read,
) -> Result<Vec<u8>, ChannelError> {
    let message = read_frame(reader, 512)?;
    let mut payload = vec![0; 512];
    let length = noise.read_message(&message, &mut payload)?;
    payload.truncate(length);
    Ok(payload)
}

fn write_frame(writer: &mut impl Write, frame: &[u8]) -> Result<(), ChannelError> {
    let length = u16::try_from(frame.len()).map_err(|_| ChannelError::TooLarge)?;
    // One write, so small frames travel in one packet.
    writer.write_all(&[&length.to_be_bytes(), frame].concat())?;
    writer.flush()?;
    Ok(())
}

fn read_frame(reader: &mut impl Read, limit: usize) -> Result<Vec<u8>, ChannelError> {
    let mut length = [0; 2];
    reader.read_exact(&mut length)?;
    let length = usize::from(u16::from_be_bytes(length));
    if length > limit {
        return Err(ChannelError::TooLarge);
    }
    let mut frame = vec![0; length];
    reader.read_exact(&mut frame)?;
    Ok(frame)
}

impl<W: Write> Sender<W> {
    pub fn send(&mut self, packet: &[u8]) -> Result<(), ChannelError> {
        if packet.is_empty() || packet.len() > MAX_PACKET_BYTES {
            return Err(ChannelError::TooLarge);
        }
        let mut parts = packet.chunks(MAX_NOISE_BYTES - TAG_BYTES - 1).peekable();
        while let Some(part) = parts.next() {
            let flag = if parts.peek().is_some() { MORE } else { LAST };
            let plain = [&[flag], part].concat();
            let mut frame = vec![0; plain.len() + TAG_BYTES];
            let length = self.state.write_message(self.nonce, &plain, &mut frame)?;
            self.nonce += 1;
            write_frame(&mut self.writer, &frame[..length])?;
        }
        Ok(())
    }
}

impl<R: Read> Receiver<R> {
    pub fn receive(&mut self) -> Result<Vec<u8>, ChannelError> {
        let mut packet = Vec::new();
        loop {
            let frame = read_frame(&mut self.reader, MAX_NOISE_BYTES)?;
            let mut plain = vec![0; frame.len()];
            let length = self.state.read_message(self.nonce, &frame, &mut plain)?;
            self.nonce += 1;
            let (flag, part) = plain[..length]
                .split_first()
                .ok_or(ChannelError::Malformed)?;
            if part.is_empty() || packet.len() + part.len() > MAX_PACKET_BYTES {
                return Err(ChannelError::TooLarge);
            }
            packet.extend_from_slice(part);
            match *flag {
                LAST => return Ok(packet),
                MORE => {}
                _ => return Err(ChannelError::Malformed),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        net::{TcpListener, TcpStream},
        thread,
        time::Duration,
    };

    use super::*;

    fn pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        for stream in [&client, &server] {
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
        }
        (client, server)
    }

    type TcpChannel = Channel<TcpStream, TcpStream>;

    fn joined() -> (TcpChannel, TcpChannel) {
        let (client, server) = pair();
        let other = thread::spawn(move || {
            let identity = Identity::from_seed(&[2; 32]);
            connect(server.try_clone().unwrap(), server, &identity, false).unwrap()
        });
        let identity = Identity::from_seed(&[1; 32]);
        let ours = connect(client.try_clone().unwrap(), client, &identity, true).unwrap();
        (ours, other.join().unwrap())
    }

    #[test]
    fn both_sides_learn_the_proven_identity_and_exchange_packets() {
        let (mut a, mut b) = joined();
        assert_eq!(a.peer, Identity::from_seed(&[2; 32]).public_key());
        assert_eq!(b.peer, Identity::from_seed(&[1; 32]).public_key());
        for size in [1, 100, 65_518, 65_519, MAX_PACKET_BYTES] {
            let packet: Vec<u8> = (0..size).map(|n| n as u8).collect();
            let copy = packet.clone();
            let sending = thread::spawn(move || {
                a.sender.send(&copy).unwrap();
                a
            });
            assert_eq!(b.receiver.receive().unwrap(), packet);
            a = sending.join().unwrap();
        }
        b.sender.send(b"reply").unwrap();
        assert_eq!(a.receiver.receive().unwrap(), b"reply");
        assert!(a.sender.send(&vec![0; MAX_PACKET_BYTES + 1]).is_err());
        assert!(a.sender.send(&[]).is_err());
    }

    #[test]
    fn changed_repeated_and_readable_frames_are_impossible() {
        let (mut a, mut b) = joined();
        let mut wire = Vec::new();
        let mut sender = Sender {
            writer: &mut wire,
            state: Arc::clone(&a.sender.state),
            nonce: 0,
        };
        sender.send(b"secret text").unwrap();
        assert!(!wire.windows(6).any(|part| part == b"secret"));
        let read = |bytes: &[u8], nonce| {
            Receiver {
                reader: bytes,
                state: Arc::clone(&b.receiver.state),
                nonce,
            }
            .receive()
        };
        assert_eq!(read(&wire, 0).unwrap(), b"secret text");
        assert!(read(&wire, 1).is_err(), "repeated frame");
        for index in 2..wire.len() {
            let mut changed = wire.clone();
            changed[index] ^= 1;
            assert!(read(&changed, 0).is_err());
        }
        a.sender.send(b"x").unwrap();
        assert_eq!(b.receiver.receive().unwrap(), b"x");
    }

    #[test]
    fn someone_elses_identity_cannot_be_claimed() {
        let (client, server) = pair();
        let victim = thread::spawn(move || {
            connect(
                server.try_clone().unwrap(),
                server,
                &Identity::from_seed(&[2; 32]),
                false,
            )
            .map(|_| ())
        });
        // Presents another person's key with a signature made by its own key.
        let (mut reader, mut writer) = (client.try_clone().unwrap(), client);
        let builder = Builder::new(PATTERN.parse().unwrap());
        let keys = builder.generate_keypair().unwrap();
        let mut noise = builder
            .prologue(PROLOGUE)
            .unwrap()
            .local_private_key(&keys.private)
            .unwrap()
            .build_initiator()
            .unwrap();
        send_step(&mut noise, &mut writer, &[]).unwrap();
        receive_step(&mut noise, &mut reader).unwrap();
        let claimed = Identity::from_seed(&[3; 32]).public_key();
        let signature = Identity::from_seed(&[4; 32]).sign(&binding(&keys.public));
        let proof = [claimed.as_bytes().as_slice(), &signature].concat();
        send_step(&mut noise, &mut writer, &proof).unwrap();
        assert!(matches!(
            victim.join().unwrap(),
            Err(ChannelError::BadIdentity)
        ));
    }

    #[test]
    fn garbage_and_silence_end_the_handshake() {
        for garbage in [vec![0xff; 600], vec![0, 4, 1, 2, 3, 4], vec![0, 0]] {
            let result = connect(
                garbage.as_slice(),
                io::sink(),
                &Identity::from_seed(&[1; 32]),
                false,
            );
            assert!(result.is_err());
        }
    }
}
