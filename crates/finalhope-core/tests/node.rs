//! Two or more complete apps talking over real sockets on this computer.

use std::{
    io::{Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use finalhope_ble::{Chunks, OnStream, Problem, Radio, Running, Stream, pipe};
use finalhope_core::{
    BluetoothState, CoreError, FileInfo, Message, News, Node, PIECE_BYTES, Route, Session,
    SharedPlace,
};
use finalhope_identity::{IdentityError, KeyProtector};
use tempfile::TempDir;
use zeroize::Zeroizing;

/// Test only: hides nothing.
struct Plain;

impl KeyProtector for Plain {
    fn protect(&self, secret: &[u8]) -> Result<Vec<u8>, IdentityError> {
        Ok(secret.to_vec())
    }
    fn unprotect(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, IdentityError> {
        Ok(Zeroizing::new(sealed.to_vec()))
    }
}

struct Device {
    folder: TempDir,
    node: Node,
}

fn open(folder: &Path) -> Node {
    Node::open(folder, Box::new(Plain), false, || {}).unwrap()
}

impl Device {
    fn new(name: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let node = open(folder.path());
        node.create_profile(name).unwrap();
        Self { folder, node }
    }

    fn restart(self) -> Self {
        let Self { folder, node } = self;
        drop(node);
        let node = open(folder.path());
        Self { folder, node }
    }

    /// The ID other devices know this one by, as seen by `other`.
    fn id_at(&self, other: &Device) -> String {
        let Session::Ready { profile } = self.node.snapshot().unwrap().session else {
            panic!("no profile");
        };
        let snapshot = other.node.snapshot().unwrap();
        let nearby = snapshot.nearby.into_iter().map(|n| (n.id, n.short_code));
        let contacts = snapshot
            .conversations
            .into_iter()
            .map(|c| (c.id, c.short_code));
        nearby
            .chain(contacts)
            .find(|(_, code)| *code == profile.short_code)
            .expect("device not known")
            .0
    }

    fn messages(&self, id: &str) -> Vec<Message> {
        self.node.messages(id).unwrap()
    }

    fn texts(&self, id: &str) -> Vec<String> {
        self.messages(id).into_iter().map(|m| m.text).collect()
    }
}

fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "waiting for {what}"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

struct Wire(Vec<TcpStream>);

impl Wire {
    fn cut(&self) {
        for stream in &self.0 {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

fn serve(node: &Node, stream: TcpStream, opened_by_us: bool) -> thread::JoinHandle<()> {
    let node = node.clone();
    thread::spawn(move || {
        let writer = stream.try_clone().unwrap();
        let closer = stream.try_clone().unwrap();
        let close = Arc::new(move || {
            let _ = closer.shutdown(Shutdown::Both);
        });
        node.serve(stream, writer, Route::Lan, opened_by_us, close, || {});
    })
}

fn streams() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    (client, listener.accept().unwrap().0)
}

fn join(a: &Device, b: &Device) -> Wire {
    let (client, server) = streams();
    let wire = Wire(vec![
        client.try_clone().unwrap(),
        server.try_clone().unwrap(),
    ]);
    serve(&a.node, client, true);
    serve(&b.node, server, false);
    wire
}

fn link(a: &Device, b: &Device) -> Wire {
    let before = (nearby(a), nearby(b));
    let wire = join(a, b);
    wait("link", || nearby(a) > before.0 && nearby(b) > before.1);
    wire
}

fn nearby(device: &Device) -> usize {
    device.node.snapshot().unwrap().nearby.len()
}

/// Links both and makes them contacts.
fn friends(a: &Device, b: &Device) -> (Wire, String, String) {
    let wire = link(a, b);
    let (a_at_b, b_at_a) = (a.id_at(b), b.id_at(a));
    a.node.add_contact(&b_at_a).unwrap();
    b.node.add_contact(&a_at_b).unwrap();
    (wire, a_at_b, b_at_a)
}

fn delivered(device: &Device, id: &str) -> bool {
    device
        .messages(id)
        .iter()
        .filter(|m| m.outgoing)
        .all(|m| m.state == "delivered")
}

#[test]
fn messages_flow_both_ways_and_are_confirmed() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (_wire, a_at_b, b_at_a) = friends(&a, &b);
    for n in 0..30 {
        a.node.send_text(&b_at_a, &format!("a{n}")).unwrap();
        b.node
            .send_text(&a_at_b, &format!("b{n} <b>é🙂</b>"))
            .unwrap();
    }
    wait("receipts", || {
        delivered(&a, &b_at_a) && delivered(&b, &a_at_b)
    });
    for (device, id) in [(&a, &b_at_a), (&b, &a_at_b)] {
        let messages = device.messages(id);
        assert_eq!(messages.len(), 60);
        for (outgoing, prefix) in [(true, "own"), (false, "other")] {
            let order: Vec<u32> = messages
                .iter()
                .filter(|m| m.outgoing == outgoing)
                .map(|m| {
                    let digits = m.text[1..].chars().take_while(char::is_ascii_digit);
                    digits.collect::<String>().parse().unwrap()
                })
                .collect();
            assert_eq!(order, (0..30).collect::<Vec<_>>(), "{prefix} order");
        }
    }
}

#[test]
fn a_reply_shows_the_message_it_answers_on_both_sides() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (_wire, a_at_b, b_at_a) = friends(&a, &b);
    a.node.send_text(&b_at_a, "lunch at one?").unwrap();
    wait("the question", || b.messages(&a_at_b).len() == 1);
    let question = b.messages(&a_at_b)[0].id.clone();
    b.node.send_reply(&a_at_b, "yes", &question).unwrap();
    wait("the answer", || a.messages(&b_at_a).len() == 2);
    for (device, id, mine) in [(&a, &b_at_a, true), (&b, &a_at_b, false)] {
        let answer = device.messages(id).pop().unwrap();
        assert_eq!(answer.text, "yes");
        let quote = answer.reply.expect("a quote");
        assert_eq!((quote.id.as_str(), quote.outgoing), (question.as_str(), mine));
        assert_eq!(quote.text, "lunch at one?");
    }
    // Only a message in this conversation can be answered.
    assert!(b.node.send_reply(&a_at_b, "no", &"00".repeat(16)).is_err());
    assert!(b.node.send_reply(&a_at_b, "no", "nonsense").is_err());
}

#[test]
fn opening_a_chat_tells_the_sender_when_its_messages_were_seen() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (_wire, a_at_b, b_at_a) = friends(&a, &b);
    a.node.send_text(&b_at_a, "one").unwrap();
    a.node.send_text(&b_at_a, "two").unwrap();
    wait("receipts", || delivered(&a, &b_at_a));
    assert!(a.messages(&b_at_a).iter().all(|m| m.seen_at_ms.is_none()));
    // Bobby opens the chat.
    let before = now_ms();
    assert_eq!(b.messages(&a_at_b).len(), 2);
    wait("seen", || a.messages(&b_at_a).iter().all(|m| m.seen_at_ms.is_some()));
    let seen = a.messages(&b_at_a)[1].seen_at_ms.unwrap();
    assert!(seen >= before - 1000, "{seen} {before}");
    // Received messages are never marked as seen by us.
    assert!(b.messages(&a_at_b).iter().all(|m| m.seen_at_ms.is_none()));

    // Someone who doesn't share it isn't asked to.
    b.node.set_shows_seen(false).unwrap();
    assert!(!b.node.snapshot().unwrap().shows_seen);
    a.node.send_text(&b_at_a, "three").unwrap();
    wait("receipt", || delivered(&a, &b_at_a));
    assert_eq!(b.messages(&a_at_b).len(), 3);
    thread::sleep(Duration::from_millis(500));
    assert_eq!(a.messages(&b_at_a)[2].seen_at_ms, None);
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

#[test]
fn a_message_waits_for_the_contact_and_survives_restarts() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (wire, a_at_b, b_at_a) = friends(&a, &b);
    wire.cut();
    wait("links to end", || nearby(&a) == 0 && nearby(&b) == 0);
    a.node.send_text(&b_at_a, "sent while apart").unwrap();
    assert_eq!(a.messages(&b_at_a)[0].state, "queued");
    let (a, b) = (a.restart(), b.restart());
    assert_eq!(a.messages(&b_at_a)[0].state, "queued");
    let _wire = link(&a, &b);
    wait("receipt", || delivered(&a, &b_at_a));
    assert_eq!(b.texts(&a_at_b), ["sent while apart"]);
}

#[test]
fn cutting_the_link_at_random_moments_loses_and_repeats_nothing() {
    let (mut a, mut b) = (Device::new("alice"), Device::new("bobby"));
    let (mut wire, a_at_b, b_at_a) = friends(&a, &b);
    for round in 0..25u64 {
        a.node.send_text(&b_at_a, &format!("a{round}")).unwrap();
        b.node.send_text(&a_at_b, &format!("b{round}")).unwrap();
        thread::sleep(Duration::from_millis(round * 7 % 40));
        wire.cut();
        wait("links to end", || nearby(&a) == 0 && nearby(&b) == 0);
        if round % 6 == 5 {
            (a, b) = (a.restart(), b.restart());
        }
        wire = link(&a, &b);
    }
    wait("receipts", || {
        delivered(&a, &b_at_a) && delivered(&b, &a_at_b)
    });
    for (device, id, prefix) in [(&b, &a_at_b, "a"), (&a, &b_at_a, "b")] {
        let received: Vec<_> = device
            .messages(id)
            .into_iter()
            .filter(|m| !m.outgoing)
            .map(|m| m.text)
            .collect();
        let expected: Vec<_> = (0..25).map(|n| format!("{prefix}{n}")).collect();
        assert_eq!(received, expected);
    }
}

#[test]
fn a_stranger_makes_a_request_with_a_limit() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let _wire = link(&a, &b);
    let (a_at_b, b_at_a) = (a.id_at(&b), b.id_at(&a));
    assert!(matches!(
        a.node.send_text(&b_at_a, "x"),
        Err(CoreError::UnknownContact)
    ));
    a.node.add_contact(&b_at_a).unwrap();
    for n in 0..25 {
        a.node.send_text(&b_at_a, &format!("{n}")).unwrap();
    }
    wait("the limit", || {
        a.messages(&b_at_a)
            .iter()
            .filter(|m| m.state == "failed_retryable")
            .count()
            == 5
    });
    let request = &b.node.snapshot().unwrap().conversations[0];
    assert_eq!(request.relationship, "request");
    assert_eq!(request.unread, 20);
    b.node.add_contact(&a_at_b).unwrap();
    assert_eq!(
        b.node.snapshot().unwrap().conversations[0].relationship,
        "added"
    );
}

#[test]
fn a_blocked_person_cannot_connect_or_write() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (_wire, a_at_b, b_at_a) = friends(&a, &b);
    b.node.block_contact(&a_at_b).unwrap();
    wait("links to end", || nearby(&a) == 0 && nearby(&b) == 0);
    a.node.send_text(&b_at_a, "hello?").unwrap();
    let _second = join(&a, &b);
    thread::sleep(Duration::from_millis(500));
    assert_eq!(nearby(&b), 0);
    assert!(b.texts(&a_at_b).is_empty());
    assert!(!delivered(&a, &b_at_a));
    assert!(matches!(
        b.node.send_text(&a_at_b, "x"),
        Err(CoreError::Blocked)
    ));
    b.node.add_contact(&a_at_b).unwrap();
    let _third = link(&a, &b);
    wait("receipt", || delivered(&a, &b_at_a));
}

