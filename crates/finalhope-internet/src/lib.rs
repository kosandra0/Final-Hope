//! Opens streams to known devices over the internet (ADR-0035), for example
//! over mobile data. It knows nothing about trust or messages.
//!
//! Devices are reached by their public key, with iroh. Public servers help them
//! find each other and pass on encrypted bytes when no direct way exists. Only
//! the address of such a server is published, never this device's own address.

use std::{
    collections::HashMap,
    io::{self, Read, Write},
    net::IpAddr,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use iroh::{
    Endpoint, EndpointAddr, EndpointId, SecretKey, Watcher,
    address_lookup::{EndpointInfo, N0_DNS_PKARR_RELAY_PROD, PkarrRelayClient, UserData},
    endpoint::{Connection, RecvStream, SendStream, presets},
};
use tokio::{runtime::Runtime, time::timeout};
use zeroize::Zeroizing;

const PROTOCOL: &[u8] = b"finalhope/1";
const TICK: Duration = Duration::from_secs(1);
const NETWORK_CHECK: u32 = 5;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const WRITE_TIMEOUT: Duration = Duration::from_secs(30);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(3);
const FIRST_PATIENCE: Duration = Duration::from_secs(20);
/// How long the device that should not dial first waits before it does anyway.
const YIELD_TIME: Duration = Duration::from_secs(6);
const MAX_STREAMS: usize = 32;
const MAX_DIALS: usize = 6;

pub type Key = [u8; 32];
/// Runs one link until it ends.
pub type OnStream = Arc<dyn Fn(Stream) + Send + Sync>;
/// The devices to connect to that are not linked well enough yet.
pub type Wanted = Arc<dyn Fn() -> Vec<Key> + Send + Sync>;
pub type OnStatus = Arc<dyn Fn() + Send + Sync>;

pub struct Stream {
    pub reader: Reader,
    pub writer: Writer,
    /// Ends the link, so that reading and writing fail. Safe to call twice.
    pub close: Arc<dyn Fn() + Send + Sync>,
    pub opened_by_us: bool,
}

/// Changes how long a reader waits for the next bytes.
#[derive(Clone)]
pub struct Patience(Arc<AtomicU64>);

impl Patience {
    pub fn set(&self, limit: Duration) {
        self.0.store(limit.as_millis() as u64, Ordering::Relaxed);
    }
}

/// The last owner can be one of the runtime's own tasks, or a task of the app,
/// and those must not wait for it to end.
struct Engine(Option<Runtime>);

impl std::ops::Deref for Engine {
    type Target = Runtime;

    fn deref(&self) -> &Runtime {
        self.0.as_ref().expect("only taken on drop")
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        if let Some(runtime) = self.0.take() {
            runtime.shutdown_background();
        }
    }
}

pub struct Reader {
    runtime: Arc<Engine>,
    stream: RecvStream,
    patience: Patience,
}

impl Reader {
    pub fn patience(&self) -> Patience {
        self.patience.clone()
    }
}

impl Read for Reader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let limit = Duration::from_millis(self.patience.0.load(Ordering::Relaxed));
        let stream = &mut self.stream;
        let read = self
            .runtime
            .block_on(async { timeout(limit, stream.read(buffer)).await });
        match read {
            Ok(Ok(length)) => Ok(length.unwrap_or(0)),
            Ok(Err(_)) => Err(io::ErrorKind::ConnectionAborted.into()),
            Err(_) => Err(io::ErrorKind::TimedOut.into()),
        }
    }
}

pub struct Writer {
    runtime: Arc<Engine>,
    stream: SendStream,
}

