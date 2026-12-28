//! The running app: one `Core`, its links to other devices, and the threads
//! that serve them.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet, VecDeque},
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak,
        mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

use finalhope_ble::{Problem, Radio, Running};
use finalhope_channel::{Sender, connect};
use finalhope_identity::{KeyProtector, PublicKey};
use finalhope_internet::Internet;
use finalhope_lan::{Config, Lan};
use finalhope_protocol::{Id, packet::Packet};
use finalhope_username::Username;
use serde::Serialize;

use crate::{
    AlertNote, Arrival, Conversation, Core, CoreError, Message, Session, VERSION, code, directory,
    console::{self, Output},
    files::{Checked, FileList, Getting, Picture, Stored, To, Upload},
    groups::{self, Group, GroupMessage, parse_group},
    messaging::{self, Peer, SharedPlace, hex, parse_key},
    search::{Found, Search},
};

const PING_EVERY: Duration = Duration::from_secs(15);
const SILENCE_LIMIT: Duration = Duration::from_secs(45);
const HANDSHAKE_LIMIT: Duration = Duration::from_secs(10);
/// How often Bluetooth is checked, because the person can turn it off elsewhere.
const BLUETOOTH_CHECK: Duration = Duration::from_secs(3);
/// How often messages that are too old are looked for.
const CLEAN_EVERY: Duration = Duration::from_secs(60 * 60);
/// Links that start this close together were opened at the same moment.
const TWINS: Duration = Duration::from_secs(2);
/// While a file arrives, the page is told this often.
const PROGRESS_EVERY: Duration = Duration::from_millis(500);
/// The page repeats the signal more often than this while the person writes.
const TYPING_FOR: Duration = Duration::from_secs(7);
const OUT_QUEUE: usize = 1024;
/// Nobody who follows the protocol asks for so many at once.
const MAX_WAITING_PIECES: usize = 64;
/// Bluetooth needs about a second for this, so nothing urgent waits longer.
const BLUETOOTH_PART_BYTES: usize = 2 * 1024;
/// Mobile data can be slow too.
const INTERNET_PART_BYTES: usize = 16 * 1024;
/// More packets than this in the window means the other device misbehaves.
const FLOOD_PACKETS: usize = 2_000;
const FLOOD_WINDOW: Duration = Duration::from_secs(10);
/// How many steps of recent connections the console can show.
const MAX_STEPS: usize = 40;

type Close = Arc<dyn Fn() + Send + Sync>;

/// What carries a link. Later values are better.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Route {
    Bluetooth,
    Internet,
    Lan,
}

struct Link {
    number: u64,
    started: Instant,
    tag: Vec<u8>,
    route: Route,
    peer: Peer,
    out: SyncSender<Packet>,
    close: Close,
    /// What it was given to carry, or we carried for it, on this link.
    offered: RefCell<HashSet<Id>>,
    /// The file that arrives, or is being checked, now.
    getting: RefCell<Option<Getting>>,
    /// When the other device last said that its person is writing to us, and in
    /// which group, if it is one.
    typing: Cell<Option<(Option<Id>, Instant)>>,
}

/// What handling one packet led to.
#[derive(Default)]
struct Handled {
    /// What arrived, if that is worth a notification.
    arrival: Option<Arrival>,
    /// A piece of a file that we asked for.
    wanted: bool,
    /// A file that is complete and has to be checked.
    check: Option<Stored>,
}

struct State {
    core: Core,
    links: HashMap<PublicKey, Link>,
    next_number: u64,
    lan: Option<Lan>,
    lan_failed: bool,
    internet: Option<Internet>,
    internet_failed: bool,
    bluetooth: Option<Arc<dyn Running>>,
    bluetooth_state: BluetoothState,
}