#[test]
fn lost_encryption_sessions_repair_themselves() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (wire, a_at_b, b_at_a) = friends(&a, &b);
    a.node.send_text(&b_at_a, "one").unwrap();
    wait("receipt", || delivered(&a, &b_at_a));
    b.node.send_text(&a_at_b, "two").unwrap();
    wait("receipt", || delivered(&b, &a_at_b));
    wire.cut();
    wait("links to end", || nearby(&a) == 0 && nearby(&b) == 0);
    // As if B had restored an old copy of its database.
    rusqlite::Connection::open(b.folder.path().join("finalhope.db"))
        .unwrap()
        .execute_batch("DELETE FROM sessions")
        .unwrap();
    let _wire = link(&a, &b);
    a.node.send_text(&b_at_a, "three").unwrap();
    wait("receipt", || delivered(&a, &b_at_a));
    b.node.send_text(&a_at_b, "four").unwrap();
    wait("receipt", || delivered(&b, &a_at_b));
    assert_eq!(b.texts(&a_at_b), ["one", "two", "three", "four"]);
    assert_eq!(a.texts(&b_at_a), ["one", "two", "three", "four"]);
}

#[test]
fn two_links_at_once_settle_on_one_and_keep_working() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (_first, a_at_b, b_at_a) = friends(&a, &b);
    for n in 0..5 {
        a.node.send_text(&b_at_a, &format!("{n}")).unwrap();
        let _another = join(&a, &b);
        thread::sleep(Duration::from_millis(100));
        std::mem::forget(_another);
    }
    wait("receipts", || delivered(&a, &b_at_a));
    assert_eq!(b.texts(&a_at_b), ["0", "1", "2", "3", "4"]);
    assert_eq!(nearby(&a), 1);
}

#[test]
fn names_conflicts_and_verification_are_shown() {
    let (a, b, c) = (
        Device::new("alice"),
        Device::new("bobby"),
        Device::new("bobby"),
    );
    let (_w1, a_at_b, b_at_a) = friends(&a, &b);
    let (_w2, _, c_at_a) = friends(&a, &c);
    assert_ne!(b_at_a, c_at_a);
    let list = a.node.snapshot().unwrap().conversations;
    assert!(list.iter().all(|c| c.name_conflict && !c.verified));
    a.node.set_verified(&b_at_a, true).unwrap();
    let list = a.node.snapshot().unwrap().conversations;
    assert_eq!(list.iter().filter(|c| c.verified).count(), 1);
    // Verified: no warning for that one; the other bobby still has it.
    assert!(list.iter().all(|c| c.name_conflict != c.verified));
    let number = &list.iter().find(|c| c.id == b_at_a).unwrap().safety_number;
    let theirs = b.node.snapshot().unwrap().conversations;
    let theirs = theirs.iter().find(|c| c.id == a_at_b).unwrap();
    assert_eq!(*number, theirs.safety_number);
}

#[test]
fn bad_input_is_refused() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (_wire, _, b_at_a) = friends(&a, &b);
    for empty in ["", "  \n\t "] {
        assert!(matches!(
            a.node.send_text(&b_at_a, empty),
            Err(CoreError::TextEmpty)
        ));
    }
    assert!(matches!(
        a.node.send_text(&b_at_a, &"x".repeat(4_001)),
        Err(CoreError::TextTooLong)
    ));
    a.node.send_text(&b_at_a, &"🙂".repeat(4_000)).unwrap();
    wait("receipt", || delivered(&a, &b_at_a));
    for id in ["", "zz", &"0".repeat(64), &"é".repeat(32)] {
        assert!(a.node.send_text(id, "x").is_err());
        assert!(a.node.add_contact(id).is_err());
    }
    for address in ["", "example.com:80", "8.8.8.8:80"] {
        assert!(a.node.connect_to(address).is_err());
    }
}

#[test]
fn random_bytes_and_our_own_device_never_become_a_link() {
    use std::io::Write;
    let a = Device::new("alice");
    for size in [1usize, 2, 50, 5_000] {
        let (mut client, server) = streams();
        let serving = serve(&a.node, server, false);
        let mut noise = vec![0u8; size];
        getrandom::fill(&mut noise).unwrap();
        let _ = client.write_all(&noise);
        drop(client);
        serving.join().unwrap();
    }
    let (client, server) = streams();
    let ends = [serve(&a.node, client, true), serve(&a.node, server, false)];
    for end in ends {
        end.join().unwrap();
    }
    assert_eq!(nearby(&a), 0);
}

#[test]
fn stored_files_do_not_contain_readable_messages() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (_wire, _, b_at_a) = friends(&a, &b);
    a.node.send_text(&b_at_a, "find-this-secret-text").unwrap();
    wait("receipt", || delivered(&a, &b_at_a));
    for device in [&a, &b] {
        for file in std::fs::read_dir(device.folder.path()).unwrap() {
            // The database's lock file can't be read while it is open on Windows.
            let Ok(bytes) = std::fs::read(file.unwrap().path()) else {
                continue;
            };
            assert!(
                !bytes
                    .windows(21)
                    .any(|part| part == b"find-this-secret-text")
            );
        }
    }
}

/// Bluetooth made of memory: the test joins two of these.
#[derive(Default)]
struct FakeRadio {
    problem: Mutex<Option<Problem>>,
    on_stream: Mutex<Option<OnStream>>,
}

struct FakeRunning(Arc<FakeRadio>);

impl Running for FakeRunning {
    fn problem(&self) -> Option<Problem> {
        *self.0.problem.lock().unwrap()
    }
}

impl Drop for FakeRunning {
    fn drop(&mut self) {
        *self.0.on_stream.lock().unwrap() = None;
    }
}

struct FakePlug(Arc<FakeRadio>);

impl Radio for FakePlug {
    fn start(&self, on_stream: OnStream) -> Result<Arc<dyn Running>, Problem> {
        if let Some(problem) = *self.0.problem.lock().unwrap() {
            return Err(problem);
        }
        *self.0.on_stream.lock().unwrap() = Some(on_stream);
        Ok(Arc::new(FakeRunning(Arc::clone(&self.0))))
    }
}

/// Joins two radios with 20-byte values, the smallest Bluetooth uses.
fn join_radios(a: &FakeRadio, b: &FakeRadio) {
    let (to_a, from_b) = pipe(Duration::from_secs(5));
    let (to_b, from_a) = pipe(Duration::from_secs(5));
    let (to_a, to_b) = (Arc::new(to_a), Arc::new(to_b));
    let close = {
        let (to_a, to_b) = (Arc::clone(&to_a), Arc::clone(&to_b));
        Arc::new(move || {
            to_a.end();
            to_b.end();
        })
    };
    for (radio, incoming, out, opened_by_us) in [(a, from_b, to_b, true), (b, from_a, to_a, false)]
    {
        let run = radio.on_stream.lock().unwrap().clone().unwrap();
        let stream = Stream {
            incoming,
            writer: Box::new(Chunks {
                size: 20,
                send: move |chunk: &[u8], _| {
                    let sent = out.push(chunk);
                    sent.then_some(())
                        .ok_or(std::io::ErrorKind::BrokenPipe.into())
                },
            }),
            close: close.clone(),
            opened_by_us,
        };
        thread::spawn(move || run(stream));
    }
}