impl Write for Writer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let stream = &mut self.stream;
        let written = self
            .runtime
            .block_on(async { timeout(WRITE_TIMEOUT, stream.write(bytes)).await });
        match written {
            Ok(Ok(length)) => Ok(length),
            Ok(Err(_)) => Err(io::ErrorKind::ConnectionAborted.into()),
            Err(_) => Err(io::ErrorKind::TimedOut.into()),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Known {
    first_wanted: Instant,
    next_dial: Instant,
    failures: u32,
    active: bool,
}

struct Shared {
    runtime: Arc<Engine>,
    endpoint: Endpoint,
    /// Without servers, for tests on one device.
    alone: bool,
    stop: AtomicBool,
    online: AtomicBool,
    streams: AtomicUsize,
    known: Mutex<HashMap<Key, Known>>,
    on_stream: OnStream,
}

/// Stops connecting and being reachable when dropped.
pub struct Internet {
    shared: Arc<Shared>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Internet {
    /// `secret` is this device's identity key, so contacts need nothing new.
    pub fn start(
        secret: &Zeroizing<[u8; 32]>,
        wanted: Wanted,
        on_stream: OnStream,
        on_status: OnStatus,
    ) -> io::Result<Self> {
        Self::open(secret, false, wanted, on_stream, on_status)
    }

    fn open(
        secret: &Zeroizing<[u8; 32]>,
        alone: bool,
        wanted: Wanted,
        on_stream: OnStream,
        on_status: OnStatus,
    ) -> io::Result<Self> {
        let runtime = Arc::new(Engine(Some(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()?,
        )));
        let builder = if alone {
            Endpoint::builder(presets::Minimal).relay_mode(iroh::RelayMode::Disabled)
        } else {
            Endpoint::builder(presets::N0)
        };
        #[cfg(test)]
        let builder = if tests::ONLY_RELAYS.with(std::cell::Cell::get) {
            builder.clear_ip_transports()
        } else {
            builder
        };
        let bind = builder
            .secret_key(SecretKey::from_bytes(secret))
            .alpns(vec![PROTOCOL.to_vec()])
            .bind();
        // The app calls this from a runtime of its own, where waiting is not allowed.
        let endpoint = thread::scope(|scope| scope.spawn(|| runtime.block_on(bind)).join())
            .map_err(|_| io::Error::other("the endpoint could not be made"))?
            .map_err(io::Error::other)?;
        let shared = Arc::new(Shared {
            runtime: Arc::clone(&runtime),
            endpoint,
            alone,
            stop: AtomicBool::new(false),
            online: AtomicBool::new(false),
            streams: AtomicUsize::new(0),
            known: Mutex::default(),
            on_stream,
        });
        let accepting = Arc::clone(&shared);
        runtime.spawn(async move { accept(&accepting).await });
        let looking = Arc::clone(&shared);
        thread::spawn(move || look(&looking, &wanted, &on_status));
        Ok(Self { shared })
    }

    /// Whether others can reach this device through the internet now.
    pub fn is_online(&self) -> bool {
        self.shared.online.load(Ordering::Relaxed)
    }
    /// Public records on iroh's lookup server, usable after the link is stopped.
    pub fn records(&self) -> io::Result<Records> {
        let endpoint = &self.shared.endpoint;
        let dns = endpoint.dns_resolver().map_err(io::Error::other)?.clone();
        let relay = N0_DNS_PKARR_RELAY_PROD.parse().map_err(io::Error::other)?;
        Ok(Records {
            runtime: Arc::clone(&self.shared.runtime),
            client: PkarrRelayClient::new(relay, endpoint.tls_config().clone(), dns),
        })
    }
}

/// The server answers 404 for a key it has no record for.
fn not_found(error: &(dyn std::error::Error + 'static)) -> bool {
    std::iter::successors(Some(error), |error| error.source()).any(|error| {
        matches!(
            error.downcast_ref::<iroh::address_lookup::PkarrError>(),
            Some(iroh::address_lookup::PkarrError::HttpRequest { status, .. }) if status.as_u16() == 404
        )
    })
}

const RECORD_WAIT: Duration = Duration::from_secs(15);
const RECORD_TTL: u32 = 300;

/// Short public texts, each signed by a key made from a seed. Anyone who knows
/// the seed can replace the text, so a record is never proof of who wrote it.
#[derive(Clone)]
pub struct Records {
    runtime: Arc<Engine>,
    client: PkarrRelayClient,
}

impl Records {
    /// The key under which the record of `seed` is found.
    pub fn key(seed: &Zeroizing<[u8; 32]>) -> Key {
        *SecretKey::from_bytes(seed).public().as_bytes()
    }

    /// Replaces the record of `seed`; `None` leaves it empty.
    pub fn publish(&self, seed: &Zeroizing<[u8; 32]>, text: Option<&str>) -> io::Result<()> {
        let secret = SecretKey::from_bytes(seed);
        let data = text
            .map(str::parse::<UserData>)
            .transpose()
            .map_err(io::Error::other)?;
        let packet = EndpointInfo::new(secret.public())
            .with_user_data(data)
            .to_pkarr_signed_packet(&secret, RECORD_TTL)
            .map_err(io::Error::other)?;
        let client = self.client.clone();
        self.wait(async move { client.publish(&packet).await.map_err(io::Error::other) })
    }

    /// The text of the record under `key`; `None` when there is none.
    pub fn read(&self, key: &Key) -> io::Result<Option<String>> {
        let id = EndpointId::from_bytes(key).map_err(io::Error::other)?;
        let client = self.client.clone();
        self.wait(async move {
            match client.resolve(id).await {
                Ok(packet) => Ok(EndpointInfo::from_pkarr_signed_packet(&packet)
                    .ok()
                    .and_then(|info| info.user_data().map(ToString::to_string))),
                Err(error) if not_found(&error) => Ok(None),
                Err(error) => Err(io::Error::other(error)),
            }
        })
    }

    fn wait<T: Send>(&self, work: impl Future<Output = io::Result<T>> + Send) -> io::Result<T> {
        // The app calls this from a runtime of its own, where waiting is not allowed.
        thread::scope(|scope| {
            scope
                .spawn(|| self.runtime.block_on(async { timeout(RECORD_WAIT, work).await }))
                .join()
        })
        .map_err(|_| io::Error::other("the lookup stopped"))?
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "no answer from the lookup server"))?
    }
}

impl Drop for Internet {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        let shared = Arc::clone(&self.shared);
        // Saying goodbye takes a moment, and must not hold anything up.
        thread::spawn(move || {
            let _ = shared
                .runtime
                .block_on(async { timeout(CLOSE_TIMEOUT, shared.endpoint.close()).await });
        });
    }
}

