//! Finds devices on the same local network and opens streams to them
//! (ADR-0012). It knows nothing about people, trust or messages.
//!
//! A device asks "who is here?" by multicast and broadcast, and others answer
//! directly to the asker. Firewalls that block incoming connections usually let
//! those answers through, so such a device can still connect outwards.
//! Announcements hold only a random number that changes at every start.

use std::{
    collections::HashMap,
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream, UdpSocket},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use socket2::{Domain, Protocol, SockRef, Socket, Type};

pub const DISCOVERY_PORT: u16 = 47_474;
const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 70, 72);
const MAGIC: &[u8; 5] = b"FHLAN";
const VERSION: u8 = 1;
const ANNOUNCEMENT_BYTES: usize = 17;

const TICK: Duration = Duration::from_millis(250);
const FAST_SEARCH: Duration = Duration::from_secs(2);
const SLOW_SEARCH: Duration = Duration::from_secs(10);
const FAST_SEARCHES: u32 = 10;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the device that should not dial first waits before it does anyway.
const YIELD_TIME: Duration = Duration::from_secs(8);
const MAX_STREAMS: usize = 32;
const MAX_KNOWN: usize = 256;

type Instance = [u8; 8];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Search = 1,
    Answer = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Announcement {
    kind: Kind,
    instance: Instance,
    /// Where the sender accepts connections, or 0 if it does not.
    port: u16,
}

impl Announcement {
    fn encode(self) -> [u8; ANNOUNCEMENT_BYTES] {
        let mut bytes = [0; ANNOUNCEMENT_BYTES];
        bytes[..5].copy_from_slice(MAGIC);
        bytes[5] = VERSION;
        bytes[6] = self.kind as u8;
        bytes[7..15].copy_from_slice(&self.instance);
        bytes[15..].copy_from_slice(&self.port.to_be_bytes());
        bytes
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        let bytes: &[u8; ANNOUNCEMENT_BYTES] = bytes.try_into().ok()?;
        if &bytes[..5] != MAGIC || bytes[5] != VERSION {
            return None;
        }
        Some(Self {
            kind: match bytes[6] {
                1 => Kind::Search,
                2 => Kind::Answer,
                _ => return None,
            },
            instance: bytes[7..15].try_into().ok()?,
            port: u16::from_be_bytes([bytes[15], bytes[16]]),
        })
    }
}

/// Runs one stream until it ends. The flag is true when we opened it.
pub type OnStream = Arc<dyn Fn(TcpStream, bool) + Send + Sync>;

#[derive(Debug, Clone, Copy)]
pub struct Config {
    /// Accept connections and answer searches. Windows may ask about its
    /// firewall when this is on.
    pub listen: bool,
    pub listen_address: Ipv4Addr,
    pub search: bool,
}

struct Known {
    first_seen: Instant,
    next_dial: Instant,
    failures: u32,
    active: bool,
}

struct Shared {
    instance: Instance,
    port: u16,
    stop: AtomicBool,
    streams: Mutex<usize>,
    known: Mutex<HashMap<Instance, Known>>,
    on_stream: OnStream,
}

/// Stops looking and listening when dropped. Open streams belong to the caller.
pub struct Lan {
    shared: Arc<Shared>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Lan {
    pub fn start(config: Config, on_stream: OnStream) -> io::Result<Self> {
        let mut instance = [0; 8];
        getrandom::fill(&mut instance).map_err(io::Error::other)?;
        let listener = config
            .listen
            .then(|| TcpListener::bind((config.listen_address, 0)))
            .transpose()?;
        let port = match &listener {
            Some(listener) => listener.local_addr()?.port(),
            None => 0,
        };
        let shared = Arc::new(Shared {
            instance,
            port,
            stop: AtomicBool::new(false),
            streams: Mutex::new(0),
            known: Mutex::new(HashMap::new()),
            on_stream,
        });
        let lan = Self { shared };
        if let Some(listener) = listener {
            listener.set_nonblocking(true)?;
            lan.run(move |shared| accept(&shared, &listener));
            // Answering searches is a convenience: another program may hold the port.
            if config.search
                && let Ok(socket) = answering_socket()
            {
                lan.run(move |shared| answer(&shared, &socket));
            }
        }
        if config.search {
            lan.run(|shared| search(&shared));
        }
        Ok(lan)
    }

    fn run(&self, work: impl FnOnce(Arc<Shared>) + Send + 'static) {
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || work(shared));
    }

    pub fn port(&self) -> u16 {
        self.shared.port
    }
}

/// Connects to an address the person typed in, for networks that block search.
pub fn open(address: SocketAddr) -> io::Result<TcpStream> {
    if !is_local(address.ip()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let stream = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT)?;
    stream.set_nodelay(true)?;
    Ok(stream)
}