#[test]
fn bluetooth_carries_messages_and_gives_way_to_wifi() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let radios = [(); 2].map(|()| Arc::new(FakeRadio::default()));
    for (device, radio) in [&a, &b].into_iter().zip(&radios) {
        device
            .node
            .use_bluetooth(Arc::new(FakePlug(Arc::clone(radio))));
        assert_eq!(
            device.node.snapshot().unwrap().bluetooth,
            BluetoothState::Off
        );
        assert!(radio.on_stream.lock().unwrap().is_none(), "off until asked");
        device.node.set_bluetooth(true).unwrap();
        assert_eq!(
            device.node.snapshot().unwrap().bluetooth,
            BluetoothState::On
        );
    }
    let route = |device: &Device| {
        let nearby = device.node.snapshot().unwrap().nearby;
        nearby.first().map(|person| person.route)
    };
    let both = |wanted| route(&a) == wanted && route(&b) == wanted;

    join_radios(&radios[0], &radios[1]);
    wait("a Bluetooth link", || both(Some(Route::Bluetooth)));
    let (b_id, a_id) = (b.id_at(&a), a.id_at(&b));
    a.node.add_contact(&b_id).unwrap();
    b.node.add_contact(&a_id).unwrap();
    let long = "long text ".repeat(400);
    a.node.send_text(&b_id, &long).unwrap();
    wait("delivery over Bluetooth", || {
        a.messages(&b_id)[0].state == "delivered"
    });
    assert_eq!(b.texts(&a_id), [long]);

    // Wi-Fi replaces Bluetooth, and Bluetooth never replaces Wi-Fi.
    let wire = join(&a, &b);
    wait("Wi-Fi to take over", || both(Some(Route::Lan)));
    join_radios(&radios[0], &radios[1]);
    thread::sleep(Duration::from_millis(300));
    assert!(both(Some(Route::Lan)));
    wire.cut();
    wait("the Wi-Fi link to end", || both(None));
    join_radios(&radios[0], &radios[1]);
    wait("Bluetooth again", || both(Some(Route::Bluetooth)));

    // The person turns Bluetooth off in the system, then on again.
    *radios[0].problem.lock().unwrap() = Some(Problem::TurnedOff);
    wait("the problem to show", || {
        a.node.snapshot().unwrap().bluetooth == BluetoothState::TurnedOff && both(None)
    });
    *radios[0].problem.lock().unwrap() = None;
    wait("Bluetooth to come back", || {
        a.node.snapshot().unwrap().bluetooth == BluetoothState::On
    });
    a.node.set_bluetooth(false).unwrap();
    assert!(radios[0].on_stream.lock().unwrap().is_none());
}

#[test]
fn writing_at_the_same_time_needs_no_rescue() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (_wire, a_at_b, b_at_a) = friends(&a, &b);
    let started = Instant::now();
    for n in 0..50 {
        a.node.send_text(&b_at_a, &format!("a {n}")).unwrap();
        b.node.send_text(&a_at_b, &format!("b {n}")).unwrap();
    }
    let count = |device: &Device, id: &str| {
        let mut states = std::collections::BTreeMap::new();
        for message in device.messages(id).into_iter().filter(|m| m.outgoing) {
            *states.entry(message.state).or_insert(0) += 1;
        }
        states
    };
    let mut last = None;
    while !(delivered(&a, &b_at_a) && delivered(&b, &a_at_b)) {
        let now = (count(&a, &b_at_a), count(&b, &a_at_b));
        if last.as_ref() != Some(&now) {
            println!("{:?} {now:?}", started.elapsed());
            last = Some(now);
        }
        assert!(started.elapsed() < Duration::from_secs(40));
        thread::sleep(Duration::from_millis(50));
    }
    println!("all confirmed after {:?}", started.elapsed());
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "a keep-alive had to help"
    );
}

#[test]
fn each_new_message_notifies_once() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let count = Arc::new(Mutex::new(0));
    let counter = Arc::clone(&count);
    b.node.notify_with(move |_| *counter.lock().unwrap() += 1);
    let (_wire, _, b_at_a) = friends(&a, &b);
    for text in ["one", "two"] {
        a.node.send_text(&b_at_a, text).unwrap();
    }
    wait("delivery", || delivered(&a, &b_at_a));
    assert_eq!(*count.lock().unwrap(), 2);
}

#[test]
fn a_muted_contact_makes_no_notification_except_for_an_alert() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let heard = Arc::new(Mutex::new(Vec::new()));
    let list = Arc::clone(&heard);
    b.node
        .notify_with(move |arrival| list.lock().unwrap().push(arrival.news));
    let (_wire, a_at_b, b_at_a) = friends(&a, &b);
    b.node.set_muted(&a_at_b, true).unwrap();

    assert!(b.node.snapshot().unwrap().conversations[0].muted);
    a.node.send_text(&b_at_a, "quiet").unwrap();
    wait("delivery", || delivered(&a, &b_at_a));
    assert_eq!(b.node.snapshot().unwrap().conversations[0].unread, 1);
    a.node.send_alert("help", "").unwrap();
    wait("the alert", || heard.lock().unwrap()[..] == [News::Alert]);
    b.node.set_muted(&a_at_b, false).unwrap();
    a.node.send_text(&b_at_a, "loud").unwrap();
    wait("the notification", || {
        heard.lock().unwrap()[..] == [News::Alert, News::Message]
    });
}

#[test]
fn old_messages_can_be_found_and_shown() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (wire, _, b_at_a) = friends(&a, &b);
    apart(&wire, [&a, &b]);
    a.node
        .send_text(&b_at_a, "The KEY is under the Ärmel")
        .unwrap();
    for n in 0..450 {
        a.node.send_text(&b_at_a, &format!("message {n}")).unwrap();
    }
    let found = a.node.search("  key is under the ärmel ").unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].chat, b_at_a);
    assert_eq!(found[0].message, a.messages(&b_at_a)[0].id);
    assert_eq!(a.node.search("message").unwrap().len(), 100, "not endless");
    assert_eq!(a.node.search("message 449").unwrap().len(), 1);
    assert!(a.node.search("   ").unwrap().is_empty());
    assert!(a.node.search("100%").unwrap().is_empty());
    let latest = a.node.latest_messages(&b_at_a, 2).unwrap();
    assert_eq!(latest[1].text, "message 449");
    assert_eq!(latest.len(), 2);
    a.node.delete_messages(&b_at_a).unwrap();
    assert!(a.node.search("message").unwrap().is_empty());
}

#[test]
fn the_console_shows_the_steps_of_each_link_without_names() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let say = |device: &Device, command: &str| match device.node.console(command) {
        finalhope_core::console::Output::Text(text) => text,
        other => panic!("{other:?}"),
    };
    assert_eq!(say(&a, "links"), "No connections since the app started.");
    let wire = link(&a, &b);
    for (device, by) in [(&a, "we opened"), (&b, "they opened")] {
        let steps = say(device, "LINKS ");
        assert!(steps.contains(&format!("WI-FI, {by}: started")), "{steps}");
        assert!(steps.contains("hello received"), "{steps}");
        assert!(steps.contains("linked as link"), "{steps}");
        assert!(
            !steps.contains("alice") && !steps.contains("bobby"),
            "{steps}"
        );
    }
    apart(&wire, [&a, &b]);
    wait("the end of the link to be noted", || {
        say(&a, "links").contains("ended")
    });
}

#[test]
fn the_console_explains_routes_and_names_nobody_in_diagnostics() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (wire, ..) = friends(&a, &b);
    let say = |command: &str| match a.node.console(command) {
        finalhope_core::console::Output::Text(text) => text,
        other => panic!("{other:?}"),
    };
    assert!(say("peers").contains("bobby"));
    assert!(say("routes").contains("DIRECT OVER WI-FI"));
    assert!(!say("diagnostics").contains("bobby"));
    let b_at_a = b.id_at(&a);
    apart(&wire, [&a, &b]);
    a.node.send_text(&b_at_a, "later").unwrap();
    assert!(say("routes").contains("MESSAGES WAIT HERE"));
    assert!(say("queue").starts_with("Waiting here:           1"));
}

/// The device under test dials out. Nothing listens outside this computer, or
/// Windows would ask about its firewall.
#[test]
fn a_quiet_wifi_link_stays_open() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    b.node.set_lan(true).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    b.node.connect_to(&address).unwrap();
    serve(&a.node, listener.accept().unwrap().0, false);
    let linked = || nearby(&a) == 1 && nearby(&b) >= 1;
    wait("link", linked);
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(13) {
        assert!(linked(), "lost after {:?}", started.elapsed());
        thread::sleep(Duration::from_millis(5));
    }
}

fn apart(wire: &Wire, devices: [&Device; 2]) {
    wire.cut();
    wait("links to end", || devices.iter().all(|d| nearby(d) == 0));
}

/// Alice and Bobby know each other and Carla. Nobody is connected at the end.
fn with_carrier(everyone_relays: bool) -> (Device, Device, Device, String, String) {
    let (a, b, c) = (
        Device::new("alice"),
        Device::new("bobby"),
        Device::new("carla"),
    );
    for device in [&a, &b, &c] {
        device.node.set_relay(everyone_relays).unwrap();
    }
    let (wire, a_at_b, b_at_a) = friends(&a, &b);
    a.node.send_text(&b_at_a, "direct").unwrap();
    wait("receipt", || delivered(&a, &b_at_a));
    apart(&wire, [&a, &b]);
    for device in [&a, &b] {
        let (wire, ..) = friends(device, &c);
        apart(&wire, [device, &c]);
    }
    (a, b, c, a_at_b, b_at_a)
}

fn carried(device: &Device) -> u32 {
    device.node.snapshot().unwrap().carried
}

