//! Decides when to connect to a device that was found. Every device can both
//! find others and be found, so two of them must not keep opening a second
//! link to each other.

use std::{
    collections::HashMap,
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use crate::{INSTANCE_BYTES, Instance, PROFILE_VERSION};

const MAX_KNOWN: usize = 256;
const MAX_DIALLED: usize = 4;
/// A link that lasted this long worked, so dial again without a long wait.
const WORKED: Duration = Duration::from_secs(30);
const FIRST_WAIT: Duration = Duration::from_secs(3);
const LONGEST_WAIT: Duration = Duration::from_secs(60);
/// For a device without a number: it may be one that is linked already, since
/// systems advertise from another address than they connect from.
const LONGEST_BLIND_WAIT: Duration = Duration::from_secs(600);
/// How long the device that should not dial first waits before it does anyway:
/// the other one may be unable to search.
const YIELD_TIME: Duration = Duration::from_secs(20);
/// Added for each device by its own number, so that two waiting devices do not
/// dial at the same moment.
const YIELD_SPREAD: Duration = Duration::from_millis(30);
/// A device not heard for this long counts as new.
const FORGOTTEN: Duration = Duration::from_secs(60);
/// Searching takes radio time from open links, so with a link a device searches
/// only for the first part of each round.
const ROUND: Duration = Duration::from_secs(30);
const SEARCH: Duration = Duration::from_secs(5);

pub type Address = [u8; 6];

/// How a nearby device is recognised.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Name {
    /// It advertises its number.
    Number(Instance),
    /// Not every Bluetooth adapter can fit the number in its advertisement.
    /// Such a device gives it after connecting, in `INFO`.
    Address(Address),
}

struct Known {
    first_seen: Instant,
    last_seen: Instant,
    next_dial: Instant,
    failures: u32,
    dialled: bool,
    /// Links that this device opened to us.
    calls: u32,
    /// Learned from a device known by its address.
    number: Option<Instance>,
    /// The device with that number is marked as dialled too.
    holds_number: bool,
}

impl Known {
    fn busy(&self) -> bool {
        self.dialled || self.calls > 0
    }
}

pub struct Dialer {
    own: Instance,
    /// Whether others can read our number before they connect.
    numbered: AtomicBool,
    began: Instant,
    known: Mutex<HashMap<Name, Known>>,
}

impl Dialer {
    /// `own` is the number of this device. `numbered`: whether it is advertised.
    pub fn new(own: Instance, numbered: bool) -> Self {
        Self {
            own,
            numbered: AtomicBool::new(numbered),
            began: Instant::now(),
            known: Mutex::new(HashMap::new()),
        }
    }

    pub fn own(&self) -> Instance {
        self.own
    }

    pub fn set_numbered(&self, numbered: bool) {
        self.numbered.store(numbered, Ordering::Relaxed);
    }

    /// The value of `INFO`. Version 1.0.0 reads only its first byte.
    pub fn info(&self) -> Vec<u8> {
        [&[PROFILE_VERSION][..], &self.own].concat()
    }

    fn known(&self) -> MutexGuard<'_, HashMap<Name, Known>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether to search at this moment. Ask every few seconds.
    pub fn searches(&self) -> bool {
        self.searches_at(Instant::now())
    }

    fn searches_at(&self, now: Instant) -> bool {
        let round = now.saturating_duration_since(self.began).as_millis() % ROUND.as_millis();
        round < SEARCH.as_millis() || !self.known().values().any(Known::busy)
    }

    /// Whether to dial a device heard now. If so, `finished` must follow.
    pub fn claim(&self, name: Name) -> bool {
        self.claim_at(name, Instant::now())
    }

    fn claim_at(&self, name: Name, now: Instant) -> bool {
        let yields = match name {
            Name::Number(number) if number == self.own => return false,
            // Only one of the two should dial, or two links would compete. A
            // device whose number can't be heard dials first.
            Name::Number(number) => self.numbered.load(Ordering::Relaxed) && self.own > number,
            Name::Address(_) => true,
        };
        let patience = YIELD_TIME + YIELD_SPREAD * u32::from(self.own[0]);
        let mut known = self.known();
        let full = known
            .iter()
            .filter(|(_, device)| device.dialled && device.number.is_none())
            .count()
            >= MAX_DIALLED;
        let Some(device) = entry(&mut known, name, now) else {
            return false;
        };
        if now.saturating_duration_since(device.last_seen) > FORGOTTEN {
            device.first_seen = now;
            device.failures = 0;
            device.next_dial = now;
        }
        device.last_seen = now;
        let waits = now < device.next_dial || (yields && now < device.first_seen + patience);
        let number = device.number;
        if full || waits || device.busy() || number.is_some_and(|n| busy(&known, n)) {
            return false;
        }
        if let Some(device) = known.get_mut(&name) {
            device.dialled = true;
        }
        true
    }