impl Drop for Lan {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

/// This transport never leaves the local network.
fn is_local(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local() || v4.is_loopback(),
        IpAddr::V6(_) => false,
    }
}

fn serve(shared: &Shared, stream: TcpStream, opened_by_us: bool) -> bool {
    // It may have been turned off while this connection was being made.
    if shared.stop.load(Ordering::Relaxed) {
        return false;
    }
    {
        let mut streams = lock(&shared.streams);
        if *streams >= MAX_STREAMS {
            return false;
        }
        *streams += 1;
    }
    struct Leave<'a>(&'a Shared);
    impl Drop for Leave<'_> {
        fn drop(&mut self) {
            *lock(&self.0.streams) -= 1;
        }
    }
    let _leave = Leave(shared);
    if stream.set_nonblocking(false).is_ok() {
        let _ = stream.set_nodelay(true);
        (shared.on_stream)(stream, opened_by_us);
    }
    true
}

fn accept(shared: &Arc<Shared>, listener: &TcpListener) {
    while !shared.stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, from)) if is_local(from.ip()) => {
                let shared = Arc::clone(shared);
                thread::spawn(move || serve(&shared, stream, false));
            }
            Ok(_) => {}
            Err(_) => thread::sleep(TICK),
        }
    }
}

fn answering_socket() -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    socket.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, DISCOVERY_PORT).into())?;
    socket.set_read_timeout(Some(TICK))?;
    Ok(socket.into())
}

fn addresses() -> Vec<Ipv4Addr> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|interface| match interface.ip() {
            IpAddr::V4(v4) if !v4.is_loopback() && is_local(v4.into()) => Some(v4),
            _ => None,
        })
        .collect()
}

fn answer(shared: &Arc<Shared>, socket: &UdpSocket) {
    let mut joined = Vec::new();
    let mut next_join = Instant::now();
    let mut buffer = [0; 64];
    while !shared.stop.load(Ordering::Relaxed) {
        if Instant::now() >= next_join {
            // Addresses change when a device moves to another network.
            let current = addresses();
            joined.retain(|address| current.contains(address));
            for address in current {
                if !joined.contains(&address) && socket.join_multicast_v4(&GROUP, &address).is_ok()
                {
                    joined.push(address);
                }
            }
            next_join = Instant::now() + SLOW_SEARCH;
        }
        let Some((heard, from)) = hear(shared, socket, &mut buffer) else {
            continue;
        };
        if heard.kind == Kind::Search {
            let reply = Announcement {
                kind: Kind::Answer,
                instance: shared.instance,
                port: shared.port,
            };
            // The reply is as small as the question, so it can't amplify a flood.
            let _ = socket.send_to(&reply.encode(), from);
        }
        consider(shared, heard, from);
    }
}

fn hear(
    shared: &Shared,
    socket: &UdpSocket,
    buffer: &mut [u8],
) -> Option<(Announcement, SocketAddr)> {
    match socket.recv_from(buffer) {
        Ok((length, from)) => Announcement::decode(&buffer[..length])
            .filter(|heard| heard.instance != shared.instance && is_local(from.ip()))
            .map(|heard| (heard, from)),
        Err(error) => {
            if !matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ) {
                // Windows reports earlier undeliverable packets here.
                thread::sleep(Duration::from_millis(20));
            }
            None
        }
    }
}

fn search(shared: &Arc<Shared>) {
    let mut sockets: HashMap<Ipv4Addr, UdpSocket> = HashMap::new();
    let mut rounds = 0;
    let mut next = Instant::now();
    let mut buffer = [0; 64];
    let question = Announcement {
        kind: Kind::Search,
        instance: shared.instance,
        port: shared.port,
    }
    .encode();
    while !shared.stop.load(Ordering::Relaxed) {
        if Instant::now() >= next {
            let current = addresses();
            sockets.retain(|address, _| current.contains(address));
            for address in current {
                if let std::collections::hash_map::Entry::Vacant(entry) = sockets.entry(address)
                    && let Ok(socket) = searching_socket(address)
                {
                    entry.insert(socket);
                }
            }
            for socket in sockets.values() {
                // Some routers pass only one of these on.
                let _ = socket.send_to(&question, (GROUP, DISCOVERY_PORT));
                let _ = socket.send_to(&question, (Ipv4Addr::BROADCAST, DISCOVERY_PORT));
            }
            rounds += 1;
            next = Instant::now()
                + if rounds < FAST_SEARCHES {
                    FAST_SEARCH
                } else {
                    SLOW_SEARCH
                };
        }
        if sockets.is_empty() {
            thread::sleep(TICK);
        }
        for socket in sockets.values() {
            while let Some((heard, from)) = hear(shared, socket, &mut buffer) {
                consider(shared, heard, from);
            }
        }
    }
}