#[test]
fn a_contact_carries_messages_and_receipts_between_people_who_are_apart() {
    let (a, b, c, a_at_b, b_at_a) = with_carrier(true);
    for n in 0..5 {
        a.node.send_text(&b_at_a, &format!("carried {n}")).unwrap();
    }
    let wire = link(&a, &c);
    wait("the carrier to take them", || carried(&c) == 5);
    let relayed = |device: &Device| {
        let messages = device.messages(&b_at_a);
        messages.iter().filter(|m| m.state == "relayed").count() == 5
    };
    wait("relayed", || relayed(&a));
    apart(&wire, [&a, &c]);

    // Nothing is lost when devices restart on the way.
    let (a, c) = (a.restart(), c.restart());
    assert!(relayed(&a));
    let seen_by_carrier = c.node.snapshot().unwrap().conversations;
    assert!(seen_by_carrier.iter().all(|c| c.last_text.is_none()));

    let wire = link(&b, &c);
    wait("delivery", || b.texts(&a_at_b).len() == 6);
    let expected: Vec<_> = (0..5).map(|n| format!("carried {n}")).collect();
    assert_eq!(b.texts(&a_at_b)[1..], expected);
    b.node.send_text(&a_at_b, "an answer").unwrap();
    // The count alone can reach 6 for a moment before the carrier drops what it already delivered, so
    // wait for the answer itself to be with the carrier, and the count to settle.
    let answer_carried = |device: &Device| {
        device.messages(&a_at_b).iter().any(|m| m.text == "an answer" && m.state == "relayed")
    };
    wait("the answer to be with the carrier", || answer_carried(&b));
    wait("five receipts and the answer", || carried(&c) == 6);
    apart(&wire, [&b, &c]);

    let _wire = link(&c, &a);
    wait("receipts", || delivered(&a, &b_at_a));
    wait("the answer", || {
        a.texts(&b_at_a).contains(&"an answer".into())
    });
    wait("only the receipt for the answer", || carried(&c) == 1);
}

#[test]
fn a_carried_message_is_also_sent_directly_but_shown_once() {
    let (a, b, c, a_at_b, b_at_a) = with_carrier(true);
    a.node.send_text(&b_at_a, "twice").unwrap();
    let wire = link(&a, &c);
    wait("the carrier to take it", || carried(&c) == 1);
    apart(&wire, [&a, &c]);
    let wire = link(&a, &b);
    wait("receipt", || delivered(&a, &b_at_a));
    apart(&wire, [&a, &b]);
    let _wire = link(&b, &c);
    thread::sleep(Duration::from_millis(500));
    assert_eq!(b.texts(&a_at_b), ["direct", "twice"]);
}

#[test]
fn messages_pass_on_at_once_while_both_are_connected_to_the_carrier() {
    let (a, b, c, a_at_b, b_at_a) = with_carrier(true);
    let _wires = [link(&a, &c), link(&b, &c)];
    for n in 0..20 {
        a.node.send_text(&b_at_a, &format!("a{n}")).unwrap();
        b.node.send_text(&a_at_b, &format!("b{n}")).unwrap();
    }
    wait("receipts", || {
        delivered(&a, &b_at_a) && delivered(&b, &a_at_b)
    });
    assert_eq!(a.texts(&b_at_a).len(), 41);
    assert_eq!(b.texts(&a_at_b).len(), 41);
    wait("the carrier to be empty", || carried(&c) == 0);
}

#[test]
fn nothing_is_carried_unless_both_sides_turned_it_on() {
    let (a, b, c, _, b_at_a) = with_carrier(false);
    a.node.send_text(&b_at_a, "private").unwrap();
    for (a_on, c_on) in [(false, false), (true, false), (false, true)] {
        a.node.set_relay(a_on).unwrap();
        c.node.set_relay(c_on).unwrap();
        let wire = link(&a, &c);
        thread::sleep(Duration::from_millis(300));
        assert_eq!(carried(&c), 0);
        assert_eq!(a.messages(&b_at_a)[1].state, "queued");
        apart(&wire, [&a, &c]);
    }
    // Turning it off deletes what was waiting. The sender still has it.
    a.node.set_relay(true).unwrap();
    c.node.set_relay(true).unwrap();
    let wire = link(&a, &c);
    wait("the carrier to take it", || carried(&c) == 1);
    apart(&wire, [&a, &c]);
    c.node.set_relay(false).unwrap();
    assert_eq!(carried(&c), 0);
    let _wire = link(&a, &b);
    wait("receipt", || delivered(&a, &b_at_a));
}

#[test]
fn a_carrier_refuses_messages_to_people_it_does_not_know() {
    let (a, b, c) = (
        Device::new("alice"),
        Device::new("bobby"),
        Device::new("carla"),
    );
    for device in [&a, &b, &c] {
        device.node.set_relay(true).unwrap();
    }
    let (wire, _, b_at_a) = friends(&a, &b);
    apart(&wire, [&a, &b]);
    a.node.send_text(&b_at_a, "hello").unwrap();
    let (_wire, ..) = friends(&a, &c);
    thread::sleep(Duration::from_millis(500));
    assert_eq!(carried(&c), 0);
    assert_eq!(a.messages(&b_at_a)[0].state, "queued");
}

#[test]
fn an_alert_reaches_every_contact_also_through_a_carrier() {
    let (a, b, c, a_at_b, b_at_a) = with_carrier(true);
    let heard = Arc::new(Mutex::new(Vec::new()));
    let list = Arc::clone(&heard);
    b.node
        .notify_with(move |arrival| list.lock().unwrap().push(arrival.news));
    let refused = |alert: &str, text: &str| a.node.send_alert(alert, text).unwrap_err().code();
    assert_eq!(refused("fire", ""), "alert_unknown");
    assert_eq!(refused("help", &"x".repeat(501)), "text_too_long");

    a.node.send_text(&b_at_a, "written earlier").unwrap();
    a.node.send_alert("help", " at the old mill ").unwrap();
    assert_eq!(refused("help", "again"), "alert_too_soon");
    let sent = a.node.alerts().unwrap();
    assert_eq!(sent.len(), 2, "one for each contact");
    assert!(
        sent.iter()
            .all(|note| note.outgoing && note.state == "queued")
    );

    let wire = link(&a, &c);
    wait("the carrier to take both", || carried(&c) == 2);
    wait("Carla to be alerted", || {
        c.node.snapshot().unwrap().unread_alerts == 1
    });
    apart(&wire, [&a, &c]);
    let _wire = link(&b, &c);
    wait("Bobby to be alerted", || {
        b.node.snapshot().unwrap().unread_alerts == 1
    });
    let alerts = b.node.alerts().unwrap();
    assert_eq!(alerts.len(), 1);
    assert_eq!(
        (alerts[0].alert, alerts[0].text.as_str()),
        ("help", "at the old mill")
    );
    assert_eq!(alerts[0].username, "alice");
    assert!(!alerts[0].verified && !alerts[0].outgoing);
    assert_eq!(b.node.snapshot().unwrap().unread_alerts, 0, "read now");
    wait("both messages", || b.texts(&a_at_b).len() == 3);
    let messages = b.messages(&a_at_b);
    let kinds: Vec<_> = messages.iter().map(|m| m.alert).collect();
    assert_eq!(kinds, [None, Some("help"), None], "the alert went first");
    let heard = heard.lock().unwrap();
    assert_eq!(*heard, [News::Alert, News::Message]);
}

#[test]
fn an_alert_from_someone_who_is_not_a_contact_is_only_a_request() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    assert_eq!(
        a.node.send_alert("help", "").unwrap_err().code(),
        "alert_no_contacts"
    );
    let heard = Arc::new(Mutex::new(Vec::new()));
    let list = Arc::clone(&heard);
    b.node
        .notify_with(move |arrival| list.lock().unwrap().push(arrival.news));
    let _wire = link(&a, &b);
    a.node.add_contact(&b.id_at(&a)).unwrap();
    a.node.send_alert("danger", "").unwrap();
    wait("the request", || {
        !b.node.snapshot().unwrap().conversations.is_empty()
    });
    wait("the notification", || !heard.lock().unwrap().is_empty());
    let snapshot = b.node.snapshot().unwrap();
    assert_eq!(snapshot.conversations[0].relationship, "request");
    assert_eq!(snapshot.unread_alerts, 0);
    assert!(b.node.alerts().unwrap().is_empty());
    assert_eq!(*heard.lock().unwrap(), [News::Message]);
}

/// Like `join`, but bytes take this long to reach each side.
fn join_slowly(a: &Device, b: &Device, to_a: Duration, to_b: Duration) -> Wire {
    let (a_end, near_a) = streams();
    let (near_b, b_end) = streams();
    let copy = |stream: &TcpStream| stream.try_clone().unwrap();
    let wire = Wire(vec![copy(&near_a), copy(&near_b)]);
    for (mut from, mut to, delay) in [(copy(&near_a), copy(&near_b), to_b), (near_b, near_a, to_a)]
    {
        thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(length @ 1..) = from.read(&mut buffer) {
                thread::sleep(delay);
                if to.write_all(&buffer[..length]).is_err() {
                    break;
                }
            }
            let _ = to.shutdown(Shutdown::Both);
        });
    }
    serve(&a.node, a_end, true);
    serve(&b.node, b_end, false);
    wire
}

/// Two connections can be opened at the same moment, and the two sides can see
/// them in a different order. If each kept the newest, both would close.
#[test]
fn two_connections_at_once_leave_one_that_works() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (wire, _, b_at_a) = friends(&a, &b);
    apart(&wire, [&a, &b]);
    for round in 0..10 {
        // Alice sees the second one first, and Bobby the first one.
        let wires = [
            join_slowly(&a, &b, Duration::from_millis(60), Duration::ZERO),
            join_slowly(&a, &b, Duration::ZERO, Duration::from_millis(40)),
        ];
        wait("a link", || nearby(&a) == 1 && nearby(&b) == 1);
        thread::sleep(Duration::from_millis(300));
        assert!(
            nearby(&a) == 1 && nearby(&b) == 1,
            "both closed in round {round}"
        );
        a.node.send_text(&b_at_a, &format!("{round}")).unwrap();
        wait("receipt", || delivered(&a, &b_at_a));
        for wire in &wires {
            wire.cut();
        }
        wait("links to end", || nearby(&a) == 0 && nearby(&b) == 0);
    }
}