struct Shared {
    state: Mutex<State>,
    listen: bool,
    /// The file that is being copied into the app.
    upload: Mutex<Option<Upload>>,
    radio: OnceLock<Arc<dyn Radio>>,
    /// Held while Bluetooth is started or stopped, which can be slow.
    radio_turn: Mutex<()>,
    /// Held while the public record of our name is written, so two writes never cross.
    naming: Mutex<()>,
    on_change: Box<dyn Fn() + Send + Sync>,
    on_news: OnceLock<Box<dyn Fn(Arrival) + Send + Sync>>,
    /// Steps of recent connections, without names, for the console. Its own lock,
    /// so it still answers when a step waits for `state`.
    steps: Mutex<VecDeque<(Instant, String)>>,
    next_attempt: std::sync::atomic::AtomicU64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LanState {
    Off,
    On,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InternetState {
    Off,
    /// Turned on, but without a connection to the internet now.
    Waiting,
    On,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BluetoothState {
    Off,
    On,
    Unsupported,
    TurnedOff,
    NotAllowed,
    Failed,
}

impl From<Problem> for BluetoothState {
    fn from(problem: Problem) -> Self {
        match problem {
            Problem::Unsupported => Self::Unsupported,
            Problem::TurnedOff => Self::TurnedOff,
            Problem::NotAllowed => Self::NotAllowed,
            Problem::Failed => Self::Failed,
        }
    }
}

/// A device with a proven identity that is connected now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Nearby {
    pub id: String,
    pub username: String,
    pub short_code: String,
    pub route: Route,
    /// Writing a message to us now.
    pub typing: bool,
    /// Writing a message in this group now.
    pub typing_in: Option<String>,
}

/// Someone whose code was entered, but who was never connected yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Expected {
    pub id: String,
    pub short_code: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    pub version: &'static str,
    pub session: Session,
    pub reduced_motion: bool,
    pub background: bool,
    /// Carry messages for contacts, and let contacts carry ours.
    pub relay: bool,
    /// Let contacts see when we are writing to them.
    pub shows_typing: bool,
    pub shows_seen: bool,
    /// Contacts may see when this device was last connected to them.
    pub shows_last_seen: bool,
    pub auto_download: bool,
    /// One of `NOTE_DETAILS`.
    pub notification_detail: &'static str,
    /// Others may find this person by username over the internet.
    pub findable_by_name: bool,
    /// The animated picture this person chose, 0 for none. Contacts get it when they next connect.
    pub picture: u32,
    /// The number of digits of the app lock's PIN, if there is one.
    pub app_lock: Option<u8>,
    /// After too many wrong PINs: when the next try may come. 0 means now.
    pub app_lock_retry_at_ms: i64,
    /// Our messages that were not delivered yet.
    pub waiting: usize,
    /// Days that messages are kept on this device, or 0 for ever.
    pub keep_days: u32,
    /// Messages between other people that wait on this device.
    pub carried: u32,
    pub lan: LanState,
    pub bluetooth: BluetoothState,
    pub internet: InternetState,
    /// What others enter to add this person over the internet.
    pub code: Option<String>,
    pub expected: Vec<Expected>,
    pub unread_alerts: u32,
    pub nearby: Vec<Nearby>,
    pub conversations: Vec<Conversation>,
    pub groups: Vec<Group>,
}

#[derive(Clone)]
pub struct Node(Arc<Shared>);

impl Node {
    /// `listen` lets other devices connect to this one. `on_change` is called,
    /// from any thread, whenever `snapshot` or `messages` may have changed.
    pub fn open(
        directory: &Path,
        protector: Box<dyn KeyProtector>,
        listen: bool,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, CoreError> {
        let core = Core::open(directory, protector)?;
        core.link_lost(None)?;
        core.expire()?;
        let node = Self(Arc::new(Shared {
            state: Mutex::new(State {
                core,
                links: HashMap::new(),
                next_number: 0,
                lan: None,
                lan_failed: false,
                internet: None,
                internet_failed: false,
                bluetooth: None,
                bluetooth_state: BluetoothState::Off,
            }),
            listen,
            upload: Mutex::new(None),
            radio: OnceLock::new(),
            radio_turn: Mutex::new(()),
            naming: Mutex::new(()),
            on_change: Box::new(on_change),
            on_news: OnceLock::new(),
            steps: Mutex::new(VecDeque::new()),
            next_attempt: std::sync::atomic::AtomicU64::new(1),
        }));
        node.restart_lan()?;
        node.restart_internet()?;
        let shared = Arc::downgrade(&node.0);
        thread::spawn(move || {
            loop {
                thread::sleep(CLEAN_EVERY);
                let Some(shared) = shared.upgrade() else {
                    return;
                };
                let node = Self(shared);
                let changed = node.state().core.expire();
                if matches!(changed, Ok(true)) {
                    node.changed();
                }
                // Lookup servers forget records that are not written again.
                node.update_name_record();
            }
        });
        Ok(node)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn changed(&self) {
        (self.0.on_change)();
    }

    pub fn snapshot(&self) -> Result<Snapshot, CoreError> {
        let state = self.state();
        let mut nearby: Vec<_> = state
            .links
            .values()
            .map(|link| {
                let typing = link.typing.get();
                (link, typing.filter(|(_, at)| at.elapsed() < TYPING_FOR))
            })
            .map(|(link, typing)| Nearby {
                id: hex(link.peer.key.as_bytes()),
                username: link.peer.username.clone(),
                short_code: link.peer.key.short_code(),
                route: link.route,
                typing: matches!(typing, Some((None, _))),
                typing_in: typing.and_then(|(group, _)| group).map(|group| hex(&group)),
            })
            .collect();
        nearby.sort_by(|a, b| (&a.username, &a.id).cmp(&(&b.username, &b.id)));
        Ok(Snapshot {
            version: VERSION,
            session: state.core.session().clone(),
            reduced_motion: state.core.reduced_motion()?,
            background: state.core.background_wanted()?,
            relay: state.core.relay_wanted()?,
            shows_typing: state.core.shows_typing()?,
            shows_seen: state.core.shows_seen()?,
            shows_last_seen: state.core.shows_last_seen()?,
            auto_download: state.core.auto_download()?,
            notification_detail: state.core.notification_detail()?,
            findable_by_name: state.core.findable_by_name()?,
            picture: state.core.picture()?,
            app_lock: state.core.app_lock_digits()?,
            app_lock_retry_at_ms: state.core.app_lock_retry_at_ms()?,
            waiting: state.core.unfinished_states()?.len(),
            keep_days: state.core.keep_days()?,
            carried: state.core.carried_count()?,
            unread_alerts: state.core.unread_alerts()?,
            lan: state.lan_state(),
            bluetooth: state.bluetooth_state,
            internet: state.internet_state(),
            code: state.core.our_key().ok().map(|key| code::write(&key)),
            expected: state
                .core
                .expected()?
                .iter()
                .map(|key| Expected {
                    id: hex(key.as_bytes()),
                    short_code: key.short_code(),
                })
                .collect(),
            nearby,
            conversations: state.core.conversations()?,
            groups: state.core.groups()?,
        })
    }

    pub fn create_profile(&self, username: &str) -> Result<(), CoreError> {
        self.state().core.create_profile(username)?;
        self.restart_lan()?;
        self.restart_internet()
    }

    /// A sealed backup of the identity and the messages, for the person to save.
    pub fn export_backup(&self, passphrase: &str) -> Result<Vec<u8>, CoreError> {
        self.state().core.export_backup(passphrase)
    }

    /// On a device without an identity. Every connection starts off again,
    /// as on a new device, and the person turns on what they want here.
    pub fn restore_backup(&self, file: &[u8], passphrase: &str) -> Result<(), CoreError> {
        {
            let mut state = self.state();
            state.core.restore_backup(file, passphrase)?;
            state.core.set_lan_wanted(false)?;
            state.core.set_internet_wanted(false)?;
            state.core.set_bluetooth_wanted(false)?;
            state.core.set_background_wanted(false)?;
        }
        self.restart_lan()?;
        self.restart_internet()?;
        self.check_bluetooth()
    }

    pub fn rename(&self, username: &str) -> Result<(), CoreError> {
        let mut state = self.state();
        state.core.rename(username)?;
        // Linked devices learn the new name when they connect again.
        state.close_all();
        drop(state);
        self.spawn_name_record();
        Ok(())
    }

    pub fn set_picture(&self, picture: u32) -> Result<(), CoreError> {
        self.state().core.set_picture(picture)?;
        self.changed();
        Ok(())
    }

    pub fn set_findable_by_name(&self, findable: bool) -> Result<(), CoreError> {
        self.state().core.set_findable_by_name(findable)?;
        self.changed();
        self.spawn_name_record();
        Ok(())
    }

    /// The contact code that the person with this username has made findable.
    /// Waits for the lookup server, so never call it while holding the state.
    pub fn find_by_name(&self, name: &str) -> Result<String, CoreError> {
        let name = Username::parse(name).map_err(CoreError::Username)?;
        let (records, ours) = {
            let state = self.state();
            let internet = state.internet.as_ref().ok_or(CoreError::InternetOff)?;
            let records = internet.records().map_err(|_| CoreError::LookupFailed)?;
            (records, state.core.our_key()?)
        };
        let text = records
            .read(&directory::key(&name))
            .map_err(|_| CoreError::LookupFailed)?
            .ok_or(CoreError::NameNotFound)?;
        let key = code::read(&text).ok_or(CoreError::NameNotFound)?;
        if key == ours {
            return Err(CoreError::OwnCode);
        }
        Ok(code::write(&key))
    }

    fn spawn_name_record(&self) {
        let node = Arc::downgrade(&self.0);
        thread::spawn(move || {
            if let Some(shared) = node.upgrade() {
                Self(shared).update_name_record();
            }
        });
    }

    /// Writes our code under our name while that is allowed, and empties the
    /// record of a name that is no longer ours or no longer findable.
    fn update_name_record(&self) {
        let _one_at_a_time = self.0.naming.lock().unwrap_or_else(PoisonError::into_inner);
        let (records, wanted, listed) = {
            let state = self.state();
            let Some(records) = state.internet.as_ref().and_then(|internet| internet.records().ok())
            else {
                return;
            };
            let wanted = match (state.core.session(), state.core.findable_by_name(), state.core.our_key()) {
                (Session::Ready { profile }, Ok(true), Ok(key)) => Some((profile.username.clone(), code::write(&key))),
                _ => None,
            };
            let Ok(listed) = state.core.listed_name() else {
                return;
            };
            (records, wanted, listed)
        };
        let record = |name: &str, text: Option<&str>| {
            let name = Username::parse(name).ok()?;
            records.publish(&directory::seed(&name), text).ok()
        };
        if let Some(old) = listed.filter(|old| wanted.as_ref().is_none_or(|(name, _)| name != old)) {
            if record(&old, None).is_none() {
                return;
            }
            let _ = self.state().core.set_listed_name(None);
        }
        if let Some((name, text)) = wanted
            && record(&name, Some(&text)).is_some()
        {
            let _ = self.state().core.set_listed_name(Some(&name));
        }
    }

    pub fn set_reduced_motion(&self, enabled: bool) -> Result<(), CoreError> {
        self.state().core.set_reduced_motion(enabled)
    }

    pub fn set_background(&self, enabled: bool) -> Result<(), CoreError> {
        self.state().core.set_background_wanted(enabled)
    }

    pub fn set_relay(&self, enabled: bool) -> Result<(), CoreError> {
        let state = self.state();
        state.core.set_relay_wanted(enabled)?;
        // Linked devices learn about it when they connect again.
        state.close_all();
        Ok(())
    }

    /// Called from any thread for each new message. It gets no details, because
    /// notifications can be read on a locked screen.
    pub fn notify_with(&self, on_news: impl Fn(Arrival) + Send + Sync + 'static) {
        let _ = self.0.on_news.set(Box::new(on_news));
    }

    pub fn console(&self, input: &str) -> Output {
        if input.trim().eq_ignore_ascii_case("links") {
            return Output::Text(self.steps());
        }
        let state = self.state();
        let mut peers: Vec<_> = state
            .links
            .values()
            .map(|link| console::Linked {
                id: hex(link.peer.key.as_bytes()),
                name: link.peer.username.clone(),
                code: link.peer.key.short_code(),
                route: link.route,
                carries: link.peer.carries,
            })
            .collect();
        peers.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        console::run(
            &state.core,
            state.lan_state(),
            state.bluetooth_state,
            state.internet_state(),
            &peers,
            input,
        )
    }

    pub fn set_lan(&self, enabled: bool) -> Result<(), CoreError> {
        let unchanged = {
            let state = self.state();
            state.core.set_lan_wanted(enabled)?;
            enabled && state.lan.is_some()
        };
        if unchanged {
            return Ok(());
        }
        self.restart_lan()
    }

    fn restart_lan(&self) -> Result<(), CoreError> {
        let mut state = self.state();
        state.lan = None;
        state.lan_failed = false;
        state.close_links(Route::Lan);
        let ready = matches!(state.core.session(), Session::Ready { .. });
        if ready && state.core.lan_wanted()? {
            let config = Config {
                listen: self.0.listen,
                listen_address: Ipv4Addr::UNSPECIFIED,
                search: true,
            };
            let node = Arc::downgrade(&self.0);
            let started = Lan::start(
                config,
                Arc::new(move |stream, ours| serve_tcp(&node, stream, ours)),
            );
            state.lan_failed = started.is_err();
            state.lan = started.ok();
        }
        Ok(())
    }

    pub fn set_internet(&self, enabled: bool) -> Result<(), CoreError> {
        let unchanged = {
            let state = self.state();
            state.core.set_internet_wanted(enabled)?;
            enabled && state.internet.is_some()
        };
        if unchanged {
            return Ok(());
        }
        self.restart_internet()
    }

    fn restart_internet(&self) -> Result<(), CoreError> {
        let mut state = self.state();
        state.internet = None;
        state.internet_failed = false;
        state.close_links(Route::Internet);
        let ready = matches!(state.core.session(), Session::Ready { .. });
        if ready && state.core.internet_wanted()? {
            let secret = state.core.unlocked()?.identity.secret();
            let [wanted, serving, telling] = [(); 3].map(|()| Arc::downgrade(&self.0));
            let started = Internet::start(
                &secret,
                Arc::new(move || {
                    let keys = wanted
                        .upgrade()
                        .map(|shared| Self(shared).state().to_dial());
                    keys.and_then(Result::ok).unwrap_or_default()
                }),
                Arc::new(move |stream| serve_internet(&serving, stream)),
                Arc::new(move || {
                    if let Some(shared) = telling.upgrade() {
                        Self(shared).changed();
                    }
                }),
            );
            state.internet_failed = started.is_err();
            state.internet = started.ok();
            if state.internet.is_some() {
                drop(state);
                self.spawn_name_record();
            }
        }
        Ok(())
    }

    /// Adds the person whose code this is, as soon as they can be reached.
    pub fn add_by_code(&self, text: &str) -> Result<(), CoreError> {
        let key = code::read(text).ok_or(CoreError::BadCode)?;
        let state = self.state();
        match state.links.get(&key) {
            Some(link) => {
                state.core.add_contact(&link.peer)?;
                state.pump(&key)
            }
            None => state.core.expect(&key).map(|_| ()),
        }
    }

    pub fn stop_expecting(&self, id: &str) -> Result<(), CoreError> {
        self.state()
            .core
            .stop_expecting(&parse_key(id)?)
            .map(|_| ())
    }

    /// Makes Bluetooth available. It stays off until `set_bluetooth`.
    pub fn use_bluetooth(&self, radio: Arc<dyn Radio>) {
        if self.0.radio.set(radio).is_err() {
            return;
        }
        let shared = Arc::downgrade(&self.0);
        thread::spawn(move || {
            while let Some(shared) = shared.upgrade() {
                let _ = Self(shared).check_bluetooth();
                thread::sleep(BLUETOOTH_CHECK);
            }
        });
    }

    pub fn set_bluetooth(&self, enabled: bool) -> Result<(), CoreError> {
        self.state().core.set_bluetooth_wanted(enabled)?;
        self.check_bluetooth()
    }

    /// Starts, stops or restarts Bluetooth to match what the person wants and
    /// what the system allows at this moment.
    fn check_bluetooth(&self) -> Result<(), CoreError> {
        let _turn = self
            .0
            .radio_turn
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (wanted, running) = {
            let state = self.state();
            let ready = matches!(state.core.session(), Session::Ready { .. });
            (
                ready && state.core.bluetooth_wanted()?,
                state.bluetooth.clone(),
            )
        };
        let result = match (wanted, &running, self.0.radio.get()) {
            (false, _, _) => None,
            (true, _, None) => Some(Err(Problem::Unsupported)),
            (true, Some(running), _) => Some(match running.problem() {
                None => Ok(Arc::clone(running)),
                Some(problem) => Err(problem),
            }),
            (true, None, Some(radio)) => {
                let node = Arc::downgrade(&self.0);
                Some(radio.start(Arc::new(move |stream| serve_bluetooth(&node, stream))))
            }
        };
        let mut state = self.state();
        let before = state.bluetooth_state;
        (state.bluetooth_state, state.bluetooth) = match result {
            None => (BluetoothState::Off, None),
            Some(Ok(running)) => (BluetoothState::On, Some(running)),
            Some(Err(problem)) => (problem.into(), None),
        };
        let now = state.bluetooth_state;
        if now != BluetoothState::On {
            state.close_links(Route::Bluetooth);
        }
        drop(state);
        // Stopping it may wait for the system, so do that without the lock.
        drop(running);
        if now != before {
            self.changed();
        }
        Ok(())
    }

    /// Connects to `address:port` on networks where searching does not work.
    pub fn connect_to(&self, address: &str) -> Result<(), CoreError> {
        let address: SocketAddr = address.trim().parse().map_err(|_| CoreError::BadAddress)?;
        if !self.snapshot()?.lan.eq(&LanState::On) {
            return Err(CoreError::LanUnavailable);
        }
        let stream = finalhope_lan::open(address).map_err(|error| match error.kind() {
            std::io::ErrorKind::InvalidInput => CoreError::BadAddress,
            _ => CoreError::NoAnswer,
        })?;
        let node = Arc::downgrade(&self.0);
        thread::spawn(move || serve_tcp(&node, stream, true));
        Ok(())
    }

    pub fn lan_port(&self) -> Option<u16> {
        self.state()
            .lan
            .as_ref()
            .map(Lan::port)
            .filter(|port| *port != 0)
    }

    /// Adds a connected device to the contacts, or accepts a request.
    pub fn add_contact(&self, id: &str) -> Result<(), CoreError> {
        let key = parse_key(id)?;
        let state = self.state();
        match state.links.get(&key) {
            Some(link) => {
                state.core.add_contact(&link.peer)?;
                state.pump(&key)
            }
            None => state.core.accept_contact(&key),
        }
    }

    pub fn block_contact(&self, id: &str) -> Result<(), CoreError> {
        let key = parse_key(id)?;
        let mut state = self.state();
        state.core.block_contact(&key)?;
        if let Some(link) = state.links.remove(&key) {
            (link.close)();
        }
        Ok(())
    }

    pub fn set_verified(&self, id: &str, verified: bool) -> Result<(), CoreError> {
        self.state().core.set_verified(&parse_key(id)?, verified)
    }

    /// Opens a conversation and marks it as read.
    pub fn messages(&self, id: &str) -> Result<Vec<Message>, CoreError> {
        self.latest_messages(id, messaging::SHOWN_MESSAGES)
    }

    /// The same, with at most `limit` messages.
    pub fn latest_messages(&self, id: &str, limit: u32) -> Result<Vec<Message>, CoreError> {
        let key = parse_key(id)?;
        let (messages, was_unread) = {
            let state = self.state();
            (
                state.core.messages(&key, limit)?,
                state.core.mark_read(&key)?,
            )
        };
        if was_unread {
            self.changed();
        }
        Ok(messages)
    }

    /// Finds messages in all conversations and groups, newest first. Everything
    /// else can go on in between.
    pub fn search(&self, words: &str) -> Result<Vec<Found>, CoreError> {
        let mut search = Search::new(words);
        while self.state().core.search(&mut search)? {}
        Ok(search.found)
    }

    /// Stops or allows notifications about a contact's or a group's messages.
    pub fn set_muted(&self, id: &str, muted: bool) -> Result<(), CoreError> {
        let state = self.state();
        match parse_group(id) {
            Ok(group) => state.core.set_muted(&group, muted),
            Err(_) => state.core.set_muted(parse_key(id)?.as_bytes(), muted),
        }
    }

    pub fn send_text(&self, id: &str, text: &str) -> Result<(), CoreError> {
        let key = parse_key(id)?;
        let state = self.state();
        state.core.queue_text(&key, text, None)?;
        state.pump(&key)
    }

    /// Sends a text that answers the message `reply_to` (its ID as shown) in this conversation.
    pub fn send_reply(&self, id: &str, text: &str, reply_to: &str) -> Result<(), CoreError> {
        let key = parse_key(id)?;
        // A message ID is written like a group's.
        let answered = parse_group(reply_to).map_err(|_| CoreError::UnknownMessage)?;
        let state = self.state();
        state.core.queue_text(&key, text, Some(answered))?;
        state.pump(&key)
    }

    /// Tells a linked contact, or those in a group, that the person is writing,
    /// or stopped. This is never stored, and never sent through others.
    pub fn typing(&self, id: &str, now: bool) -> Result<(), CoreError> {
        let state = self.state();
        if let Ok(group) = parse_group(id) {
            if state.core.shows_typing()? {
                for key in state.core.group_receivers(&group)?.1 {
                    if let Some(link) = state.links.get(&key) {
                        link.send(Packet::GroupTyping(group, now));
                    }
                }
            }
            return Ok(());
        }
        let key = parse_key(id)?;
        if let Some(link) = state.links.get(&key)
            && state.core.shows_typing()?
            && state.core.is_added(&key)?
        {
            link.send(Packet::Typing(now));
        }
        Ok(())
    }

    pub fn set_shows_typing(&self, shown: bool) -> Result<(), CoreError> {
        self.state().core.set_shows_typing(shown)
    }

    /// Checks the app lock's PIN.
    pub fn unlock(&self, pin: &str) -> Result<(), CoreError> {
        self.state().core.unlock(pin)
    }

    /// Turns the app lock on, changes its PIN, or turns it off (`pin` is `None`).
    pub fn set_app_lock(&self, current: Option<&str>, pin: Option<&str>) -> Result<(), CoreError> {
        self.state().core.set_app_lock(current, pin)?;
        self.changed();
        Ok(())
    }

    pub fn set_notification_detail(&self, detail: &str) -> Result<(), CoreError> {
        self.state().core.set_notification_detail(detail)?;
        self.changed();
        Ok(())
    }

    pub fn set_shows_seen(&self, shown: bool) -> Result<(), CoreError> {
        self.state().core.set_shows_seen(shown)?;
        self.changed();
        Ok(())
    }

    pub fn set_shows_last_seen(&self, shown: bool) -> Result<(), CoreError> {
        self.state().core.set_shows_last_seen(shown)?;
        self.changed();
        Ok(())
    }

    pub fn set_auto_download(&self, on: bool) -> Result<(), CoreError> {
        self.state().core.set_auto_download(on)?;
        self.changed();
        Ok(())
    }

    pub fn contact_info(&self, id: &str) -> Result<crate::ContactInfo, CoreError> {
        self.state().core.contact_info(&parse_key(id)?)
    }

    /// Deletes the messages with a contact, or in a group, on this device only.
    pub fn delete_messages(&self, id: &str) -> Result<(), CoreError> {
        let state = self.state();
        match parse_group(id) {
            Ok(group) => {
                state.core.delete_group_messages(&group)?;
                state.settle()
            }
            Err(_) => {
                let key = parse_key(id)?;
                if let Some(link) = state.links.get(&key) {
                    *link.getting.borrow_mut() = None;
                }
                state.core.delete_messages(&key)?;
                state.pump(&key)
            }
        }
    }

    pub fn set_keep_days(&self, days: u32) -> Result<(), CoreError> {
        self.state().core.set_keep_days(days)
    }

    /// Deletes one message with a contact, or in a group, on this device only.
    pub fn delete_message(
        &self,
        chat: &str,
        message: &str,
        outgoing: bool,
    ) -> Result<(), CoreError> {
        let id = parse_group(message).map_err(|_| CoreError::NotAllowed)?;
        let state = self.state();
        if let Ok(group) = parse_group(chat) {
            state.core.delete_group_message(&group, &id, outgoing)?;
            // Someone may have to be told about a file.
            return state.settle();
        }
        let key = parse_key(chat)?;
        if let Some(link) = state.links.get(&key) {
            link.getting.borrow_mut().take_if(|now| now.id == id);
        }
        state.core.delete_message(&key, &id, outgoing)?;
        state.pump(&key)
    }

    pub fn files(&self) -> Result<FileList, CoreError> {
        self.state().core.file_list()
    }

    /// A received file as a picture, to show it. Nothing is saved.
    pub fn picture(&self, id: &str, message: &str) -> Result<Picture, CoreError> {
        let key = parse_key(id)?;
        let file = parse_group(message).map_err(|_| CoreError::FileUnavailable)?;
        let stored = self.state().core.stored_file(&key, &file, true)?;
        stored.picture()
    }

    fn upload(&self) -> MutexGuard<'_, Option<Upload>> {
        self.0.upload.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts copying a file into the app, to offer it to a contact or a group.
    /// Returns a number for the next steps. Only one file is copied at a time.
    pub fn begin_file(&self, id: &str, name: &str, size: u64) -> Result<u64, CoreError> {
        let to = match parse_group(id) {
            Ok(group) => To::Group(group),
            Err(_) => To::Contact(parse_key(id)?),
        };
        let mut upload = self.upload();
        *upload = None;
        let mut state = self.state();
        let token = state.next_number;
        state.next_number += 1;
        *upload = Some(state.core.begin_file(to, name, size, token)?);
        Ok(token)
    }

    /// Every part except the last must be a multiple of `PIECE_BYTES`.
    pub fn add_file_part(&self, token: u64, part: &[u8]) -> Result<(), CoreError> {
        self.upload()
            .as_mut()
            .filter(|upload| upload.token == token)
            .ok_or(CoreError::FileUnavailable)?
            .add(part)
    }

    /// Offers the file. Nothing is sent before the other person accepts it.
    pub fn finish_file(&self, token: u64) -> Result<(), CoreError> {
        let upload = self
            .upload()
            .take_if(|upload| upload.token == token)
            .ok_or(CoreError::FileUnavailable)?;
        let state = self.state();
        let people = state.core.offer_file(upload)?;
        Self::tell(&state, people)
    }

    pub fn drop_file(&self, token: u64) {
        self.upload().take_if(|upload| upload.token == token);
    }

    /// `accept`, `pause` or `stop`, for the file that a message offers. For one
    /// that we offered in a group, `id` is the group, and only `stop` is possible.
    pub fn answer_file(
        &self,
        id: &str,
        message: &str,
        outgoing: bool,
        answer: &str,
    ) -> Result<(), CoreError> {
        let file = parse_group(message).map_err(|_| CoreError::FileUnavailable)?;
        let state = self.state();
        if parse_group(id).is_ok() {
            if !outgoing || answer != "stop" {
                return Err(CoreError::FileUnavailable);
            }
            let people = state.core.stop_group_file(&file)?;
            return Self::tell(&state, people);
        }
        let key = parse_key(id)?;
        if let Some(link) = state.links.get(&key) {
            link.getting.borrow_mut().take_if(|now| now.id == file);
        }
        state.core.answer_file(&key, &file, outgoing, answer)?;
        state.pump(&key)
    }

    /// Writes a received file where the person wants it. `open` gets its name,
    /// which is safe to use. If this fails, what was written must be deleted.
    pub fn save_file<W: Write>(
        &self,
        id: &str,
        message: &str,
        open: impl FnOnce(&str) -> Result<W, CoreError>,
    ) -> Result<(), CoreError> {
        let key = parse_key(id)?;
        let file = parse_group(message).map_err(|_| CoreError::FileUnavailable)?;
        let stored = self.state().core.stored_file(&key, &file, true)?;
        let mut to = open(&stored.name)?;
        match stored.read_into(&mut to)? {
            Checked::Good => to.flush().map_err(|_| CoreError::NoSpace),
            _ => Err(CoreError::FileUnavailable),
        }
    }

    /// Checks a complete file. This takes a while, so nothing is locked.
    fn check_file(&self, peer: &Peer, number: u64, stored: &Stored) -> Result<(), CoreError> {
        let result = stored.read_into(std::io::sink());
        let state = self.state();
        state.core.file_checked(peer, stored, &result)?;
        if let Some(link) = state.links.get(&peer.key).filter(|l| l.number == number) {
            *link.getting.borrow_mut() = None;
        }
        state.pump(&peer.key)
    }

    /// Sends a place to one contact, once.
    pub fn send_place(&self, id: &str, place: &SharedPlace) -> Result<(), CoreError> {
        let key = parse_key(id)?;
        let state = self.state();
        state.core.queue_place(&key, place)?;
        state.pump(&key)
    }

    /// Sends an emergency alert to every contact. `alert` is a name from
    /// `finalhope_protocol::packet::Alert`.
    pub fn send_alert(&self, alert: &str, text: &str) -> Result<(), CoreError> {
        let state = self.state();
        for key in state.core.queue_alert(alert, text)? {
            state.pump(&key)?;
        }
        Ok(())
    }

    /// Lists sent and received alerts and marks them as read.
    pub fn alerts(&self) -> Result<Vec<AlertNote>, CoreError> {
        let (alerts, was_unread) = {
            let state = self.state();
            (state.core.alerts()?, state.core.mark_alerts_read()?)
        };
        if was_unread {
            self.changed();
        }
        Ok(alerts)
    }

    fn tell(state: &State, people: Vec<PublicKey>) -> Result<(), CoreError> {
        people.iter().try_for_each(|key| state.pump(key))
    }

    /// Makes a group and invites these contacts. Returns its ID.
    pub fn create_group(&self, name: &str, people: &[String]) -> Result<String, CoreError> {
        let people = people
            .iter()
            .map(|id| parse_key(id))
            .collect::<Result<Vec<_>, _>>()?;
        let state = self.state();
        let (id, people) = state.core.create_group(name, &people)?;
        Self::tell(&state, people)?;
        Ok(hex(&id))
    }

    pub fn invite_to_group(&self, group: &str, id: &str) -> Result<(), CoreError> {
        let state = self.state();
        let people = state.core.invite(&parse_group(group)?, &parse_key(id)?)?;
        Self::tell(&state, people)
    }

    pub fn remove_from_group(&self, group: &str, id: &str) -> Result<(), CoreError> {
        let state = self.state();
        let people = state.core.remove(&parse_group(group)?, &parse_key(id)?)?;
        Self::tell(&state, people)
    }

    /// Accepts an invitation, or declines it, leaves, or closes our own group.
    pub fn answer_group(&self, group: &str, join: bool) -> Result<(), CoreError> {
        let state = self.state();
        let people = state.core.answer_group(&parse_group(group)?, join)?;
        Self::tell(&state, people)
    }

    pub fn send_group_text(&self, group: &str, text: &str) -> Result<(), CoreError> {
        let state = self.state();
        let people = state.core.queue_group_text(&parse_group(group)?, text)?;
        Self::tell(&state, people)
    }

    /// Opens a group and marks it as read.
    pub fn group_messages(&self, group: &str) -> Result<Vec<GroupMessage>, CoreError> {
        self.latest_group_messages(group, groups::SHOWN_MESSAGES)
    }

    /// The same, with at most `limit` messages.
    pub fn latest_group_messages(
        &self,
        group: &str,
        limit: u32,
    ) -> Result<Vec<GroupMessage>, CoreError> {
        let id = parse_group(group)?;
        let (messages, was_unread) = {
            let state = self.state();
            (
                state.core.group_messages(&id, limit)?,
                state.core.mark_group_read(&id)?,
            )
        };
        if was_unread {
            self.changed();
        }
        Ok(messages)
    }

    /// Runs one link until it ends. Works over any byte stream, so other
    /// transports use it too. `close` must make reading and writing fail.
    pub fn serve(
        &self,
        reader: impl Read,
        writer: impl Write + Send + 'static,
        route: Route,
        opened_by_us: bool,
        close: Close,
        ready: impl FnOnce(),
    ) {
        let Some((peer, number, mut receiver)) =
            self.join(reader, writer, route, opened_by_us, &close, ready)
        else {
            close();
            return;
        };
        self.changed();
        let mut recent = VecDeque::new();
        let mut told = Instant::now();
        while let Ok(bytes) = receiver.receive() {
            // Unknown packets may come from a newer version: skip them.
            let packet = Packet::decode(&bytes);
            let part = matches!(
                packet,
                Some(Packet::FileWant { .. } | Packet::FilePiece { .. })
            );
            let quiet = matches!(packet, None | Some(Packet::Ping));
            let Ok(handled) = packet.map_or(Ok(Handled::default()), |packet| {
                self.handle(&peer, number, packet)
            }) else {
                break;
            };
            let now = Instant::now();
            if !handled.wanted {
                recent.push_back(now);
            }
            while recent.front().is_some_and(|at| now - *at > FLOOD_WINDOW) {
                recent.pop_front();
            }
            if recent.len() > FLOOD_PACKETS {
                break;
            }
            if let (Some(arrival), Some(notify)) = (handled.arrival, self.0.on_news.get()) {
                notify(arrival);
            }
            let checked = handled.check.is_some();
            if let Some(stored) = handled.check
                && self.check_file(&peer, number, &stored).is_err()
            {
                break;
            }
            if checked || (!quiet && (!part || told.elapsed() > PROGRESS_EVERY)) {
                told = Instant::now();
                self.changed();
            }
        }
        close();
        self.step(0, route, opened_by_us, &format!("link {number} ended"));
        {
            let mut state = self.state();
            if state
                .links
                .get(&peer.key)
                .is_some_and(|link| link.number == number)
                && let Some(link) = state.links.remove(&peer.key)
            {
                let _ = state.link_ended(&link);
            }
        }
        self.changed();
    }

    /// Notes one step of a connection for the `links` console command.
    fn step(&self, attempt: u64, route: Route, opened_by_us: bool, what: &str) {
        let by = if opened_by_us {
            "we opened"
        } else {
            "they opened"
        };
        let mut steps = self.0.steps.lock().unwrap_or_else(PoisonError::into_inner);
        if steps.len() >= MAX_STEPS {
            steps.pop_front();
        }
        steps.push_back((
            Instant::now(),
            format!("#{attempt} {}, {by}: {what}", console::route_name(route)),
        ));
    }

    fn steps(&self) -> String {
        let steps = self.0.steps.lock().unwrap_or_else(PoisonError::into_inner);
        if steps.is_empty() {
            return "No connections since the app started.".into();
        }
        steps
            .iter()
            .map(|(at, what)| format!("{:>6}s ago  {what}", at.elapsed().as_secs()))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn join<R: Read>(
        &self,
        reader: R,
        writer: impl Write + Send + 'static,
        route: Route,
        opened_by_us: bool,
        close: &Close,
        ready: impl FnOnce(),
    ) -> Option<(Peer, u64, finalhope_channel::Receiver<R>)> {
        let attempt = self
            .0
            .next_attempt
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let step = |what: &str| self.step(attempt, route, opened_by_us, what);
        step("started");
        let (identity, hello) = {
            let state = self.state();
            let identity = Arc::clone(&state.core.unlocked().ok()?.identity);
            (identity, state.core.hello().ok()?)
        };
        let Ok(mut channel) = connect(reader, writer, &identity, opened_by_us) else {
            step("the secure handshake failed");
            return None;
        };
        if channel.peer == identity.public_key() {
            step("it was this device itself");
            return None;
        }
        if channel.sender.send(&hello.encode()).is_err() {
            step("sending our hello failed");
            return None;
        }
        step("hello sent, waiting for theirs");
        let Some(Packet::Hello {
            username,
            bundle,
            carries,
            picture,
            hides_seen,
        }) = channel
            .receiver
            .receive()
            .ok()
            .and_then(|bytes| Packet::decode(&bytes))
        else {
            step("their hello did not come");
            return None;
        };
        ready();
        step("hello received, waiting for the app");

        let mut state = self.state();
        // Of two links opened at the same moment, both sides must keep the same
        // one, and they may see them in a different order.
        let better = |link: &Link| {
            link.route > route
                || (link.route == route && link.started.elapsed() < TWINS && link.tag < channel.tag)
        };
        if state.links.get(&channel.peer).is_some_and(better)
            || (route == Route::Bluetooth && state.bluetooth_state != BluetoothState::On)
            || (route == Route::Internet && state.internet.is_none())
        {
            step("dropped: a better link exists, or this route is off");
            return None;
        }
        let peer = match state.core.meet(channel.peer, &username, bundle, carries, picture, hides_seen) {
            Ok(peer) => peer,
            Err(error) => {
                step(&format!(
                    "could not save the other device: {}",
                    error.code()
                ));
                return None;
            }
        };
        let (out, queue) = sync_channel(OUT_QUEUE);
        let number = state.next_number;
        state.next_number += 1;
        let link = Link {
            number,
            started: Instant::now(),
            tag: channel.tag,
            route,
            peer: peer.clone(),
            out,
            close: Arc::clone(close),
            offered: RefCell::default(),
            getting: RefCell::default(),
            typing: Cell::default(),
        };
        let _ = state.core.saw(peer.key.as_bytes());
        // Otherwise the newest link wins: the older one may already be dead.
        if let Some(old) = state.links.insert(peer.key, link) {
            (old.close)();
            state.link_ended(&old).ok()?;
        }
        let sender = channel.sender;
        let close = Arc::clone(close);
        let part_bytes = match route {
            Route::Bluetooth => BLUETOOTH_PART_BYTES,
            Route::Internet => INTERNET_PART_BYTES,
            Route::Lan => usize::MAX,
        };
        thread::spawn(move || write_packets(sender, &queue, part_bytes, &close));
        if state.pump(&peer.key).is_err() {
            state.links.remove(&peer.key);
            step("dropped: waiting messages could not be read");
            return None;
        }
        step(&format!("linked as link {number}"));
        Some((peer, number, channel.receiver))
    }

    fn handle(&self, peer: &Peer, number: u64, packet: Packet) -> Result<Handled, CoreError> {
        let state = self.state();
        // A replaced link must not touch the new link's messages.
        let Some(link) = state
            .links
            .get(&peer.key)
            .filter(|link| link.number == number)
        else {
            return Err(CoreError::NotReady);
        };
        match packet {
            Packet::Envelope(bytes) => {
                let received = state.core.receive(peer, &bytes)?;
                for reply in received.replies {
                    link.send(reply);
                }
                link.offered.borrow_mut().extend(received.carried);
                for key in received.pump {
                    state.pump(&key)?;
                }
                state.drop_ended(link)?;
                // A file that starts by itself (1.5.0) is asked for at once, not at the next ping.
                state.ask_for_file(link)?;
                return Ok(Handled {
                    arrival: received.arrival,
                    ..Handled::default()
                });
            }
            Packet::Accepted(id) if link.offered.borrow().contains(&id) => {
                state.core.carried_accepted(peer, &id)?;
            }
            Packet::Rejected(id, reason) if link.offered.borrow().contains(&id) => {
                state.core.carried_rejected(peer, &id, reason)?;
            }
            Packet::Accepted(id) => state.core.accepted(peer, &id)?,
            Packet::Rejected(id, reason) => {
                if state.core.rejected(peer, &id, reason)? {
                    state.pump(&peer.key)?;
                }
            }
            // Also retries anything the other device was too busy for.
            Packet::Ping => {
                link.getting.borrow_mut().take_if(|now| now.is_stuck());
                state.pump(&peer.key)?;
            }
            Packet::Typing(now) => {
                let known = state.core.is_added(&peer.key)?;
                link.typing
                    .set((now && known).then(|| (None, Instant::now())));
            }
            Packet::GroupTyping(group, now) => {
                let known = state.core.is_added(&peer.key)?
                    && state.core.may_write(&peer.key, &group, 0).is_ok();
                link.typing
                    .set((now && known).then(|| (Some(group), Instant::now())));
            }
            Packet::FileWant { file, first, count } => {
                for packet in state.core.serve_file(peer, &file, first, count)? {
                    link.send(packet);
                }
            }
            Packet::FilePiece {
                file,
                index,
                offset,
                data,
            } => {
                return state.take_piece(link, &file, (index, offset), &data);
            }
            Packet::FileGone(id) => {
                link.getting.borrow_mut().take_if(|now| now.id == id);
                state.core.file_gone(peer, &id)?;
                state.pump(&peer.key)?;
            }
            Packet::Hello { .. } => return Err(CoreError::NotReady),
        }
        Ok(Handled::default())
    }
}

impl Link {
    fn send(&self, packet: Packet) {
        if self.out.try_send(packet).is_err() {
            // The other device is not keeping up. Unconfirmed messages are
            // sent again on the next link.
            (self.close)();
        }
    }
}

impl State {
    fn lan_state(&self) -> LanState {
        match (&self.lan, self.lan_failed) {
            (Some(_), _) => LanState::On,
            (None, true) => LanState::Failed,
            (None, false) => LanState::Off,
        }
    }

    fn internet_state(&self) -> InternetState {
        match (&self.internet, self.internet_failed) {
            (Some(internet), _) if internet.is_online() => InternetState::On,
            (Some(_), _) => InternetState::Waiting,
            (None, true) => InternetState::Failed,
            (None, false) => InternetState::Off,
        }
    }

    /// Contacts, and those who should become one, without a link as good as one
    /// over the internet.
    fn to_dial(&self) -> Result<Vec<[u8; 32]>, CoreError> {
        let mut keys = self.core.added_keys()?;
        keys.extend(self.core.expected()?);
        keys.retain(|key| {
            self.links
                .get(key)
                .is_none_or(|link| link.route < Route::Internet)
        });
        Ok(keys.iter().map(|key| *key.as_bytes()).collect())
    }

    fn close_all(&self) {
        for link in self.links.values() {
            (link.close)();
        }
    }

    fn close_links(&self, route: Route) {
        for link in self.links.values().filter(|link| link.route == route) {
            (link.close)();
        }
    }

    fn link_ended(&self, link: &Link) -> Result<(), CoreError> {
        self.core.saw(link.peer.key.as_bytes())?;
        self.core.offers_lost(&link.offered.borrow())?;
        self.core.link_lost(Some(&link.peer.key))
    }

    /// Sends everything that is waiting for a contact: directly if it is
    /// linked, and otherwise through linked contacts that carry messages.
    fn pump(&self, key: &PublicKey) -> Result<(), CoreError> {
        let Some(link) = self.links.get(key) else {
            return self.links.values().try_for_each(|link| self.offer(link));
        };
        let mut packets = self.core.outbox(&link.peer)?;
        packets.extend(
            self.core
                .deliver_carried(&link.peer, &mut link.offered.borrow_mut())?,
        );
        for packet in packets {
            link.send(packet);
        }
        self.ask_for_file(link)?;
        self.offer(link)
    }

    /// Starts fetching the next accepted file, unless one is on its way.
    fn ask_for_file(&self, link: &Link) -> Result<(), CoreError> {
        let mut getting = link.getting.borrow_mut();
        if getting.is_none() {
            let bluetooth = link.route == Route::Bluetooth;
            *getting = self.core.next_file(&link.peer, bluetooth)?;
            if let Some(want) = getting.as_mut().and_then(Getting::ask) {
                link.send(want);
            }
        }
        Ok(())
    }

    /// After something ended in a group: stops what is no longer wanted, and
    /// sends what there is to say about it.
    fn settle(&self) -> Result<(), CoreError> {
        for (key, link) in &self.links {
            self.drop_ended(link)?;
            self.pump(key)?;
        }
        Ok(())
    }

    /// Forgets the file that arrives now if it was cancelled.
    fn drop_ended(&self, link: &Link) -> Result<(), CoreError> {
        let mut getting = link.getting.borrow_mut();
        if let Some(now) = getting.as_ref()
            && !self.core.is_getting(&link.peer, &now.id)?
        {
            *getting = None;
        }
        Ok(())
    }

    fn take_piece(
        &self,
        link: &Link,
        id: &Id,
        (index, offset): (u64, u32),
        data: &[u8],
    ) -> Result<Handled, CoreError> {
        let mut slot = link.getting.borrow_mut();
        // After a pause, some pieces can still be on their way.
        let Some(getting) = slot.as_mut().filter(|now| now.expects(id, index, offset)) else {
            return Ok(Handled::default());
        };
        let mut handled = Handled {
            wanted: true,
            ..Handled::default()
        };
        if let Err(error) = getting.add(data) {
            *slot = None;
            drop(slot);
            self.core.file_stopped(&link.peer, id, &error)?;
            self.ask_for_file(link)?;
        } else if getting.is_complete() {
            // It stays in its place until it was checked.
            handled.check = Some(self.core.stored_file(&link.peer.key, id, false)?);
        } else if let Some(want) = getting.ask() {
            link.send(want);
        }
        Ok(handled)
    }

    fn offer(&self, link: &Link) -> Result<(), CoreError> {
        let is_linked = |key: &PublicKey| self.links.contains_key(key);
        let mut offered = link.offered.borrow_mut();
        let mut packets = self.core.offer(&link.peer, is_linked, &mut offered)?;
        packets.extend(self.core.pass_on(&link.peer, is_linked, &mut offered)?);
        drop(offered);
        for packet in packets {
            link.send(packet);
        }
        Ok(())
    }
}

/// Pieces of files wait while there is anything else to send.
fn write_packets<W: Write>(
    mut sender: Sender<W>,
    queue: &Receiver<Packet>,
    part_bytes: usize,
    close: &Close,
) {
    let mut pieces = VecDeque::new();
    while pieces.len() <= MAX_WAITING_PIECES {
        let packet = if pieces.is_empty() {
            match queue.recv_timeout(PING_EVERY) {
                Ok(packet) => packet,
                Err(RecvTimeoutError::Timeout) => Packet::Ping,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match queue.try_recv() {
                Ok(packet) => packet,
                Err(TryRecvError::Disconnected) => break,
                Err(TryRecvError::Empty) => {
                    let sent = next_part(&mut pieces, part_bytes)
                        .is_none_or(|part| sender.send(&part.encode()).is_ok());
                    if sent {
                        continue;
                    }
                    break;
                }
            }
        };
        if matches!(packet, Packet::FilePiece { .. }) {
            pieces.push_back(packet);
        } else if sender.send(&packet.encode()).is_err() {
            break;
        }
    }
    close();
}

/// Cuts a part off the first piece.
fn next_part(pieces: &mut VecDeque<Packet>, part_bytes: usize) -> Option<Packet> {
    let Some(Packet::FilePiece {
        file,
        index,
        offset,
        data,
    }) = pieces.front_mut()
    else {
        return pieces.pop_front();
    };
    let rest = data.split_off(part_bytes.min(data.len()));
    let part = Packet::FilePiece {
        file: *file,
        index: *index,
        offset: *offset,
        data: std::mem::replace(data, rest),
    };
    if data.is_empty() {
        pieces.pop_front();
    } else {
        *offset += u32::try_from(part_bytes).ok()?;
    }
    Some(part)
}

/// One socket used by the reader, the writer and whoever closes it. Copies made
/// with `try_clone` are no substitute: on Windows each has its own time limits.
#[derive(Clone)]
struct Tcp(Arc<TcpStream>);

impl Read for Tcp {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        (&*self.0).read(buffer)
    }
}

impl Write for Tcp {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        (&*self.0).write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        (&*self.0).flush()
    }
}

fn serve_tcp(node: &Weak<Shared>, stream: TcpStream, opened_by_us: bool) {
    let Some(shared) = node.upgrade() else {
        return;
    };
    let limits = stream
        .set_read_timeout(Some(HANDSHAKE_LIMIT))
        .and_then(|()| stream.set_write_timeout(Some(HANDSHAKE_LIMIT)));
    if limits.is_err() {
        return;
    }
    let stream = Tcp(Arc::new(stream));
    let (writer, control, closer) = (stream.clone(), stream.clone(), stream.clone());
    let close: Close = Arc::new(move || {
        let _ = closer.0.shutdown(std::net::Shutdown::Both);
    });
    let ready = move || {
        let _ = control.0.set_read_timeout(Some(SILENCE_LIMIT));
    };
    Node(shared).serve(stream, writer, Route::Lan, opened_by_us, close, ready);
}

fn serve_bluetooth(node: &Weak<Shared>, stream: finalhope_ble::Stream) {
    let Some(shared) = node.upgrade() else {
        (stream.close)();
        return;
    };
    let patience = stream.incoming.patience();
    Node(shared).serve(
        stream.incoming,
        stream.writer,
        Route::Bluetooth,
        stream.opened_by_us,
        stream.close,
        move || patience.set(SILENCE_LIMIT),
    );
}

fn serve_internet(node: &Weak<Shared>, stream: finalhope_internet::Stream) {
    let Some(shared) = node.upgrade() else {
        (stream.close)();
        return;
    };
    let patience = stream.reader.patience();
    Node(shared).serve(
        stream.reader,
        stream.writer,
        Route::Internet,
        stream.opened_by_us,
        stream.close,
        move || patience.set(SILENCE_LIMIT),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_are_cut_into_parts_in_order() {
        let piece = |index, offset, data: &[u8]| Packet::FilePiece {
            file: [1; 16],
            index,
            offset,
            data: data.to_vec(),
        };
        let all = || VecDeque::from([piece(5, 0, b"abcde"), piece(6, 0, b"fg")]);
        let mut pieces = all();
        let parts: Vec<_> = std::iter::from_fn(|| next_part(&mut pieces, 2)).collect();
        let cut = [
            piece(5, 0, b"ab"),
            piece(5, 2, b"cd"),
            piece(5, 4, b"e"),
            piece(6, 0, b"fg"),
        ];
        assert_eq!(parts, cut);
        let mut pieces = all();
        let whole: Vec<_> = std::iter::from_fn(|| next_part(&mut pieces, usize::MAX)).collect();
        assert_eq!(whole, Vec::from(all()));
    }
}