async fn accept(shared: &Arc<Shared>) {
    while let Some(incoming) = shared.endpoint.accept().await {
        if shared.stop.load(Ordering::Relaxed) {
            return;
        }
        if shared.streams.load(Ordering::Relaxed) >= MAX_STREAMS {
            incoming.refuse();
            continue;
        }
        let shared = Arc::clone(shared);
        tokio::spawn(async move {
            let opened = timeout(CONNECT_TIMEOUT, async {
                let connection = incoming.await.ok()?;
                let streams = connection.accept_bi().await.ok()?;
                Some((connection, streams))
            })
            .await;
            if let Ok(Some((connection, streams))) = opened {
                thread::spawn(move || serve(&shared, &connection, streams, false));
            }
        });
    }
}

fn serve(
    shared: &Arc<Shared>,
    connection: &Connection,
    (send, receive): (SendStream, RecvStream),
    opened_by_us: bool,
) {
    struct Leave<'a>(&'a Shared);
    impl Drop for Leave<'_> {
        fn drop(&mut self) {
            self.0.streams.fetch_sub(1, Ordering::Relaxed);
        }
    }
    let before = shared.streams.fetch_add(1, Ordering::Relaxed);
    let _leave = Leave(shared);
    let closer = connection.clone();
    let close = Arc::new(move || closer.close(0u32.into(), b""));
    // It may have been turned off while this connection was being made.
    if before >= MAX_STREAMS || shared.stop.load(Ordering::Relaxed) {
        close();
        return;
    }
    (shared.on_stream)(Stream {
        reader: Reader {
            runtime: Arc::clone(&shared.runtime),
            stream: receive,
            patience: Patience(Arc::new(AtomicU64::new(FIRST_PATIENCE.as_millis() as u64))),
        },
        writer: Writer {
            runtime: Arc::clone(&shared.runtime),
            stream: send,
        },
        close: close.clone(),
        opened_by_us,
    });
    close();
}