fn group(device: &Device, id: &str) -> finalhope_core::Group {
    let groups = device.node.snapshot().unwrap().groups;
    groups.into_iter().find(|group| group.id == id).unwrap()
}

fn status(device: &Device, id: &str) -> String {
    let groups = device.node.snapshot().unwrap().groups;
    let group = groups.into_iter().find(|group| group.id == id);
    group.map_or_else(String::new, |group| group.status)
}

fn joined(device: &Device, id: &str) -> usize {
    let members = group(device, id).members;
    members.iter().filter(|member| member.joined).count()
}

fn group_texts(device: &Device, id: &str) -> Vec<String> {
    let messages = device.node.group_messages(id).unwrap();
    messages.into_iter().map(|m| m.text).collect()
}

/// The state of each copy of the last message.
fn copies(device: &Device, id: &str) -> Vec<String> {
    let last = device.node.group_messages(id).unwrap().pop().unwrap();
    last.copies.into_iter().map(|copy| copy.state).collect()
}

#[test]
fn a_group_reaches_members_only_and_shows_each_delivery() {
    let (a, b, c) = (
        Device::new("alice"),
        Device::new("bobby"),
        Device::new("carol"),
    );
    let (_ab, _, b_at_a) = friends(&a, &b);
    let (ac, _, c_at_a) = friends(&a, &c);
    let (_bc, _, _) = friends(&b, &c);
    let id = a
        .node
        .create_group("  Street 5 ", &[b_at_a.clone(), c_at_a.clone()])
        .unwrap();
    assert_eq!(group(&a, &id).name, "Street 5");
    assert!(matches!(
        a.node.send_group_text(&id, "too early"),
        Err(CoreError::GroupEmpty)
    ));
    wait("invitations", || {
        status(&b, &id) == "invited" && status(&c, &id) == "invited"
    });
    // Nobody is in a group before they say so.
    assert!(matches!(
        b.node.send_group_text(&id, "x"),
        Err(CoreError::NotAllowed)
    ));
    b.node.answer_group(&id, true).unwrap();
    c.node.answer_group(&id, true).unwrap();
    wait("everyone to know", || {
        [&a, &b, &c]
            .iter()
            .all(|device| joined(device, &id) == 3 && status(device, &id) == "member")
    });
    b.node.send_group_text(&id, "from bobby").unwrap();
    wait("delivery", || copies(&b, &id) == ["delivered", "delivered"]);
    assert_eq!(group_texts(&a, &id), ["from bobby"]);
    assert_eq!(group_texts(&c, &id), ["from bobby"]);
    // Not part of the conversation with one person.
    assert!(a.messages(&b_at_a).is_empty());

    // Only the one who made the group can change it.
    let c_at_b = c.id_at(&b);
    assert!(matches!(
        b.node.remove_from_group(&id, &c_at_b),
        Err(CoreError::NotAllowed)
    ));

    // One member is away: the others get it, and the sender sees that.
    ac.cut();
    wait("carol to leave", || nearby(&a) == 1);
    a.node.send_group_text(&id, "carol is away").unwrap();
    wait("one delivery", || {
        let mut copies = copies(&a, &id);
        copies.sort();
        copies == ["delivered", "queued"]
    });
    // Removed while away: what waited for carol is not sent any more.
    a.node.remove_from_group(&id, &c_at_a).unwrap();
    let _ac = link(&a, &c);
    wait("carol to hear it", || status(&c, &id) == "removed");
    wait("bobby to hear it", || group(&b, &id).members.len() == 2);
    b.node.send_group_text(&id, "just us").unwrap();
    wait("delivery", || copies(&b, &id) == ["delivered"]);
    // Each message is found once, however many people it went to.
    let found = b.node.search("FROM bob").unwrap();
    assert_eq!(found.len(), 1);
    assert!(found[0].chat == id && found[0].outgoing);
    assert_eq!(found[0].message, b.node.group_messages(&id).unwrap()[0].id);
    let to_delete = b.node.group_messages(&id).unwrap();
    let last = to_delete.last().unwrap();
    b.node.delete_message(&id, &last.id, true).unwrap();
    assert_eq!(
        b.node.group_messages(&id).unwrap().len(),
        to_delete.len() - 1
    );
    assert_eq!(group_texts(&c, &id), ["from bobby"]);
    assert!(
        group(&c, &id).members.is_empty(),
        "carol learns nothing new"
    );
    assert!(matches!(
        c.node.send_group_text(&id, "x"),
        Err(CoreError::NotAllowed)
    ));

    // A new invitation must be accepted again.
    a.node.invite_to_group(&id, &c_at_a).unwrap();
    wait("a new invitation", || status(&c, &id) == "invited");
    c.node.answer_group(&id, false).unwrap();
    wait("the refusal", || group(&a, &id).members.len() == 2);
    assert_eq!(status(&c, &id), "left");

    b.node.answer_group(&id, false).unwrap();
    wait("bobby to be gone", || group(&a, &id).members.len() == 1);
    a.node.answer_group(&id, false).unwrap();
    assert_eq!(status(&a, &id), "left");
}

#[test]
fn group_changes_made_while_apart_arrive_after_restarts() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (wire, _, b_at_a) = friends(&a, &b);
    apart(&wire, [&a, &b]);
    let id = a
        .node
        .create_group("Street", std::slice::from_ref(&b_at_a))
        .unwrap();
    let (a, b) = (a.restart(), b.restart());
    let wire = link(&a, &b);
    wait("the invitation", || status(&b, &id) == "invited");
    apart(&wire, [&a, &b]);
    b.node.answer_group(&id, true).unwrap();
    assert_eq!(status(&b, &id), "joining");
    let (a, b) = (a.restart(), b.restart());
    let wire = link(&a, &b);
    wait("bobby to be in", || status(&b, &id) == "member");
    apart(&wire, [&a, &b]);
    // Closed while bobby is away.
    b.node.send_group_text(&id, "anyone?").unwrap();
    a.node.answer_group(&id, false).unwrap();
    let _wire = link(&a, &b);
    wait("the end", || status(&b, &id) == "removed");
    wait("no more tries", || {
        copies(&b, &id)
            .iter()
            .all(|state| state == "failed_permanent" || state == "cancelled")
    });
    assert!(group_texts(&a, &id).is_empty());
}

#[test]
fn strangers_cannot_invite_and_bad_names_are_refused() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let _wire = link(&a, &b);
    let (a_at_b, b_at_a) = (a.id_at(&b), b.id_at(&a));
    for name in ["", "  ", "a\u{202e}b", "a\nb", &"x".repeat(41)] {
        assert!(matches!(
            a.node.create_group(name, &[]),
            Err(CoreError::BadGroupName)
        ));
    }
    assert!(matches!(
        a.node.create_group("Street", std::slice::from_ref(&b_at_a)),
        Err(CoreError::UnknownContact)
    ));
    a.node.add_contact(&b_at_a).unwrap();
    let id = a.node.create_group("Street", &[b_at_a]).unwrap();
    thread::sleep(Duration::from_millis(500));
    let seen = b.node.snapshot().unwrap();
    assert!(seen.groups.is_empty() && seen.conversations.is_empty());
    // It arrives once bobby has added alice too.
    b.node.add_contact(&a_at_b).unwrap();
    wait("the invitation", || status(&b, &id) == "invited");
}

#[test]
fn a_place_is_sent_once_to_one_contact() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (_wire, a_at_b, b_at_a) = friends(&a, &b);
    let place = |latitude, longitude| SharedPlace {
        latitude,
        longitude,
        accuracy_m: Some(15),
        taken_at_ms: 1_000,
        live_session: None,
        live_until_ms: None,
        live_first: false,
    };
    for (latitude, longitude) in [
        (90.1, 0.0),
        (0.0, -180.1),
        (f64::NAN, 0.0),
        (0.0, f64::INFINITY),
    ] {
        assert!(matches!(
            a.node.send_place(&b_at_a, &place(latitude, longitude)),
            Err(CoreError::BadPlace)
        ));
    }
    let shared = place(-12.345_678_9, 179.999_999_9);
    a.node.send_place(&b_at_a, &shared).unwrap();
    wait("receipt", || {
        delivered(&a, &b_at_a) && b.messages(&a_at_b).len() == 1
    });
    for (device, id) in [(&a, &b_at_a), (&b, &a_at_b)] {
        let message = device.messages(id).remove(0);
        assert_eq!(message.place, Some(shared.clone()));
        assert_eq!(message.text, "");
    }
    assert!(b.node.snapshot().unwrap().conversations[0].last_place);
}

