//! Bluetooth LE links between nearby devices (ADR-0013). Like the local
//! network, this knows nothing about people, trust or messages: it only
//! carries bytes, in order, for the encrypted channel above it.
//!
//! One device (the phone) advertises and holds the GATT service; the other (the
//! PC) finds it and connects. Each side sends with confirmed operations: writes
//! with response one way, indications the other. So bytes arrive in order or
//! the link fails. An empty value ends the link.

#[cfg(windows)]
mod windows_central;

#[cfg(windows)]
pub use windows_central::WindowsCentral;

use std::{
    io::{self, Read, Write},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    time::Duration,
};

/// The service. Its advertisement holds this and the instance number only.
pub const SERVICE: u128 = 0x4648_0001_7a6f_4c1e_9d52_1b8e_60f3_a2c7;
/// Read: one byte, the profile version.
pub const INFO: u128 = 0x4648_0002_7a6f_4c1e_9d52_1b8e_60f3_a2c7;
/// Write with response: bytes from the device that connected.
pub const TO_SERVICE: u128 = 0x4648_0003_7a6f_4c1e_9d52_1b8e_60f3_a2c7;
/// Indicate: bytes to the device that connected.
pub const FROM_SERVICE: u128 = 0x4648_0004_7a6f_4c1e_9d52_1b8e_60f3_a2c7;
pub const PROFILE_VERSION: u8 = 1;

/// A random number, new at every start, so one device is not dialled twice.
pub const INSTANCE_BYTES: usize = 8;
pub type Instance = [u8; INSTANCE_BYTES];

/// The largest value Bluetooth allows in one operation.
pub const MAX_CHUNK: usize = 512;
/// Unread bytes a device may pile up before its link is ended.
const MAX_WAITING: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// This device has no suitable Bluetooth hardware.
    Unsupported,
    TurnedOff,
    /// The person has not given the app permission.
    NotAllowed,
    Failed,
}

/// Runs one link until it ends.
pub type OnStream = Arc<dyn Fn(Stream) + Send + Sync>;

pub trait Radio: Send + Sync {
    fn start(&self, on_stream: OnStream) -> Result<Arc<dyn Running>, Problem>;
}

/// Bluetooth in use. Stops looking, and being visible, when dropped.
pub trait Running: Send + Sync {
    /// Why it no longer works, if so. May ask the system, so it can be slow.
    fn problem(&self) -> Option<Problem>;
}

pub struct Stream {
    pub incoming: Incoming,
    pub writer: Box<dyn Write + Send>,
    /// Ends the link, so that reading and writing fail. Safe to call twice.
    pub close: Arc<dyn Fn() + Send + Sync>,
    pub opened_by_us: bool,
}

struct Counters {
    waiting: AtomicUsize,
    patience_ms: AtomicU64,
}

/// Where a platform puts the bytes it receives.
pub struct Feeder {
    queue: Mutex<Option<Sender<Vec<u8>>>>,
    counters: Arc<Counters>,
}

/// The received bytes, as an ordinary blocking reader.
pub struct Incoming {
    queue: Receiver<Vec<u8>>,
    counters: Arc<Counters>,
    current: Vec<u8>,
    position: usize,
}

/// Changes how long a reader waits for the next bytes.
#[derive(Clone)]
pub struct Patience(Arc<Counters>);

impl Patience {
    pub fn set(&self, limit: Duration) {
        self.0
            .patience_ms
            .store(limit.as_millis() as u64, Ordering::Relaxed);
    }
}

pub fn pipe(patience: Duration) -> (Feeder, Incoming) {
    let (sender, queue) = mpsc::channel();
    let counters = Arc::new(Counters {
        waiting: AtomicUsize::new(0),
        patience_ms: AtomicU64::new(patience.as_millis() as u64),
    });
    let feeder = Feeder {
        queue: Mutex::new(Some(sender)),
        counters: Arc::clone(&counters),
    };
    let incoming = Incoming {
        queue,
        counters,
        current: Vec::new(),
        position: 0,
    };
    (feeder, incoming)
}