fn addresses() -> Vec<IpAddr> {
    let mut list: Vec<_> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .map(|interface| interface.ip())
        .filter(|address| !address.is_loopback())
        .collect();
    list.sort();
    list
}

/// Keeps track of the connection to the internet and dials who is wanted.
fn look(shared: &Arc<Shared>, wanted: &Wanted, on_status: &OnStatus) {
    let mut relay = shared.endpoint.home_relay_status();
    let mut network = addresses();
    let mut round = 0u32;
    while !shared.stop.load(Ordering::Relaxed) {
        let online = shared.alone || relay.get().iter().any(|relay| relay.is_connected());
        if shared.online.swap(online, Ordering::Relaxed) != online {
            forget_failures(shared);
            on_status();
        }
        round = round.wrapping_add(1);
        if round.is_multiple_of(NETWORK_CHECK) {
            // Android does not tell native code about a change of network.
            let now = addresses();
            if now != network {
                network = now;
                shared.runtime.block_on(shared.endpoint.network_change());
                forget_failures(shared);
            }
        }
        if online {
            let list = wanted();
            lock(&shared.known).retain(|key, device| device.active || list.contains(key));
            for key in list {
                consider(shared, key);
            }
        }
        thread::sleep(TICK);
    }
}

fn forget_failures(shared: &Shared) {
    for device in lock(&shared.known).values_mut() {
        device.failures = 0;
        device.next_dial = Instant::now();
    }
}

fn consider(shared: &Arc<Shared>, key: Key) {
    let Ok(id) = EndpointId::from_bytes(&key) else {
        return;
    };
    let now = Instant::now();
    {
        let mut known = lock(&shared.known);
        let dialling = known.values().filter(|device| device.active).count();
        let device = known.entry(key).or_insert(Known {
            first_wanted: now,
            next_dial: now,
            failures: 0,
            active: false,
        });
        // Only one of the two should dial, or two links would compete.
        let yields =
            shared.endpoint.id().as_bytes() > &key && now < device.first_wanted + YIELD_TIME;
        if device.active || yields || now < device.next_dial || dialling >= MAX_DIALS {
            return;
        }
        device.active = true;
    }
    let shared = Arc::clone(shared);
    thread::spawn(move || {
        dial(&shared, key, id.into());
    });
}

fn dial(shared: &Arc<Shared>, key: Key, address: EndpointAddr) {
    let opened = shared.runtime.block_on(async {
        timeout(CONNECT_TIMEOUT, async {
            let connection = shared.endpoint.connect(address, PROTOCOL).await.ok()?;
            let streams = connection.open_bi().await.ok()?;
            Some((connection, streams))
        })
        .await
    });
    // While a link is open, the device is not wanted, so others can be dialled.
    let opened = opened.ok().flatten();
    let connected = opened.is_some();
    let started = Instant::now();
    if let Some((connection, streams)) = opened {
        serve(shared, &connection, streams, true);
    }
    let lasted = connected && started.elapsed() > Duration::from_secs(30);
    if let Some(device) = lock(&shared.known).get_mut(&key) {
        device.active = false;
        device.failures = if lasted { 0 } else { device.failures + 1 };
        device.next_dial = Instant::now() + pause(device.failures);
        device.first_wanted = Instant::now();
    }
}