#[test]
fn a_live_location_arrives_as_updates_of_one_session_and_can_end() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (_wire, a_at_b, b_at_a) = friends(&a, &b);
    let session = "0123456789abcdef0123456789abcdef".to_owned();
    let update = |latitude: f64, taken_at_ms: i64, until: i64| SharedPlace {
        latitude,
        longitude: 77.5,
        accuracy_m: Some(9),
        taken_at_ms,
        live_session: Some(session.clone()),
        live_until_ms: Some(until),
        live_first: taken_at_ms == 1_000,
    };
    let unread = |device: &Device| device.node.snapshot().unwrap().conversations[0].unread;
    a.node.send_place(&b_at_a, &update(12.0, 1_000, 901_000)).unwrap();
    wait("the first update, unread", || unread(&b) == 1);
    // Later updates arrive quietly: only the text after them adds to the unread count.
    a.node.send_place(&b_at_a, &update(12.001, 61_000, 901_000)).unwrap();
    a.node.send_place(&b_at_a, &update(12.002, 121_000, 121_000)).unwrap();
    a.node.send_text(&b_at_a, "after").unwrap();
    wait("the text", || unread(&b) == 2);
    wait("everything", || b.messages(&a_at_b).len() == 4);
    let got: Vec<_> = b.messages(&a_at_b).into_iter().filter_map(|m| m.place).collect();
    assert_eq!(got.len(), 3);
    assert!(got.iter().all(|place| place.live_session.as_deref() == Some(session.as_str())));
    assert_eq!(got[2].live_until_ms, Some(121_000), "the last one ends the session");
    assert!(got[0].live_first && !got[1].live_first);
    // A broken session is refused, not sent as an ordinary place.
    let mut wrong = update(12.0, 1_000, 2_000);
    wrong.live_session = Some("zz".into());
    assert!(matches!(a.node.send_place(&b_at_a, &wrong), Err(CoreError::BadPlace)));
    wrong.live_session = None;
    assert!(matches!(a.node.send_place(&b_at_a, &wrong), Err(CoreError::BadPlace)));
}

#[test]
fn deleted_messages_are_gone_here_and_never_come_back() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (wire, a_at_b, b_at_a) = friends(&a, &b);
    let id = a
        .node
        .create_group("Street", std::slice::from_ref(&b_at_a))
        .unwrap();
    wait("the invitation", || status(&b, &id) == "invited");
    b.node.answer_group(&id, true).unwrap();
    wait("bobby to be in", || status(&b, &id) == "member");
    a.node.send_text(&b_at_a, "private").unwrap();
    a.node.send_group_text(&id, "for the group").unwrap();
    wait("delivery", || {
        delivered(&a, &b_at_a) && copies(&a, &id) == ["delivered"]
    });
    // Each conversation is deleted on its own, and only on this device.
    b.node.delete_messages(&a_at_b).unwrap();
    assert!(b.messages(&a_at_b).is_empty());
    assert_eq!(group_texts(&b, &id), ["for the group"]);
    assert_eq!(a.texts(&b_at_a), ["private"]);
    assert_eq!(b.node.snapshot().unwrap().conversations[0].last_text, None);

    // What waits is not sent after it was deleted.
    apart(&wire, [&a, &b]);
    a.node.send_text(&b_at_a, "changed my mind").unwrap();
    a.node.send_group_text(&id, "here too").unwrap();
    a.node.delete_messages(&b_at_a).unwrap();
    a.node.delete_messages(&id).unwrap();
    assert_eq!(status(&a, &id), "member", "only its messages are deleted");
    let (a, b) = (a.restart(), b.restart());
    let _wire = link(&a, &b);
    a.node.send_text(&b_at_a, "new").unwrap();
    wait("delivery", || delivered(&a, &b_at_a));
    assert_eq!(b.texts(&a_at_b), ["new"]);
    assert_eq!(group_texts(&b, &id), ["for the group"]);

    b.node.answer_group(&id, false).unwrap();
    b.node.delete_messages(&id).unwrap();
    assert!(b.node.snapshot().unwrap().groups.is_empty());
    wait("alice to know", || group(&a, &id).members.len() == 1);
}

/// Not repeating, so that pieces in the wrong order are noticed.
fn content(size: usize) -> Vec<u8> {
    let mut seed = 1u32;
    let next = |_| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    };
    (0..size).map(next).collect()
}

fn offer(from: &Device, to: &str, name: &str, bytes: &[u8]) {
    let token = from.node.begin_file(to, name, bytes.len() as u64).unwrap();
    for part in bytes.chunks(3 * PIECE_BYTES) {
        from.node.add_file_part(token, part).unwrap();
    }
    from.node.finish_file(token).unwrap();
}

/// The newest file in a conversation.
fn file(device: &Device, id: &str) -> Option<(String, FileInfo)> {
    let last = device.messages(id).into_iter().rfind(|m| m.file.is_some());
    last.map(|m| (m.id, m.file.unwrap()))
}

fn file_state(device: &Device, id: &str) -> String {
    file(device, id).map_or(String::new(), |(_, file)| file.state)
}

fn answer(device: &Device, id: &str, outgoing: bool, answer: &str) {
    let (message, _) = file(device, id).unwrap();
    device
        .node
        .answer_file(id, &message, outgoing, answer)
        .unwrap();
}

fn saved(device: &Device, id: &str) -> Result<Vec<u8>, CoreError> {
    let (message, _) = file(device, id).unwrap();
    let mut bytes = Vec::new();
    device.node.save_file(id, &message, |_| Ok(&mut bytes))?;
    Ok(bytes)
}

fn on_disk(device: &Device) -> Vec<std::path::PathBuf> {
    let entries = std::fs::read_dir(device.folder.path().join("files")).unwrap();
    entries.map(|entry| entry.unwrap().path()).collect()
}

#[test]
fn a_file_is_fetched_only_after_it_was_accepted() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (_wire, a_at_b, b_at_a) = friends(&a, &b);
    let mut bytes = content(40 * PIECE_BYTES + 5);
    bytes[..6].copy_from_slice(b"secret");
    offer(&a, &b_at_a, "../notes.txt", &bytes);
    wait("the offer", || file_state(&b, &a_at_b) == "offered");
    thread::sleep(Duration::from_millis(200));
    assert!(on_disk(&b).is_empty(), "nothing arrives unasked");
    assert_eq!(b.texts(&a_at_b), ["notes.txt"]);
    assert!(matches!(
        saved(&b, &a_at_b),
        Err(CoreError::FileUnavailable)
    ));
    for device in [&a, &b] {
        let seen = device.node.snapshot().unwrap();
        assert!(seen.conversations[0].last_file);
    }

    answer(&b, &a_at_b, false, "accept");
    wait("the file", || file_state(&b, &a_at_b) == "received");
    assert_eq!(saved(&b, &a_at_b).unwrap(), bytes);
    wait("the sender to know", || {
        file_state(&a, &b_at_a) == "received"
    });
    assert!(on_disk(&a).is_empty(), "the sender's copy is not needed");
    let stored = std::fs::read(&on_disk(&b)[0]).unwrap();
    assert!(!stored.windows(6).any(|part| part == b"secret"));
    assert_eq!(file(&b, &a_at_b).unwrap().1.done, bytes.len() as u64);

    // The other way, with the smallest file and one that fills its pieces.
    for size in [1, 2 * PIECE_BYTES] {
        offer(&b, &a_at_b, "x", &content(size));
        wait("the offer", || file_state(&a, &b_at_a) == "offered");
        answer(&a, &b_at_a, false, "accept");
        wait("the file", || file_state(&a, &b_at_a) == "received");
        assert_eq!(saved(&a, &b_at_a).unwrap(), content(size));
        wait("the sender to know", || {
            file_state(&b, &a_at_b) == "received"
        });
    }
    a.node.delete_messages(&b_at_a).unwrap();
    assert!(on_disk(&a).is_empty());
    assert!(a.messages(&b_at_a).is_empty());
}

#[test]
fn received_pictures_are_shown_and_single_messages_deleted() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (wire, a_at_b, b_at_a) = friends(&a, &b);
    let mut picture = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x10\0\0\0\x10".to_vec();
    picture.extend(content(1000));
    for (name, bytes) in [("cat.png", &picture), ("notes.txt", &content(500))] {
        offer(&a, &b_at_a, name, bytes);
        if name == "cat.png" {
            // Small pictures from contacts arrive without a tap (1.5.0).
            wait("the picture", || {
                b.texts(&a_at_b).last().is_some_and(|t| t == name) && file_state(&b, &a_at_b) == "received"
            });
            continue;
        }
        wait("the offer", || {
            file_state(&b, &a_at_b) == "offered" && b.texts(&a_at_b).last().unwrap() == name
        });
        let (id, _) = file(&b, &a_at_b).unwrap();
        assert!(b.node.picture(&a_at_b, &id).is_err(), "it is not here yet");
        answer(&b, &a_at_b, false, "accept");
        wait("the file", || file_state(&b, &a_at_b) == "received");
    }
    let list = b.node.files().unwrap();
    let names: Vec<_> = list.files.iter().map(|f| &f.message.text[..]).collect();
    assert_eq!(names, ["notes.txt", "cat.png"]);
    assert_eq!(list.used, picture.len() as u64 + 500);
    assert_eq!(list.files[0].username, "alice");
    let shown = b.node.picture(&a_at_b, &list.files[1].message.id).unwrap();
    assert_eq!((shown.kind, &shown.bytes), ("image/png", &picture));
    let other = b.node.picture(&a_at_b, &list.files[0].message.id);
    assert_eq!(other.unwrap_err().code(), "not_showable");

    let cat = &list.files[1].message.id;
    b.node.delete_message(&a_at_b, cat, false).unwrap();
    assert_eq!(b.texts(&a_at_b), ["notes.txt"]);
    assert_eq!(on_disk(&b).len(), 1);
    assert_eq!(b.node.files().unwrap().used, 500);
    assert_eq!(a.messages(&b_at_a).len(), 2, "only on this device");

    // A message that still waits is not sent after it was deleted.
    apart(&wire, [&a, &b]);
    for text in ["never mind", "hello"] {
        a.node.send_text(&b_at_a, text).unwrap();
    }
    let waiting = &a.messages(&b_at_a)[2];
    a.node.delete_message(&b_at_a, &waiting.id, true).unwrap();
    offer(&a, &b_at_a, "wrong.txt", b"oops");
    let (wrong, _) = file(&a, &b_at_a).unwrap();
    a.node.delete_message(&b_at_a, &wrong, true).unwrap();
    assert!(on_disk(&a).is_empty());
    let _wire = link(&a, &b);
    wait("delivery", || delivered(&a, &b_at_a));
    assert_eq!(b.texts(&a_at_b), ["notes.txt", "hello"]);
}