impl Feeder {
    /// Returns false when the link has ended or must end.
    pub fn push(&self, bytes: &[u8]) -> bool {
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        let waiting = self.counters.waiting.load(Ordering::Relaxed);
        if bytes.is_empty() || waiting + bytes.len() > MAX_WAITING {
            *queue = None;
        }
        let Some(sender) = queue.as_ref() else {
            return false;
        };
        self.counters
            .waiting
            .fetch_add(bytes.len(), Ordering::Relaxed);
        sender.send(bytes.to_vec()).is_ok()
    }

    pub fn end(&self) {
        *self.queue.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

impl Incoming {
    pub fn patience(&self) -> Patience {
        Patience(Arc::clone(&self.counters))
    }
}

impl Read for Incoming {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.position == self.current.len() {
            let limit = Duration::from_millis(self.counters.patience_ms.load(Ordering::Relaxed));
            self.current = match self.queue.recv_timeout(limit) {
                Ok(bytes) => bytes,
                Err(RecvTimeoutError::Disconnected) => return Ok(0),
                Err(RecvTimeoutError::Timeout) => return Err(io::ErrorKind::TimedOut.into()),
            };
            self.position = 0;
            self.counters
                .waiting
                .fetch_sub(self.current.len(), Ordering::Relaxed);
        }
        let rest = &self.current[self.position..];
        let length = rest.len().min(buffer.len());
        buffer[..length].copy_from_slice(&rest[..length]);
        self.position += length;
        Ok(length)
    }
}

/// Cuts what is written into values that fit in one Bluetooth operation.
pub struct Chunks<F> {
    pub size: usize,
    /// Sends one value and waits until the other device confirms it.
    pub send: F,
}

impl<F: FnMut(&[u8]) -> io::Result<()>> Write for Chunks<F> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        // An empty value would end the link.
        for chunk in bytes.chunks(self.size.clamp(1, MAX_CHUNK)) {
            (self.send)(chunk)?;
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORT: Duration = Duration::from_millis(30);

    #[test]
    fn bytes_arrive_in_order_whatever_the_chunk_size() {
        let data: Vec<u8> = (0..5_000u32).map(|n| (n * 7) as u8).collect();
        for size in [0, 1, 20, 244, 509, 9_999] {
            let (feeder, mut incoming) = pipe(SHORT);
            let mut largest = 0;
            let mut writer = Chunks {
                size,
                send: |chunk: &[u8]| {
                    largest = largest.max(chunk.len());
                    assert!(feeder.push(chunk));
                    Ok(())
                },
            };
            writer.write_all(&data).unwrap();
            writer.write_all(&[]).unwrap();
            assert!(largest <= MAX_CHUNK);
            feeder.end();
            let mut received = Vec::new();
            incoming.read_to_end(&mut received).unwrap();
            assert_eq!(received, data);
        }
    }

    #[test]
    fn silence_times_out_and_an_empty_value_ends_the_link() {
        let (feeder, mut incoming) = pipe(Duration::from_secs(60));
        incoming.patience().set(SHORT);
        let error = incoming.read(&mut [0; 4]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(feeder.push(b"ab"));
        assert!(!feeder.push(b""));
        assert!(!feeder.push(b"cd"), "nothing is accepted after the end");
        let mut received = Vec::new();
        incoming.read_to_end(&mut received).unwrap();
        assert_eq!(received, b"ab");
    }

    #[test]
    fn a_device_cannot_fill_the_memory() {
        let (feeder, mut incoming) = pipe(SHORT);
        let chunk = [0; MAX_CHUNK];
        for _ in 0..MAX_WAITING / MAX_CHUNK {
            assert!(feeder.push(&chunk));
        }
        assert!(!feeder.push(&chunk));
        let mut received = Vec::new();
        incoming.read_to_end(&mut received).unwrap();
        assert_eq!(received.len(), MAX_WAITING);
    }
}