    /// Takes what `INFO` says on a link that was dialled. Returns false if the
    /// link is of no use: another version, or a device that is linked already.
    pub fn accepts(&self, name: Name, info: &[u8]) -> bool {
        let Some((&PROFILE_VERSION, rest)) = info.split_first() else {
            return false;
        };
        let number = rest.get(..INSTANCE_BYTES).map(Instance::try_from);
        let (Name::Address(_), Some(Ok(number))) = (name, number) else {
            return true;
        };
        let mut known = self.known();
        let taken = number == self.own || busy(&known, number);
        if let Some(device) = known.get_mut(&name) {
            device.number = Some(number);
            device.holds_number = !taken;
        }
        if taken {
            return false;
        }
        if let Some(device) = entry(&mut known, Name::Number(number), Instant::now()) {
            device.dialled = true;
        }
        true
    }

    /// The link that was dialled has ended, or could not be opened.
    pub fn finished(&self, name: Name, lasted: Duration) {
        self.finished_at(name, lasted, Instant::now());
    }

    fn finished_at(&self, name: Name, lasted: Duration, now: Instant) {
        let mut known = self.known();
        let second = known.get_mut(&name).and_then(|device| {
            let held = std::mem::take(&mut device.holds_number);
            device.number.filter(|_| held).map(Name::Number)
        });
        for name in [Some(name), second].into_iter().flatten() {
            if let Some(device) = known.get_mut(&name) {
                device.dialled = false;
                device.failures = if lasted >= WORKED {
                    0
                } else {
                    device.failures.saturating_add(1)
                };
                let wait = FIRST_WAIT * 2_u32.pow(device.failures.min(8));
                let longest = match name {
                    Name::Number(_) => LONGEST_WAIT,
                    Name::Address(_) => LONGEST_BLIND_WAIT,
                };
                device.next_dial = now + wait.min(longest);
                device.first_seen = now;
            }
        }
    }

    /// A device opened a link to us. Nothing proves who it says it is, so this
    /// only keeps us from dialling it while that link lasts.
    pub fn called(&self, by: &[Name]) {
        let mut known = self.known();
        for name in by {
            if let Some(device) = entry(&mut known, *name, Instant::now()) {
                device.calls += 1;
            }
        }
    }

    pub fn call_ended(&self, by: &[Name]) {
        self.call_ended_at(by, Instant::now());
    }

    fn call_ended_at(&self, by: &[Name], now: Instant) {
        let mut known = self.known();
        for name in by {
            if let Some(device) = known.get_mut(name) {
                device.calls = device.calls.saturating_sub(1);
                // It dialled before, so let it dial again first.
                device.first_seen = now;
                device.next_dial = device.next_dial.max(now + FIRST_WAIT);
            }
        }
    }
}

fn busy(known: &HashMap<Name, Known>, number: Instance) -> bool {
    known.get(&Name::Number(number)).is_some_and(Known::busy)
}

fn entry(known: &mut HashMap<Name, Known>, name: Name, now: Instant) -> Option<&mut Known> {
    if known.len() >= MAX_KNOWN && !known.contains_key(&name) {
        known.retain(|_, device| device.busy());
        if known.len() >= MAX_KNOWN {
            return None;
        }
    }
    Some(known.entry(name).or_insert(Known {
        first_seen: now,
        last_seen: now,
        next_dial: now,
        failures: 0,
        dialled: false,
        calls: 0,
        number: None,
        holds_number: false,
    }))
}