#[test]
fn a_file_goes_on_after_lost_links_restarts_and_damage() {
    let (mut a, mut b) = (Device::new("alice"), Device::new("bobby"));
    let (mut wire, a_at_b, b_at_a) = friends(&a, &b);
    let bytes = content(600 * PIECE_BYTES + 100);
    offer(&a, &b_at_a, "big.bin", &bytes);
    wait("the offer", || file_state(&b, &a_at_b) == "offered");
    answer(&b, &a_at_b, false, "accept");
    let done = |b: &Device| file(b, &a_at_b).unwrap().1.done;
    let mut before = 0;
    for round in 0..4 {
        wait("progress", || done(&b) > before);
        wire.cut();
        wait("links to end", || nearby(&a) == 0 && nearby(&b) == 0);
        if file_state(&b, &a_at_b) != "getting" {
            break;
        }
        let here = done(&b);
        assert!(here >= before, "nothing is fetched twice");
        before = here;
        if round % 2 == 1 {
            (a, b) = (a.restart(), b.restart());
        }
        if round == 2 {
            // A piece that can't be read any more, found by the last check.
            let path = on_disk(&b).remove(0);
            let mut stored = std::fs::read(&path).unwrap();
            stored[100] ^= 1;
            std::fs::write(path, stored).unwrap();
        }
        wire = link(&a, &b);
    }
    assert!(before > 0, "the link was cut while the file arrived");
    wait("the file", || file_state(&b, &a_at_b) == "received");
    assert!(saved(&b, &a_at_b).unwrap() == bytes);
    wait("the sender to know", || {
        file_state(&a, &b_at_a) == "received"
    });
}

#[test]
fn a_file_can_be_paused_declined_and_cancelled() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (_wire, a_at_b, b_at_a) = friends(&a, &b);
    let bytes = content(900 * PIECE_BYTES);
    offer(&a, &b_at_a, "big.bin", &bytes);
    wait("the offer", || file_state(&b, &a_at_b) == "offered");
    answer(&b, &a_at_b, false, "accept");
    wait("progress", || file(&b, &a_at_b).unwrap().1.done > 0);
    answer(&b, &a_at_b, false, "pause");
    thread::sleep(Duration::from_millis(200));
    let here = file(&b, &a_at_b).unwrap().1;
    thread::sleep(Duration::from_millis(200));
    assert_eq!(file(&b, &a_at_b).unwrap().1, here, "it stays paused");
    assert_eq!(here.state, "paused");
    // Messages still pass, and it goes on from there.
    a.node.send_text(&b_at_a, "still here").unwrap();
    wait("delivery", || delivered(&a, &b_at_a));
    answer(&b, &a_at_b, false, "accept");
    wait("progress", || file(&b, &a_at_b).unwrap().1.done > here.done);
    answer(&b, &a_at_b, false, "stop");
    wait("the sender to know", || {
        file_state(&a, &b_at_a) == "declined"
    });
    assert!(on_disk(&a).is_empty() && on_disk(&b).is_empty());

    // The sender takes one back while it arrives.
    offer(&a, &b_at_a, "big.bin", &bytes);
    wait("the offer", || file_state(&b, &a_at_b) == "offered");
    answer(&b, &a_at_b, false, "accept");
    wait("progress", || file(&b, &a_at_b).unwrap().1.done > 0);
    answer(&a, &b_at_a, true, "stop");
    wait("the receiver to know", || file_state(&b, &a_at_b) == "gone");
    assert_eq!(file_state(&a, &b_at_a), "cancelled");
    assert!(on_disk(&a).is_empty());
    wait("the partial file to go", || on_disk(&b).is_empty());
    assert_eq!(nearby(&a), 1, "the link was never lost");

    // Deleting the conversation also takes the offer back.
    offer(&a, &b_at_a, "again.bin", &bytes);
    wait("the offer", || file_state(&b, &a_at_b) == "offered");
    a.node.delete_messages(&b_at_a).unwrap();
    wait("the receiver to know", || file_state(&b, &a_at_b) == "gone");
}

#[test]
fn bad_files_and_strangers_are_refused() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let _wire = link(&a, &b);
    let (a_at_b, b_at_a) = (a.id_at(&b), b.id_at(&a));
    assert!(matches!(
        a.node.begin_file(&b_at_a, "x", 1),
        Err(CoreError::UnknownContact)
    ));
    a.node.add_contact(&b_at_a).unwrap();
    for (size, code) in [(0, "file_empty"), (u64::MAX, "file_too_large")] {
        let error = a.node.begin_file(&b_at_a, "x", size).unwrap_err();
        assert_eq!(error.code(), code);
    }
    // Shorter or longer than it was at the start.
    let token = a.node.begin_file(&b_at_a, "x", 10).unwrap();
    assert!(a.node.add_file_part(token, &[0; 11]).is_err());
    assert!(a.node.add_file_part(token + 1, &[0; 10]).is_err());
    a.node.add_file_part(token, &[0; 9]).unwrap();
    assert!(a.node.add_file_part(token, &[0; 1]).is_err());
    assert!(a.node.finish_file(token).is_err());
    assert!(on_disk(&a).is_empty());

    // Bobby has not accepted alice, so her offer has to wait.
    offer(&a, &b_at_a, "x.exe", &content(10));
    thread::sleep(Duration::from_millis(300));
    assert_eq!(b.node.snapshot().unwrap().conversations.len(), 0);
    b.node.add_contact(&a_at_b).unwrap();
    a.node.send_text(&b_at_a, "hello").unwrap();
    wait("the offer", || file_state(&b, &a_at_b) == "offered");
    let seen = file(&b, &a_at_b).unwrap().1;
    assert_eq!(seen.warning, Some("program"));

    b.node.block_contact(&a_at_b).unwrap();
    a.node.block_contact(&b_at_a).unwrap();
    assert_eq!(file_state(&a, &b_at_a), "cancelled");
    assert!(on_disk(&a).is_empty());
}

#[test]
fn large_files_wait_for_wifi() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let (wire, a_at_b, b_at_a) = friends(&a, &b);
    let large = content(2 * 1024 * 1024 + 1);
    offer(&a, &b_at_a, "large.bin", &large);
    wait("the offer", || file_state(&b, &a_at_b) == "offered");
    apart(&wire, [&a, &b]);
    answer(&b, &a_at_b, false, "accept");
    let (radio_a, radio_b) = (
        Arc::new(FakeRadio::default()),
        Arc::new(FakeRadio::default()),
    );
    for (device, radio) in [(&a, &radio_a), (&b, &radio_b)] {
        device
            .node
            .use_bluetooth(Arc::new(FakePlug(Arc::clone(radio))));
        device.node.set_bluetooth(true).unwrap();
    }
    join_radios(&radio_a, &radio_b);
    wait("bluetooth", || nearby(&a) == 1 && nearby(&b) == 1);
    let small = content(3 * PIECE_BYTES);
    offer(&a, &b_at_a, "small.bin", &small);
    wait("the offer", || b.messages(&a_at_b).len() == 2);
    answer(&b, &a_at_b, false, "accept");
    wait("the small file", || file_state(&b, &a_at_b) == "received");
    assert_eq!(saved(&b, &a_at_b).unwrap(), small);
    let first = b.messages(&a_at_b).remove(0).file.unwrap();
    assert_eq!((first.state.as_str(), first.done), ("getting", 0));
    assert!(first.needs_wifi);
    let _wire = join(&a, &b);
    wait("the large file", || {
        b.messages(&a_at_b)[0].file.as_ref().unwrap().state == "received"
    });
}

#[test]
fn only_contacts_see_that_someone_is_typing() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let typing = |device: &Device| device.node.snapshot().unwrap().nearby[0].typing;
    let _wire = link(&a, &b);
    let (a_at_b, b_at_a) = (a.id_at(&b), b.id_at(&a));
    let quiet = |why: &str| {
        thread::sleep(Duration::from_millis(200));
        assert!(!typing(&b), "{why}");
    };
    a.node.typing(&b_at_a, true).unwrap();
    quiet("alice did not add bobby");
    a.node.add_contact(&b_at_a).unwrap();
    a.node.typing(&b_at_a, true).unwrap();
    quiet("bobby did not add alice");
    b.node.add_contact(&a_at_b).unwrap();
    a.node.typing(&b_at_a, true).unwrap();
    wait("typing", || typing(&b));
    assert!(!typing(&a));
    a.node.typing(&b_at_a, false).unwrap();
    wait("the end of it", || !typing(&b));

    a.node.set_shows_typing(false).unwrap();
    a.node.typing(&b_at_a, true).unwrap();
    quiet("alice turned it off");
    a.node.set_shows_typing(true).unwrap();
    a.node.typing(&b_at_a, true).unwrap();
    wait("typing", || typing(&b));
    // Without another signal it ends by itself.
    thread::sleep(Duration::from_secs(7));
    assert!(!typing(&b));
}