fn searching_socket(address: Ipv4Addr) -> io::Result<UdpSocket> {
    let socket = UdpSocket::bind((address, 0))?;
    socket.set_broadcast(true)?;
    socket.set_read_timeout(Some(Duration::from_millis(50)))?;
    let options = SockRef::from(&socket);
    options.set_multicast_if_v4(&address)?;
    options.set_multicast_ttl_v4(1)?;
    Ok(socket)
}

/// Decides whether to connect to a device we heard from.
fn consider(shared: &Arc<Shared>, heard: Announcement, from: SocketAddr) {
    if heard.port == 0 {
        return;
    }
    let now = Instant::now();
    {
        let mut known = lock(&shared.known);
        if known.len() >= MAX_KNOWN && !known.contains_key(&heard.instance) {
            known.retain(|_, device| device.active);
            if known.len() >= MAX_KNOWN {
                return;
            }
        }
        let device = known.entry(heard.instance).or_insert(Known {
            first_seen: now,
            next_dial: now,
            failures: 0,
            active: false,
        });
        // If both can accept, only one should dial, or two links would compete.
        let yields = shared.port != 0
            && shared.instance > heard.instance
            && now < device.first_seen + YIELD_TIME;
        if device.active || yields || now < device.next_dial {
            return;
        }
        device.active = true;
    }
    let shared = Arc::clone(shared);
    thread::spawn(move || {
        let address = SocketAddr::new(from.ip(), heard.port);
        let started = Instant::now();
        let connected = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT)
            .is_ok_and(|stream| serve(&shared, stream, true));
        let lasted = connected && started.elapsed() > Duration::from_secs(30);
        if let Some(device) = lock(&shared.known).get_mut(&heard.instance) {
            device.active = false;
            device.failures = if lasted { 0 } else { device.failures + 1 };
            device.next_dial = Instant::now() + pause(device.failures);
            device.first_seen = Instant::now();
        }
    });
}

/// Doubles up to about a minute, with some randomness so devices don't move in step.
fn pause(failures: u32) -> Duration {
    let mut random = [0; 1];
    let _ = getrandom::fill(&mut random);
    Duration::from_millis((500 << failures.min(7)) + u64::from(random[0]) * 4)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn announcements_round_trip_and_reject_everything_else() {
        let announcement = Announcement {
            kind: Kind::Answer,
            instance: [9; 8],
            port: 5000,
        };
        let bytes = announcement.encode();
        assert_eq!(Announcement::decode(&bytes), Some(announcement));
        for length in 0..bytes.len() {
            assert_eq!(Announcement::decode(&bytes[..length]), None);
        }
        assert_eq!(
            Announcement::decode(&[bytes.as_slice(), &[0]].concat()),
            None
        );
        for index in 0..7 {
            let mut changed = bytes;
            changed[index] ^= 0x40;
            assert_eq!(Announcement::decode(&changed), None);
        }
    }

    #[test]
    fn only_local_addresses_are_used() {
        for local in [
            "192.168.1.6",
            "10.0.0.1",
            "172.16.0.1",
            "169.254.1.1",
            "127.0.0.1",
        ] {
            assert!(is_local(local.parse().unwrap()));
        }
        for remote in ["8.8.8.8", "172.32.0.1", "2001:db8::1"] {
            assert!(!is_local(remote.parse().unwrap()));
        }
    }

    #[test]
    fn dialled_and_heard_devices_are_connected_once() {
        let config = Config {
            listen: true,
            listen_address: Ipv4Addr::LOCALHOST,
            search: false,
        };
        let (events, received) = mpsc::channel();
        let start = |name: &'static str| {
            let events = events.clone();
            Lan::start(
                config,
                Arc::new(move |_stream, ours| {
                    events.send((name, ours)).unwrap();
                    thread::sleep(Duration::from_millis(300));
                }),
            )
            .unwrap()
        };
        let (a, b) = (start("a"), start("b"));
        let next = || received.recv_timeout(Duration::from_secs(5)).unwrap();
        open((Ipv4Addr::LOCALHOST, b.port()).into()).unwrap();
        assert_eq!(next(), ("b", false));
        assert!(open("8.8.8.8:80".parse().unwrap()).is_err());

        let heard = Announcement {
            kind: Kind::Answer,
            instance: [0xff; 8],
            port: b.port(),
        };
        for _ in 0..5 {
            consider(&a.shared, heard, (Ipv4Addr::LOCALHOST, 1).into());
        }
        let mut seen = [next(), next()];
        seen.sort();
        assert_eq!(seen, [("a", true), ("b", false)]);
        assert!(received.recv_timeout(Duration::from_millis(200)).is_err());
    }

    #[test]
    fn waiting_time_grows_and_is_limited() {
        assert!(pause(0) < Duration::from_secs(2));
        assert!(pause(30) >= Duration::from_secs(60));
        assert!(pause(30) < Duration::from_secs(70));
    }
}