/// From a few seconds up to about two minutes.
fn pause(failures: u32) -> Duration {
    Duration::from_secs((2u64 << failures.min(6)).min(120))
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    thread_local! {
        /// As on networks that let nothing through directly, such as many mobile ones.
        pub static ONLY_RELAYS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    fn start(
        secret: u8,
        wanted: Vec<Key>,
        alone: bool,
        work: impl Fn(Stream) + Send + Sync + 'static,
    ) -> Internet {
        Internet::open(
            &Zeroizing::new([secret; 32]),
            alone,
            Arc::new(move || wanted.clone()),
            Arc::new(work),
            Arc::new(|| {}),
        )
        .unwrap()
    }

    #[test]
    #[ignore = "uses public servers"]
    fn records_are_written_read_and_emptied() {
        let internet = start(31, Vec::new(), false, |_| {});
        let records = internet.records().unwrap();
        // A seed nobody else uses: the time in nanoseconds, spread over the bytes.
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
            .to_le_bytes();
        let seed = Zeroizing::new(std::array::from_fn(|at| time[at % 16] ^ (at as u8)));
        let key = Records::key(&seed);
        assert_eq!(records.read(&key).unwrap(), None);
        records.publish(&seed, Some("FH.test")).unwrap();
        assert_eq!(records.read(&key).unwrap().as_deref(), Some("FH.test"));
        records.publish(&seed, None).unwrap();
        assert_eq!(records.read(&key).unwrap(), None);
    }

    fn echo(mut stream: Stream) {
        let mut buffer = [0; 5];
        stream.reader.read_exact(&mut buffer).unwrap();
        stream.writer.write_all(&buffer).unwrap();
        // Until the other side ends the link.
        let _ = stream.reader.read(&mut buffer);
    }

    fn ask(stream: &mut Stream) -> [u8; 5] {
        let mut buffer = [0; 5];
        stream.writer.write_all(b"hello").unwrap();
        stream.reader.read_exact(&mut buffer).unwrap();
        buffer
    }

    #[test]
    fn a_stream_carries_bytes_and_silence_times_out() {
        let there = start(1, Vec::new(), true, echo);
        let (events, received) = mpsc::channel();
        let here = start(2, Vec::new(), true, move |mut stream| {
            let answer = ask(&mut stream);
            stream.reader.patience().set(Duration::from_millis(50));
            let silence = stream.reader.read(&mut [0; 1]).unwrap_err().kind();
            (stream.close)();
            assert!(stream.reader.read(&mut [0; 1]).is_err());
            events.send((answer, silence, stream.opened_by_us)).unwrap();
        });
        let port = there.shared.endpoint.bound_sockets()[0].port();
        let id = there.shared.endpoint.id();
        let address = EndpointAddr::new(id).with_ip_addr(([127, 0, 0, 1], port).into());
        let shared = Arc::clone(&here.shared);
        thread::spawn(move || dial(&shared, *id.as_bytes(), address));
        let result = received.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(result, (*b"hello", io::ErrorKind::TimedOut, true));
    }

    /// Needs the internet, so it only runs when asked for.
    #[test]
    #[ignore = "uses public servers"]
    fn devices_find_each_other_by_key_alone() {
        find_each_other();
    }

    #[test]
    #[ignore = "uses public servers"]
    fn a_relay_is_enough_where_no_direct_way_exists() {
        ONLY_RELAYS.set(true);
        find_each_other();
    }

    fn find_each_other() {
        let mut secret = [0; 2];
        // New keys each time, so that nothing is remembered from earlier runs.
        let now = std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap();
        secret[0] = now.subsec_nanos() as u8;
        secret[1] = secret[0].wrapping_add(1);
        let there = start(secret[0], Vec::new(), false, echo);
        let key = *there.shared.endpoint.id().as_bytes();
        let (events, received) = mpsc::channel();
        let _here = start(secret[1], vec![key], false, move |mut stream| {
            events.send(ask(&mut stream)).unwrap();
        });
        let answer = received.recv_timeout(Duration::from_secs(60)).unwrap();
        assert_eq!(&answer, b"hello");
    }

    #[test]
    fn it_can_be_turned_on_and_off_inside_another_runtime() {
        let app = tokio::runtime::Builder::new_multi_thread().build().unwrap();
        app.block_on(async {
            tokio::spawn(async {
                for secret in 3..6 {
                    drop(start(secret, Vec::new(), true, echo));
                }
            })
            .await
            .unwrap();
        });
    }

    #[test]
    fn waiting_time_grows_and_is_limited() {
        assert_eq!(pause(0), Duration::from_secs(2));
        assert_eq!(pause(50), Duration::from_secs(120));
    }
}