#[test]
fn a_message_passes_through_several_carriers() {
    // Everyone knows everyone, but only neighbours in this row ever meet.
    let names = ["alice", "bobby", "carol", "david", "emily"];
    let row = names.map(Device::new);
    for device in &row {
        device.node.set_relay(true).unwrap();
    }
    for (n, one) in row.iter().enumerate() {
        for other in &row[n + 1..] {
            let (wire, _, _) = friends(one, other);
            apart(&wire, [one, other]);
        }
    }
    let [alice, bobby, carol, david, emily] = &row;
    let _wires = [link(alice, bobby), link(carol, david), link(david, emily)];
    let emily_at_alice = emily.id_at(alice);
    alice.node.send_text(&emily_at_alice, "by foot").unwrap();
    wait("bobby to carry it", || carried(bobby) == 1);
    assert!(emily.texts(&alice.id_at(emily)).is_empty());
    let _more = link(bobby, carol);
    wait("the message to arrive", || {
        emily.texts(&alice.id_at(emily)) == ["by foot"]
    });
    wait("the receipt to come back", || {
        delivered(alice, &emily_at_alice)
    });
    // Those in between can't read it, and don't see a message.
    for (device, other) in [(carol, alice), (david, alice), (carol, emily)] {
        assert!(device.texts(&other.id_at(device)).is_empty());
    }
}

#[test]
fn a_file_for_a_group_is_fetched_by_each_member_who_wants_it() {
    let [a, b, c] = ["alice", "bobby", "carol"].map(Device::new);
    let (_ab, a_at_b, b_at_a) = friends(&a, &b);
    let (_ac, a_at_c, c_at_a) = friends(&a, &c);
    let (_bc, _, _) = friends(&b, &c);
    let id = a
        .node
        .create_group("Street", &[b_at_a.clone(), c_at_a.clone()])
        .unwrap();
    wait("invitations", || {
        status(&b, &id) == "invited" && status(&c, &id) == "invited"
    });
    b.node.answer_group(&id, true).unwrap();
    c.node.answer_group(&id, true).unwrap();
    wait("everyone to know", || {
        [&a, &b, &c].iter().all(|device| joined(device, &id) == 3)
    });
    a.node.typing(&id, true).unwrap();
    let typing = |device: &Device| {
        let nearby = device.node.snapshot().unwrap().nearby;
        nearby.into_iter().find_map(|near| near.typing_in)
    };
    wait("the typing signal", || typing(&b).as_ref() == Some(&id));

    let bytes = content(300_000);
    offer(&a, &id, "map.bin", &bytes);
    assert_eq!(on_disk(&a).len(), 1, "one copy for everyone");
    let last = |device: &Device| device.node.group_messages(&id).unwrap().pop();
    wait("the offers", || {
        last(&b).is_some_and(|m| m.file.is_some()) && last(&c).is_some_and(|m| m.file.is_some())
    });
    let state = |device: &Device| last(device).unwrap().file.unwrap().state;
    let choose = |device: &Device, from: &str, answer: &str| {
        let message = last(device).unwrap().id;
        device.node.answer_file(from, &message, false, answer)
    };
    assert_eq!(last(&b).unwrap().text, "map.bin");
    assert!(b.messages(&a_at_b).is_empty(), "not in the conversation");
    choose(&b, &a_at_b, "accept").unwrap();
    wait("bobby to have it", || state(&b) == "received");
    let mut got = Vec::new();
    b.node
        .save_file(&a_at_b, &last(&b).unwrap().id, |_| Ok(&mut got))
        .unwrap();
    assert_eq!(got, bytes);
    let copies = || {
        let mut files: Vec<_> = last(&a)
            .unwrap()
            .copies
            .into_iter()
            .map(|c| c.file)
            .collect();
        files.sort();
        files
    };
    let some = |state: &str| Some(state.to_owned());
    wait("alice to know", || {
        copies() == [some("offered"), some("received")]
    });
    let list = a.node.files().unwrap();
    assert_eq!((list.files.len(), list.used), (1, 300_000));
    assert_eq!(list.files[0].username, "Street");

    // Deleting the conversation with bobby leaves the group alone.
    b.node.delete_messages(&a_at_b).unwrap();
    assert_eq!(state(&b), "received");
    // Carol is removed before she took it.
    a.node.remove_from_group(&id, &c_at_a).unwrap();
    wait("carol to hear it", || state(&c) == "gone");
    assert!(choose(&c, &a_at_c, "accept").is_err());
    assert!(on_disk(&a).is_empty());

    // Taken back, and deleted with the group's messages.
    offer(&a, &id, "two.bin", &content(1_000));
    wait("the second offer", || last(&b).unwrap().text == "two.bin");
    let second = last(&a).unwrap().id;
    a.node.answer_file(&id, &second, true, "stop").unwrap();
    wait("bobby to hear it", || state(&b) == "gone");
    assert_eq!(on_disk(&b).len(), 1);
    b.node.delete_messages(&id).unwrap();
    assert!(on_disk(&b).is_empty());
}

#[test]
fn a_code_makes_contacts_as_soon_as_the_person_is_reached() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    let code = b.node.snapshot().unwrap().code.unwrap();
    let own = a.node.snapshot().unwrap().code.unwrap();
    assert!(matches!(a.node.add_by_code(&own), Err(CoreError::OwnCode)));
    assert!(matches!(
        a.node.add_by_code("FH.x"),
        Err(CoreError::BadCode)
    ));
    a.node
        .add_by_code(&format!("My FINAL-HOPE code: {code}"))
        .unwrap();
    a.node.add_by_code(&code).unwrap();
    let snapshot = a.node.snapshot().unwrap();
    assert_eq!(snapshot.expected.len(), 1);
    assert!(snapshot.conversations.is_empty());
    let a = a.restart();
    assert_eq!(a.node.snapshot().unwrap().expected.len(), 1);

    let _wire = join(&a, &b);
    wait("the contact", || {
        !a.node.snapshot().unwrap().conversations.is_empty()
    });
    let snapshot = a.node.snapshot().unwrap();
    assert!(snapshot.expected.is_empty());
    assert_eq!(snapshot.conversations[0].username, "bobby");
    assert_eq!(snapshot.conversations[0].relationship, "added");
    a.node.send_text(&b.id_at(&a), "from far away").unwrap();
    let a_at_b = a.id_at(&b);
    wait("the message", || b.texts(&a_at_b) == ["from far away"]);
}

#[test]
fn an_expected_person_can_be_given_up() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    a.node
        .add_by_code(&b.node.snapshot().unwrap().code.unwrap())
        .unwrap();
    let expected = a.node.snapshot().unwrap().expected;
    a.node.stop_expecting(&expected[0].id).unwrap();
    assert!(a.node.snapshot().unwrap().expected.is_empty());
}

/// Needs the internet, so it only runs when asked for.
#[test]
#[ignore = "uses public servers"]
fn two_apps_talk_over_the_internet_with_only_a_code() {
    let (a, b) = (Device::new("alice"), Device::new("bobby"));
    a.node.set_internet(true).unwrap();
    b.node.set_internet(true).unwrap();
    a.node
        .add_by_code(&b.node.snapshot().unwrap().code.unwrap())
        .unwrap();
    let started = Instant::now();
    while a.node.snapshot().unwrap().nearby.is_empty() {
        assert!(started.elapsed() < Duration::from_secs(90), "no link");
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(a.node.snapshot().unwrap().nearby[0].route, Route::Internet);
    a.node.send_text(&b.id_at(&a), "over the internet").unwrap();
    let a_at_b = a.id_at(&b);
    wait("the message", || b.texts(&a_at_b) == ["over the internet"]);
    b.node.set_internet(false).unwrap();
    wait("the end of the link", || {
        a.node.snapshot().unwrap().nearby.is_empty()
    });
}

#[test]
fn nobody_is_findable_by_name_until_they_choose_it() {
    let a = Device::new("alice");
    assert!(!a.node.snapshot().unwrap().findable_by_name);
    a.node.set_findable_by_name(true).unwrap();
    assert!(a.node.snapshot().unwrap().findable_by_name);
    a.node.set_internet(false).unwrap();
    assert!(matches!(a.node.find_by_name("bobby"), Err(CoreError::InternetOff)));
    assert!(matches!(a.node.find_by_name("1x"), Err(CoreError::Username(_))));
}

/// Needs the internet, so it only runs when asked for.
#[test]
#[ignore = "uses public servers"]
fn a_findable_person_is_found_by_name_until_they_stop_it() {
    // Names are shared with everyone on the lookup server, so each run uses a new one.
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let name = format!("t{}", nanos % 10u128.pow(18));
    let (a, b) = (Device::new(&name), Device::new("bobby"));
    a.node.set_internet(true).unwrap();
    b.node.set_internet(true).unwrap();
    assert!(matches!(b.node.find_by_name(&name), Err(CoreError::NameNotFound)));
    a.node.set_findable_by_name(true).unwrap();
    let code = a.node.snapshot().unwrap().code.unwrap();
    let started = Instant::now();
    while b.node.find_by_name(&name).ok().as_ref() != Some(&code) {
        assert!(started.elapsed() < Duration::from_secs(60), "not found");
        thread::sleep(Duration::from_secs(1));
    }
    assert!(matches!(a.node.find_by_name(&name), Err(CoreError::OwnCode)));
    a.node.set_findable_by_name(false).unwrap();
    let started = Instant::now();
    while !matches!(b.node.find_by_name(&name), Err(CoreError::NameNotFound)) {
        assert!(started.elapsed() < Duration::from_secs(60), "still found");
        thread::sleep(Duration::from_secs(1));
    }
}