/// Reads an address such as `0a:1b:2c:3d:4e:5f` at the end of `text`.
pub fn address_at_end(text: &str) -> Option<Address> {
    let mut address = [0; 6];
    let mut parts = text.rsplit([':', '-', '#']);
    for byte in address.iter_mut().rev() {
        let part = parts.next().filter(|part| part.len() == 2)?;
        *byte = u8::from_str_radix(part, 16).ok()?;
    }
    Some(address)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOW: Instance = [0; 8];
    const HIGH: Instance = [9; 8];
    const SECOND: Duration = Duration::from_secs(1);
    const NOBODY: Name = Name::Address([7; 6]);

    #[test]
    fn of_two_devices_one_dials_first() {
        let now = Instant::now();
        let (low, high) = (Name::Number(LOW), Name::Number(HIGH));
        assert!(Dialer::new(LOW, true).claim_at(high, now));
        let dialer = Dialer::new(HIGH, true);
        assert!(!dialer.claim_at(low, now));
        assert!(!dialer.claim_at(low, now + YIELD_TIME));
        assert!(
            dialer.claim_at(low, now + 21 * SECOND),
            "the other cannot search"
        );
        assert!(
            Dialer::new(HIGH, false).claim_at(low, now),
            "it waits for us"
        );
        assert!(!dialer.claim_at(high, now), "never ourselves");
    }

    #[test]
    fn a_device_without_a_number_dials_first() {
        let now = Instant::now();
        let dialer = Dialer::new(LOW, true);
        assert!(!dialer.claim_at(NOBODY, now));
        assert!(dialer.claim_at(NOBODY, now + YIELD_TIME));
    }

    #[test]
    fn a_linked_device_is_not_dialled_again() {
        let now = Instant::now();
        let high = Name::Number(HIGH);
        let dialer = Dialer::new(LOW, true);
        assert!(dialer.claim_at(high, now));
        assert!(!dialer.claim_at(high, now + 60 * SECOND));
        dialer.finished_at(high, 60 * SECOND, now + 60 * SECOND);
        assert!(!dialer.claim_at(high, now + 62 * SECOND));
        assert!(dialer.claim_at(high, now + 63 * SECOND));

        let dialer = Dialer::new(LOW, true);
        dialer.called(&[high, NOBODY]);
        for name in [high, NOBODY] {
            assert!(!dialer.claim_at(name, now + 60 * SECOND));
        }
        dialer.call_ended_at(&[high, NOBODY], now + 60 * SECOND);
        assert!(dialer.claim_at(high, now + 64 * SECOND));
    }

    #[test]
    fn a_number_learned_later_shows_a_linked_device() {
        let now = Instant::now();
        let high = Name::Number(HIGH);
        let other = Dialer::new(HIGH, false).info();
        let dialer = Dialer::new(LOW, true);
        dialer.called(&[high]);
        dialer.claim_at(NOBODY, now);
        assert!(dialer.claim_at(NOBODY, now + YIELD_TIME));
        assert!(!dialer.accepts(NOBODY, &other), "it is linked already");
        dialer.finished_at(NOBODY, Duration::ZERO, now);
        assert!(!dialer.claim_at(NOBODY, now + 50 * SECOND));
        dialer.call_ended_at(&[high], now + 50 * SECOND);
        assert!(dialer.claim_at(NOBODY, now + 51 * SECOND));
        assert!(dialer.accepts(NOBODY, &other));
        assert!(!dialer.claim_at(high, now + 100 * SECOND));
        dialer.finished_at(NOBODY, 60 * SECOND, now + 100 * SECOND);
        assert!(dialer.claim_at(high, now + 104 * SECOND));
    }

    #[test]
    fn links_leave_little_time_for_searching() {
        let dialer = Dialer::new(LOW, true);
        let seconds = || {
            (0..60)
                .filter(|n| dialer.searches_at(dialer.began + *n * SECOND))
                .count()
        };
        assert_eq!(seconds(), 60);
        dialer.called(&[NOBODY]);
        assert_eq!(seconds(), 10);
        dialer.call_ended(&[NOBODY]);
        assert_eq!(seconds(), 60);
    }

    #[test]
    fn info_names_the_version() {
        let dialer = Dialer::new(LOW, true);
        let high = Name::Number(HIGH);
        assert!(dialer.accepts(high, &[1]), "version 1.0.0 says only this");
        assert!(!dialer.accepts(high, &[2]));
        assert!(!dialer.accepts(high, &[]));
        assert!(!dialer.accepts(NOBODY, &dialer.info()), "ourselves");
    }

    #[test]
    fn failures_wait_longer_but_not_for_ever() {
        let mut now = Instant::now();
        let high = Name::Number(HIGH);
        let dialer = Dialer::new(LOW, true);
        for wait in [6, 12, 24, 48, 60, 60] {
            assert!(dialer.claim_at(high, now));
            dialer.finished_at(high, Duration::ZERO, now);
            assert!(!dialer.claim_at(high, now + (wait - 1) * SECOND));
            now += wait * SECOND;
        }
        dialer.claim_at(NOBODY, now);
        now += YIELD_TIME;
        for wait in [6, 12, 24, 48, 96, 192, 384, 600, 600] {
            assert!(dialer.claim_at(NOBODY, now));
            dialer.finished_at(NOBODY, Duration::ZERO, now);
            // It is heard all the time.
            for second in (0..wait).step_by(5) {
                assert!(!dialer.claim_at(NOBODY, now + second * SECOND));
            }
            now += wait.max(20) * SECOND;
        }
        dialer.claim_at(NOBODY, now);
        dialer.finished_at(NOBODY, Duration::ZERO, now);
        let back = now + 61 * SECOND;
        assert!(!dialer.claim_at(NOBODY, back));
        assert!(dialer.claim_at(NOBODY, back + YIELD_TIME), "it came back");
    }

    #[test]
    fn strangers_cannot_fill_the_memory_or_take_every_link() {
        let now = Instant::now();
        let dialer = Dialer::new(LOW, true);
        let dialled = (1..2_000_u64)
            .filter(|n| dialer.claim_at(Name::Number(n.to_be_bytes()), now))
            .count();
        assert_eq!(dialled, MAX_DIALLED);
        assert!(dialer.known().len() <= MAX_KNOWN);
    }

    #[test]
    fn addresses_are_read_from_system_names() {
        let expected = Some([0x0a, 0x1b, 0x2c, 0x3d, 0x4e, 0x5f]);
        assert_eq!(address_at_end("0A:1B:2C:3D:4E:5F"), expected);
        let windows = "BluetoothLE#BluetoothLE00:11:22:33:44:55-0a:1b:2c:3d:4e:5f";
        assert_eq!(address_at_end(windows), expected);
        assert_eq!(address_at_end("4e:5f"), None);
        assert_eq!(address_at_end("no address"), None);
    }
}
