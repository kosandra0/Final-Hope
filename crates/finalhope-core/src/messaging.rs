//! Contacts, sending, receiving and receipts. No threads and no network here:
//! `node` carries the packets.
//!
//! Every change to an encryption session is saved in the same transaction as
//! the message it belongs to, so a crash can't reuse or lose a key.

use std::collections::HashSet;

use finalhope_domain::DeliveryState;
use finalhope_e2ee::{Account, Bundle, E2eeError, Session as Ratchet};
use finalhope_identity::{PublicKey, safety_number};
use finalhope_protocol::{
    Body, CipherSuite, Envelope, Id, Kind,
    packet::{Alert, Content, Live, Packet, Place, Reason},
    random_id,
};
use finalhope_storage::{CarriedRow, ContactRow, MessageRow, SessionRow};
use finalhope_username::Username;
use serde::{Deserialize, Serialize};

use crate::{Core, CoreError, Session, Unlocked, files::FileInfo, groups::parse_group, now_ms};

pub const MAX_TEXT_CHARS: usize = 4_000;
const MAX_ALERT_CHARS: usize = 500;
/// An old call for help misleads more than it helps.
const ALERT_LIFETIME_MS: i64 = 24 * 60 * 60 * 1000;
const ALERT_PAUSE_MS: i64 = 30_000;
/// More alerts from one person in this time are shown, but don't sound again.
const ALERT_QUIET_MS: i64 = 60_000;
/// Where someone was yesterday is of no use, and nobody should learn it late.
const PLACE_LIFETIME_MS: i64 = 24 * 60 * 60 * 1000;
const SHOWN_ALERTS: u32 = 200;
const LIFETIME_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const ROTATE_AFTER_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const MAX_ATTEMPTS: u32 = 3;
const MAX_REQUESTS: u32 = 100;
const MAX_MESSAGES_PER_REQUEST: u32 = 20;
pub(crate) const SHOWN_MESSAGES: u32 = 500;

/// A message passes through this many other devices at most.
const MAX_RELAYS: u32 = 3;
/// Given to a carrier at once. The rest follows with the next keep-alive.
const MAX_OFFERED: usize = 100;
/// Limits on what is carried: from one sender, and in total.
const CARRY_FROM_ONE: (u32, u64) = (2_000, 4 * 1024 * 1024);
const CARRY_IN_ALL: (u32, u64) = (10_000, 32 * 1024 * 1024);

pub(crate) const ADDED: &str = "added";
const REQUEST: &str = "request";
const BLOCKED: &str = "blocked";

/// What a linked device told us about itself. The name is only a claim.
#[derive(Debug, Clone)]
pub(crate) struct Peer {
    pub key: PublicKey,
    pub username: String,
    pub bundle: Vec<u8>,
    /// It carries messages for its contacts.
    pub carries: bool,
}

impl Peer {
    /// Someone who is not linked now, as they were when last seen.
    fn absent(contact: ContactRow) -> Result<Self, CoreError> {
        Ok(Self {
            key: PublicKey::from_bytes(&contact.public_key).ok_or(CoreError::UnknownContact)?,
            username: contact.username,
            bundle: contact.bundle,
            carries: false,
        })
    }
}

/// What arrived, for a notification. It says no more than this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum News {
    Message,
    Alert,
}

/// What a notification about something that arrived may say. `from` and
/// `text` are there only if the person chose to show them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrival {
    pub news: News,
    pub from: Option<String>,
    pub text: Option<String>,
}

/// Replaces text written between `||` marks (hidden until tapped in the chat) with a placeholder,
/// so a notification never shows it. An unpaired `||` stays as it is.
pub fn hide_spoilers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("||") {
        let after = &rest[start + 2..];
        match after.find("||") {
            Some(end) if end > 0 => {
                out.push_str(&rest[..start]);
                out.push_str("[hidden]");
                rest = &after[end + 2..];
            }
            _ => break,
        }
    }
    out.push_str(rest);
    out
}

/// How much of a message a notification shows.
const NOTE_CHARS: usize = 200;

/// What handling one envelope led to.
pub(crate) struct Received {
    pub replies: Vec<Packet>,
    pub arrival: Option<Arrival>,
    /// People to whom something can go now.
    pub pump: Vec<PublicKey>,
    /// We carry this now. The device that brought it has it already.
    pub carried: Option<Id>,
}

impl From<Vec<Packet>> for Received {
    fn from(replies: Vec<Packet>) -> Self {
        Self {
            replies,
            arrival: None,
            pump: Vec::new(),
            carried: None,
        }
    }
}

/// What is special about a message that is being saved.
#[derive(Default)]
pub(crate) struct Draft {
    pub alert: Option<Alert>,
    /// Its group, and the ID all copies share. Without that ID it is hidden.
    pub group: Option<(Id, Option<Id>)>,
    pub place: bool,
    /// It offers the file with this ID.
    pub file: Option<Id>,
    /// It says what became of a file, and is hidden.
    pub note: bool,
    /// The shared ID of the message it answers.
    pub reply_to: Option<Id>,
}

impl Draft {
    fn is_hidden(&self) -> bool {
        self.note || matches!(self.group, Some((_, None)))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Conversation {
    /// The contact's public key in hex. It identifies them in every command.
    pub id: String,
    pub username: String,
    pub short_code: String,
    pub relationship: String,
    pub verified: bool,
    pub safety_number: String,
    /// Another known identity uses the same name.
    pub name_conflict: bool,
    pub unread: u32,
    /// New messages don't make a notification. Alerts still do.
    pub muted: bool,
    /// The animated picture they chose, 0 for none.
    pub picture: u32,
    pub last_text: Option<String>,
    pub last_alert: Option<&'static str>,
    /// The last message is a place.
    pub last_place: bool,
    /// The last message is a file, and `last_text` is its name.
    pub last_file: bool,
    pub last_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Message {
    pub id: String,
    pub outgoing: bool,
    pub text: String,
    pub created_at_ms: i64,
    pub state: String,
    /// The kind of alert, if it is one.
    pub alert: Option<&'static str>,
    pub place: Option<SharedPlace>,
    /// If it is set, `text` is the name of the file.
    pub file: Option<FileInfo>,
    /// The message it answers.
    pub reply: Option<Quote>,
    /// Ours only: when the recipient saw it, by the recipient's clock.
    pub seen_at_ms: Option<i64>,
}

/// How long a note that we saw someone's messages waits to be accepted before it is sent again.
const SEEN_RETRY_MS: i64 = 30_000;

/// That we saw a contact's messages, until the contact accepts the note. Kept in the settings.
#[derive(Debug, Clone, Copy, PartialEq)]
struct SeenNote {
    up_to: Id,
    at_ms: i64,
    /// The receipt that last carried it.
    sent_as: Option<Id>,
    tried_ms: i64,
}

impl SeenNote {
    fn setting(contact: &[u8]) -> String {
        format!("seen_note:{}", hex(contact))
    }

    fn write(&self) -> String {
        let sent_as = self.sent_as.map_or_else(|| "-".into(), |id| hex(&id));
        format!("{} {} {} {}", hex(&self.up_to), self.at_ms, sent_as, self.tried_ms)
    }

    fn read(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.split(' ').collect();
        let [up_to, at_ms, sent_as, tried_ms] = parts[..] else {
            return None;
        };
        Some(Self {
            up_to: parse_group(up_to).ok()?,
            at_ms: at_ms.parse().ok()?,
            sent_as: match sent_as {
                "-" => None,
                id => Some(parse_group(id).ok()?),
            },
            tried_ms: tried_ms.parse().ok()?,
        })
    }
}

/// A short form of the message a reply answers.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Quote {
    pub id: String,
    /// It was written on this device.
    pub outgoing: bool,
    /// Empty when the message is gone or was never here.
    pub text: String,
}

/// How much of the answered message a quote shows.
const QUOTE_CHARS: usize = 120;

/// Where someone says they were at one moment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SharedPlace {
    /// Degrees, WGS 84.
    pub latitude: f64,
    pub longitude: f64,
    /// Radius in metres, if it was measured.
    pub accuracy_m: Option<u32>,
    pub taken_at_ms: i64,
    /// A live location: 32 hex characters, the same in every update of one session.
    #[serde(default)]
    pub live_session: Option<String>,
    /// Until when the live location is shared (sender's clock). At or before `taken_at_ms`: ended.
    #[serde(default)]
    pub live_until_ms: Option<i64>,
    /// The first update of a live location. Later ones don't notify or count as unread.
    #[serde(default)]
    pub live_first: bool,
}

impl From<Place> for SharedPlace {
    fn from(place: Place) -> Self {
        Self {
            latitude: f64::from(place.latitude_e7) / 1e7,
            longitude: f64::from(place.longitude_e7) / 1e7,
            accuracy_m: place.accuracy_m,
            taken_at_ms: i64::try_from(place.taken_at_ms).unwrap_or(i64::MAX),
            live_session: place.live.map(|live| hex(&live.session)),
            live_until_ms: place.live.map(|live| i64::try_from(live.until_ms).unwrap_or(i64::MAX)),
            live_first: place.live.is_some_and(|live| live.first),
        }
    }
}

impl SharedPlace {
    #[allow(clippy::cast_possible_truncation)]
    fn to_wire(&self) -> Option<Place> {
        if !(self.latitude.abs() <= 90.0 && self.longitude.abs() <= 180.0) {
            return None;
        }
        let place = Place {
            latitude_e7: (self.latitude * 1e7).round() as i32,
            longitude_e7: (self.longitude * 1e7).round() as i32,
            accuracy_m: self.accuracy_m,
            taken_at_ms: u64::try_from(self.taken_at_ms).ok()?,
            live: match (&self.live_session, self.live_until_ms) {
                (None, None) => None,
                (Some(session), Some(until_ms)) => Some(Live {
                    session: parse_session(session)?,
                    until_ms: u64::try_from(until_ms).ok()?,
                    first: self.live_first,
                }),
                _ => return None,
            },
        };
        place.is_valid().then_some(place)
    }
}

/// An alert that was sent to, or came from, one contact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AlertNote {
    pub contact: String,
    pub username: String,
    pub verified: bool,
    pub outgoing: bool,
    pub alert: &'static str,
    pub text: String,
    /// By the clock of whoever wrote it.
    pub sent_at_ms: i64,
    pub received_at_ms: i64,
    pub state: String,
}

/// A live location's session: exactly 32 hex characters.
fn parse_session(text: &str) -> Option<[u8; 16]> {
    if text.len() != 32 || !text.is_ascii() {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..16).map(|n| u8::from_str_radix(&text[n * 2..n * 2 + 2], 16).ok()).collect();
    bytes?.try_into().ok()
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn parse_key(text: &str) -> Result<PublicKey, CoreError> {
    if text.len() != 64 || !text.is_ascii() {
        return Err(CoreError::UnknownContact);
    }
    let bytes: Option<Vec<u8>> = (0..32)
        .map(|n| u8::from_str_radix(&text[n * 2..n * 2 + 2], 16).ok())
        .collect();
    bytes
        .and_then(|bytes| PublicKey::from_bytes(&bytes))
        .ok_or(CoreError::UnknownContact)
}

pub(crate) fn message_place(contact: &[u8], outgoing: bool, message_id: &[u8]) -> Vec<u8> {
    [b"message", contact, &[u8::from(outgoing)], message_id].concat()
}

fn session_place(contact: &[u8], session_id: &str) -> Vec<u8> {
    [b"session", contact, session_id.as_bytes()].concat()
}

const ACCOUNT_PLACE: &[u8] = b"account";

/// Moves a message to `to`, or leaves it alone if that step is not allowed.
pub(crate) fn step(row: &MessageRow, to: DeliveryState) -> Option<&'static str> {
    DeliveryState::from_name(&row.state)?
        .advance(to)
        .ok()
        .map(DeliveryState::name)
}

pub(crate) fn is_finished(row: &MessageRow) -> bool {
    use DeliveryState::{Cancelled, Delivered, Expired, FailedPermanent};
    matches!(
        DeliveryState::from_name(&row.state),
        Some(Cancelled | Delivered | Expired | FailedPermanent)
    )
}

/// Not on its way to anyone.
fn is_waiting(row: &MessageRow) -> bool {
    use DeliveryState::{FailedRetryable, Queued, WaitingForPeer};
    matches!(
        DeliveryState::from_name(&row.state),
        Some(Queued | WaitingForPeer | FailedRetryable)
    )
}

impl Core {
    pub(crate) fn unlocked(&self) -> Result<&Unlocked, CoreError> {
        self.unlocked.as_ref().ok_or(CoreError::NotReady)
    }

    pub(crate) fn our_key(&self) -> Result<PublicKey, CoreError> {
        Ok(self.unlocked()?.identity.public_key())
    }

    fn encryption_account(&self) -> Result<Account, CoreError> {
        let unlocked = self.unlocked()?;
        let now = now_ms();
        let (account, save) = match self.storage.account()? {
            None => (Account::generate(), true),
            Some((sealed, rotated_at)) => {
                let mut account = Account::restore(&unlocked.vault.open(ACCOUNT_PLACE, &sealed)?)?;
                let due = now.saturating_sub(rotated_at) > ROTATE_AFTER_MS;
                if due {
                    account.rotate();
                }
                (account, due)
            }
        };
        if save {
            let sealed = unlocked.vault.seal(ACCOUNT_PLACE, &account.save()?)?;
            self.storage.save_account(&sealed, now)?;
        }
        Ok(account)
    }

    /// The first packet on every link.
    pub(crate) fn hello(&self) -> Result<Packet, CoreError> {
        let Session::Ready { profile } = self.session() else {
            return Err(CoreError::NotReady);
        };
        let bundle = self
            .encryption_account()?
            .bundle(&self.unlocked()?.identity)?;
        Ok(Packet::Hello {
            username: profile.username.clone(),
            bundle,
            carries: self.relay_wanted()?,
            picture: self.picture()?,
            hides_seen: !self.shows_last_seen()?,
        })
    }

    /// Checks what a device says about itself. Blocked people are refused.
    pub(crate) fn meet(
        &self,
        key: PublicKey,
        username: &str,
        bundle: Vec<u8>,
        carries: bool,
        picture: u32,
        hides_seen: bool,
    ) -> Result<Peer, CoreError> {
        Bundle::decode(&bundle, &key)?;
        let username = Username::parse(username)?.as_str().to_owned();
        if let Some(contact) = self.storage.contact(key.as_bytes())? {
            if contact.relationship == BLOCKED {
                return Err(CoreError::Blocked);
            }
            self.storage
                .refresh_contact(key.as_bytes(), &username, &bundle)?;
        }
        self.storage.acks_direct(key.as_bytes())?;
        self.set_their_picture(key.as_bytes(), picture)?;
        self.set_their_privacy(key.as_bytes(), hides_seen)?;
        if self.stop_expecting(&key)? {
            self.add_contact(&Peer {
                key,
                username: username.clone(),
                bundle: bundle.clone(),
                carries,
            })?;
        }
        if self.is_added(&key)? {
            self.repeat_notices(&key)?;
        }
        Ok(Peer {
            key,
            username,
            bundle,
            carries,
        })
    }

    pub(crate) fn add_contact(&self, peer: &Peer) -> Result<(), CoreError> {
        match self.storage.contact(peer.key.as_bytes())? {
            Some(_) => self.accept_contact(&peer.key),
            None => self.insert_contact(peer, ADDED),
        }
    }

    fn insert_contact(&self, peer: &Peer, relationship: &str) -> Result<(), CoreError> {
        Ok(self.storage.add_contact(&ContactRow {
            public_key: peer.key.as_bytes().to_vec(),
            username: peer.username.clone(),
            relationship: relationship.into(),
            verified: false,
            bundle: peer.bundle.clone(),
            created_at_ms: now_ms(),
        })?)
    }

    pub(crate) fn known(&self, key: &PublicKey) -> Result<ContactRow, CoreError> {
        self.storage
            .contact(key.as_bytes())?
            .ok_or(CoreError::UnknownContact)
    }

    /// Accepts a request or unblocks someone.
    pub(crate) fn accept_contact(&self, key: &PublicKey) -> Result<(), CoreError> {
        self.known(key)?;
        Ok(self.storage.set_relationship(key.as_bytes(), ADDED)?)
    }

    pub(crate) fn block_contact(&self, key: &PublicKey) -> Result<(), CoreError> {
        self.known(key)?;
        self.storage.atomically(|| {
            self.storage.set_relationship(key.as_bytes(), BLOCKED)?;
            for row in self.storage.unfinished(Some(key.as_bytes()))? {
                self.give_up(&row)?;
            }
            self.stop_files(key.as_bytes())
        })?;
        self.tidy_files()
    }

    pub(crate) fn set_verified(&self, key: &PublicKey, verified: bool) -> Result<(), CoreError> {
        self.known(key)?;
        Ok(self.storage.set_verified(key.as_bytes(), verified)?)
    }

    /// Also notes, for the contact, that we saw its messages, if we share that.
    pub(crate) fn mark_read(&self, key: &PublicKey) -> Result<bool, CoreError> {
        let contact = key.as_bytes();
        let was_unread = self.storage.mark_read(contact)?;
        if was_unread
            && self.shows_seen()?
            && let Some(up_to) = self.storage.latest_received(contact)?
            && let Ok(up_to) = Id::try_from(up_to.as_slice())
        {
            let note = SeenNote {
                up_to,
                at_ms: now_ms(),
                sent_as: None,
                tried_ms: 0,
            };
            self.storage.set_setting(&SeenNote::setting(contact), &note.write())?;
        }
        Ok(was_unread)
    }

    /// The note that we saw the contact's messages, if it is due.
    fn seen_note(&self, peer: &Peer) -> Result<Option<Packet>, CoreError> {
        let setting = SeenNote::setting(peer.key.as_bytes());
        let Some(mut note) = self.storage.setting(&setting)?.as_deref().and_then(SeenNote::read) else {
            return Ok(None);
        };
        let now = now_ms();
        if note.sent_as.is_some() && now - note.tried_ms < SEEN_RETRY_MS {
            return Ok(None);
        }
        let receipt = random_id().map_err(|_| E2eeError::Randomness)?;
        let content = Content::Seen {
            up_to: note.up_to,
            at_ms: u64::try_from(note.at_ms).unwrap_or(0),
        };
        let bytes = self.envelope(peer, Kind::DeliveryAck, receipt, (now, now + LIFETIME_MS), content)?;
        note.sent_as = Some(receipt);
        note.tried_ms = now;
        self.storage.set_setting(&setting, &note.write())?;
        Ok(Some(Packet::Envelope(bytes)))
    }

    pub(crate) fn conversations(&self) -> Result<Vec<Conversation>, CoreError> {
        let Session::Ready { profile } = self.session() else {
            return Ok(Vec::new());
        };
        let ours = self.our_key()?;
        let contacts = self.storage.contacts()?;
        let mut list = Vec::with_capacity(contacts.len());
        for contact in &contacts {
            let key =
                PublicKey::from_bytes(&contact.public_key).ok_or(CoreError::UnknownContact)?;
            let last = self.storage.messages(&contact.public_key, 1)?.pop();
            list.push(Conversation {
                id: hex(&contact.public_key),
                username: contact.username.clone(),
                short_code: key.short_code(),
                relationship: contact.relationship.clone(),
                verified: contact.verified,
                safety_number: safety_number(&ours, &key),
                // A verified contact is known for sure, so the same name is no longer a warning.
                name_conflict: !contact.verified
                    && (contact.username == profile.username
                        || contacts.iter().any(|other| {
                            other.username == contact.username && other.public_key != contact.public_key
                        })),
                unread: self.storage.unread_count(&contact.public_key)?,
                muted: self.is_muted(&contact.public_key)?,
                picture: self.their_picture(&contact.public_key)?,
                last_text: last.as_ref().map(|row| self.read_text(row)).transpose()?,
                last_alert: last
                    .as_ref()
                    .and_then(|row| Alert::from_number(row.alert))
                    .map(Alert::name),
                last_place: last.as_ref().is_some_and(|row| row.place),
                last_file: last.as_ref().is_some_and(|row| row.file),
                last_at_ms: last.map(|row| row.created_at_ms),
            });
        }
        list.sort_by_key(|conversation| std::cmp::Reverse(conversation.last_at_ms));
        Ok(list)
    }

    pub(crate) fn read_text(&self, row: &MessageRow) -> Result<String, CoreError> {
        if row.file {
            return self.file_name(row);
        }
        let place = message_place(&row.contact, row.outgoing, &row.message_id);
        let plain = self.unlocked()?.vault.open(&place, &row.sealed)?;
        if row.place {
            return Ok(String::new());
        }
        if row.group_id.is_some() {
            return Ok(match Content::decode(&plain) {
                Some(Content::GroupText { text, .. }) => text,
                _ => String::new(),
            });
        }
        Ok(String::from_utf8_lossy(&plain).into_owned())
    }

    pub(crate) fn messages(&self, key: &PublicKey, limit: u32) -> Result<Vec<Message>, CoreError> {
        self.storage
            .messages(key.as_bytes(), limit)?
            .iter()
            .map(|row| self.shown(row))
            .collect()
    }

    pub(crate) fn shown(&self, row: &MessageRow) -> Result<Message, CoreError> {
        Ok(Message {
            id: hex(&row.message_id),
            outgoing: row.outgoing,
            text: self.read_text(row)?,
            created_at_ms: row.created_at_ms,
            state: row.state.clone(),
            alert: Alert::from_number(row.alert).map(Alert::name),
            place: self.read_place(row)?,
            file: self.file_info(row)?,
            reply: self.quote(row)?,
            seen_at_ms: row.seen_at_ms.filter(|_| row.outgoing),
        })
    }

    fn quote(&self, row: &MessageRow) -> Result<Option<Quote>, CoreError> {
        let Some(id) = &row.reply_to else {
            return Ok(None);
        };
        let mut quote = Quote {
            id: hex(id),
            outgoing: false,
            text: String::new(),
        };
        for outgoing in [true, false] {
            if let Some(answered) = self.storage.message(&row.contact, outgoing, id)? {
                quote.outgoing = outgoing;
                // A deleted or damaged message leaves the quote empty.
                quote.text = self
                    .read_text(&answered)
                    .unwrap_or_default()
                    .chars()
                    .take(QUOTE_CHARS)
                    .collect();
                break;
            }
        }
        Ok(Some(quote))
    }

    fn read_place(&self, row: &MessageRow) -> Result<Option<SharedPlace>, CoreError> {
        if !row.place {
            return Ok(None);
        }
        let place = message_place(&row.contact, row.outgoing, &row.message_id);
        let plain = self.unlocked()?.vault.open(&place, &row.sealed)?;
        match Content::decode(&plain) {
            Some(Content::Place(place)) => Ok(Some(place.into())),
            _ => Err(E2eeError::Damaged.into()),
        }
    }

    /// Saves a place for one contact. Nothing else in the app ever sends one.
    pub(crate) fn queue_place(
        &self,
        key: &PublicKey,
        place: &SharedPlace,
    ) -> Result<(), CoreError> {
        let place = place.to_wire().ok_or(CoreError::BadPlace)?;
        if !self.is_added(key)? {
            return Err(CoreError::UnknownContact);
        }
        let draft = Draft {
            place: true,
            ..Draft::default()
        };
        let plain = Content::Place(place).encode();
        self.queue(key.as_bytes(), &plain, &draft, now_ms())
    }

    /// Saves a message to be sent whenever the contact can be reached.
    /// `reply_to`: the shared ID of a message in this conversation that it answers.
    pub(crate) fn queue_text(
        &self,
        key: &PublicKey,
        text: &str,
        reply_to: Option<Id>,
    ) -> Result<(), CoreError> {
        if text.trim().is_empty() {
            return Err(CoreError::TextEmpty);
        }
        if text.chars().count() > MAX_TEXT_CHARS {
            return Err(CoreError::TextTooLong);
        }
        let contact = self.known(key)?;
        if contact.relationship == BLOCKED {
            return Err(CoreError::Blocked);
        }
        if let Some(id) = reply_to {
            let mut found = false;
            for outgoing in [true, false] {
                found |= self.storage.message(&contact.public_key, outgoing, &id)?.is_some();
            }
            if !found {
                return Err(CoreError::UnknownMessage);
            }
        }
        let draft = Draft {
            reply_to,
            ..Draft::default()
        };
        self.storage.atomically(|| {
            // Writing to someone who sent a request accepts the request.
            self.storage.set_relationship(&contact.public_key, ADDED)?;
            self.queue(&contact.public_key, text.as_bytes(), &draft, now_ms())
        })
    }

    /// For everything but text and alerts, `plain` is the encoded content, and otherwise the text.
    pub(crate) fn queue(
        &self,
        contact: &[u8],
        plain: &[u8],
        draft: &Draft,
        now: i64,
    ) -> Result<(), CoreError> {
        let message_id = match draft.file {
            Some(id) => id,
            None => random_id().map_err(|_| E2eeError::Randomness)?,
        };
        let place = message_place(contact, true, &message_id);
        let lifetime = match draft {
            Draft { alert: Some(_), .. } => ALERT_LIFETIME_MS,
            Draft { place: true, .. } => PLACE_LIFETIME_MS,
            _ => LIFETIME_MS,
        };
        Ok(self.storage.add_message(&MessageRow {
            contact: contact.to_vec(),
            outgoing: true,
            message_id: message_id.to_vec(),
            sealed: self.unlocked()?.vault.seal(&place, plain)?,
            created_at_ms: now,
            expires_at_ms: now + lifetime,
            state: DeliveryState::Queued.name().into(),
            envelope: None,
            attempts: 0,
            unread: false,
            alert: draft.alert.map_or(0, |alert| alert as u32),
            sent_at_ms: now,
            group_id: draft.group.map(|(group, _)| group.to_vec()),
            group_message: draft
                .group
                .and_then(|(_, message)| message)
                .map(|message| message.to_vec()),
            hidden: draft.is_hidden(),
            place: draft.place,
            file: draft.file.is_some(),
            reply_to: draft.reply_to.map(|id| id.to_vec()),
            seen_at_ms: None,
        })?)
    }

    /// Saves an alert for every contact. Returns who it is for.
    pub(crate) fn queue_alert(&self, alert: &str, text: &str) -> Result<Vec<PublicKey>, CoreError> {
        let alert = Alert::ALL
            .into_iter()
            .find(|kind| kind.name() == alert)
            .ok_or(CoreError::UnknownAlert)?;
        let text = text.trim();
        if text.chars().count() > MAX_ALERT_CHARS {
            return Err(CoreError::TextTooLong);
        }
        let now = now_ms();
        let since = self.storage.last_alert(None)?.map(|last| now - last);
        if since.is_some_and(|since| (0..ALERT_PAUSE_MS).contains(&since)) {
            return Err(CoreError::AlertTooSoon);
        }
        let contacts: Vec<_> = self
            .storage
            .contacts()?
            .into_iter()
            .filter(|contact| contact.relationship == ADDED)
            .collect();
        if contacts.is_empty() {
            return Err(CoreError::NoContacts);
        }
        let draft = Draft {
            alert: Some(alert),
            ..Draft::default()
        };
        self.storage.atomically(|| {
            for contact in &contacts {
                self.queue(&contact.public_key, text.as_bytes(), &draft, now)?;
            }
            Ok::<_, CoreError>(())
        })?;
        contacts
            .iter()
            .map(|contact| {
                PublicKey::from_bytes(&contact.public_key).ok_or(CoreError::UnknownContact)
            })
            .collect()
    }

    /// Newest first.
    pub(crate) fn alerts(&self) -> Result<Vec<AlertNote>, CoreError> {
        let contacts = self.storage.contacts()?;
        let mut notes = Vec::new();
        for row in self.storage.alerts(SHOWN_ALERTS)? {
            let Some(alert) = Alert::from_number(row.alert) else {
                continue;
            };
            let Some(contact) = contacts.iter().find(|c| c.public_key == row.contact) else {
                continue;
            };
            notes.push(AlertNote {
                contact: hex(&row.contact),
                username: contact.username.clone(),
                verified: contact.verified,
                outgoing: row.outgoing,
                alert: alert.name(),
                text: self.read_text(&row)?,
                sent_at_ms: row.sent_at_ms,
                received_at_ms: row.created_at_ms,
                state: row.state,
            });
        }
        Ok(notes)
    }

    pub(crate) fn unread_alerts(&self) -> Result<u32, CoreError> {
        Ok(self.storage.unread_alerts()?)
    }

    pub(crate) fn mark_alerts_read(&self) -> Result<bool, CoreError> {
        Ok(self.storage.mark_alerts_read()?)
    }

    /// Deletes a conversation on this device only. What was not sent yet is not
    /// sent any more.
    pub(crate) fn delete_messages(&self, key: &PublicKey) -> Result<(), CoreError> {
        let contact = key.as_bytes().as_slice();
        self.known(key)?;
        self.storage.atomically(|| {
            for row in self.storage.unfinished(Some(contact))? {
                if row.group_id.is_none() && !row.hidden {
                    self.give_up(&row)?;
                }
            }
            self.end_files(contact)?;
            self.storage.delete_messages(Some(contact), None)?;
            Ok::<_, CoreError>(())
        })?;
        self.tidy_files()
    }

    /// How far the messages that are not finished have come.
    pub(crate) fn unfinished_states(&self) -> Result<Vec<DeliveryState>, CoreError> {
        let rows = self.storage.unfinished(None)?;
        let states = rows.iter().filter(|row| !row.hidden);
        Ok(states
            .filter_map(|row| DeliveryState::from_name(&row.state))
            .collect())
    }

    /// Deletes one message on this device only. If it was not sent yet, it is
    /// not sent any more.
    pub(crate) fn delete_message(
        &self,
        key: &PublicKey,
        id: &Id,
        outgoing: bool,
    ) -> Result<(), CoreError> {
        let contact = key.as_bytes();
        let row = self.storage.message(contact, outgoing, id)?;
        let Some(row) = row.filter(|row| row.group_id.is_none() && !row.hidden) else {
            return Ok(());
        };
        self.storage.atomically(|| {
            if row.file {
                self.end_file(contact, outgoing, id)?;
            }
            if outgoing && !is_finished(&row) {
                self.give_up(&row)?;
            }
            self.storage.delete_message(&row)?;
            Ok::<_, CoreError>(())
        })?;
        self.tidy_files()
    }

    /// Stops sending one message.
    pub(crate) fn give_up(&self, row: &MessageRow) -> Result<(), CoreError> {
        let to =
            step(row, DeliveryState::Cancelled).unwrap_or(DeliveryState::FailedPermanent.name());
        Ok(self.storage.update_outgoing(row, to, None, row.attempts)?)
    }

    /// Deletes what is older than the person wants, on this device only. Unread
    /// messages and those on their way stay. Returns whether there was any.
    pub(crate) fn delete_old(&self) -> Result<bool, CoreError> {
        let days = self.keep_days()?;
        if days == 0 {
            return Ok(false);
        }
        let before = now_ms() - i64::from(days) * 24 * 60 * 60 * 1000;
        let old = self.storage.messages_before(before)?;
        if old.is_empty() {
            return Ok(false);
        }
        self.storage.atomically(|| {
            for row in &old {
                if let (true, Ok(id)) = (row.file, Id::try_from(row.message_id.as_slice())) {
                    if self.is_open(row)? {
                        continue;
                    }
                    self.end_file(&row.contact, row.outgoing, &id)?;
                }
                self.storage.delete_message(row)?;
            }
            Ok::<_, CoreError>(())
        })?;
        self.tidy_files()?;
        Ok(true)
    }

    /// Stops trying to send messages that are too old. Returns whether any were.
    pub(crate) fn expire(&self) -> Result<bool, CoreError> {
        let now = now_ms();
        self.storage.drop_carried(now, false)?;
        let mut changed = false;
        for row in self.storage.unfinished(None)? {
            if row.expires_at_ms <= now
                && let Some(state) = step(&row, DeliveryState::Expired)
            {
                self.storage
                    .update_outgoing(&row, state, None, row.attempts)?;
                self.offer_failed(&row)?;
                changed = true;
            }
        }
        Ok(self.delete_old()? || changed)
    }

    /// Everything that should go to a linked contact now. Messages already on
    /// their way are not repeated until the link is lost.
    pub(crate) fn outbox(&self, peer: &Peer) -> Result<Vec<Packet>, CoreError> {
        let contact = peer.key.as_bytes();
        if self.storage.contact(contact)?.is_none() {
            return Ok(Vec::new());
        }
        self.expire()?;
        let mut packets = self.storage.atomically(|| self.take_waiting(peer))?;
        packets.extend(self.seen_note(peer)?);
        Ok(packets)
    }

    fn take_waiting(&self, peer: &Peer) -> Result<Vec<Packet>, CoreError> {
        let contact = peer.key.as_bytes();
        let mut packets = Vec::new();
        for message_id in self.storage.pending_acks(contact)? {
            packets.push(self.acknowledge(peer, &message_id)?.1);
        }
        for row in self.storage.unfinished(Some(contact))? {
            let Some(state) = step(&row, DeliveryState::Transmitting) else {
                continue;
            };
            let bytes = self.sealed_envelope(peer, &row)?.1;
            self.storage
                .update_outgoing(&row, state, Some(&bytes), row.attempts)?;
            packets.push(Packet::Envelope(bytes));
        }
        Ok(packets)
    }

    fn sealed_envelope(&self, peer: &Peer, row: &MessageRow) -> Result<(Id, Vec<u8>), CoreError> {
        let id = Id::try_from(row.message_id.as_slice()).map_err(|_| E2eeError::Damaged)?;
        let bytes = match &row.envelope {
            // The same bytes again, so the recipient can spot a repeat.
            Some(bytes) => bytes.clone(),
            None => {
                // Only notes about files are hidden outside groups.
                let coded = row.group_id.is_some() || row.place || row.file || row.hidden;
                let content = if coded {
                    let place = message_place(&row.contact, true, &row.message_id);
                    let plain = self.unlocked()?.vault.open(&place, &row.sealed)?;
                    Content::decode(&plain).ok_or(E2eeError::Damaged)?
                } else {
                    let text = self.read_text(row)?;
                    match Alert::from_number(row.alert) {
                        Some(alert) => Content::Alert(alert, text),
                        None => Content::Text {
                            text,
                            reply_to: row
                                .reply_to
                                .as_deref()
                                .and_then(|id| id.try_into().ok()),
                        },
                    }
                };
                let times = (row.created_at_ms, row.expires_at_ms);
                // The outside says "text" for alerts and groups too.
                self.envelope(peer, Kind::Text, id, times, content)?
            }
        };
        Ok((id, bytes))
    }

    pub(crate) fn added_keys(&self) -> Result<Vec<PublicKey>, CoreError> {
        let contacts = self.storage.contacts()?;
        Ok(contacts
            .iter()
            .filter(|contact| contact.relationship == ADDED)
            .filter_map(|contact| PublicKey::from_bytes(&contact.public_key))
            .collect())
    }

    pub(crate) fn is_added(&self, key: &PublicKey) -> Result<bool, CoreError> {
        let contact = self.storage.contact(key.as_bytes())?;
        Ok(contact.is_some_and(|contact| contact.relationship == ADDED))
    }

    /// What a linked device may carry for us: everything for contacts who are
    /// not linked themselves. `offered` is what it was given before. Carriers
    /// learn who writes to whom, so only contacts are asked.
    pub(crate) fn offer(
        &self,
        carrier: &Peer,
        is_linked: impl Fn(&PublicKey) -> bool,
        offered: &mut HashSet<Id>,
    ) -> Result<Vec<Packet>, CoreError> {
        if !carrier.carries || !self.relay_wanted()? || !self.is_added(&carrier.key)? {
            return Ok(Vec::new());
        }
        self.expire()?;
        let given = self.storage.atomically(|| {
            let mut given = Vec::new();
            for contact in self.storage.contacts()? {
                if contact.relationship != ADDED {
                    continue;
                }
                let absent = Peer::absent(contact)?;
                if is_linked(&absent.key) {
                    continue;
                }
                for message_id in self.storage.pending_acks(absent.key.as_bytes())? {
                    if given.len() >= MAX_OFFERED {
                        return Ok(given);
                    }
                    given.push(self.acknowledge(&absent, &message_id)?);
                }
                for row in self.storage.unfinished(Some(absent.key.as_bytes()))? {
                    if given.len() >= MAX_OFFERED {
                        return Ok(given);
                    }
                    let seen = Id::try_from(row.message_id.as_slice())
                        .is_ok_and(|id| offered.contains(&id));
                    if seen || !is_waiting(&row) {
                        continue;
                    }
                    let (id, bytes) = self.sealed_envelope(&absent, &row)?;
                    self.storage
                        .update_outgoing(&row, &row.state, Some(&bytes), row.attempts)?;
                    given.push((id, Packet::Envelope(bytes)));
                }
            }
            Ok::<_, CoreError>(given)
        })?;
        Ok(given
            .into_iter()
            .map(|(id, packet)| {
                offered.insert(id);
                packet
            })
            .collect())
    }

    /// What we carry for a linked contact, except what it was given before.
    pub(crate) fn deliver_carried(
        &self,
        peer: &Peer,
        offered: &mut HashSet<Id>,
    ) -> Result<Vec<Packet>, CoreError> {
        let mut packets = Vec::new();
        if !self.relay_wanted()? || !self.is_added(&peer.key)? {
            return Ok(packets);
        }
        for (sender, message_id) in self.storage.carried_for(peer.key.as_bytes())? {
            if packets.len() >= MAX_OFFERED {
                break;
            }
            let id = Id::try_from(message_id.as_slice()).map_err(|_| E2eeError::Damaged)?;
            if offered.contains(&id) {
                continue;
            }
            // The person may have blocked the sender since.
            let wanted = match PublicKey::from_bytes(&sender) {
                Some(sender) => self.is_added(&sender)?,
                None => false,
            };
            if wanted && let Some(bytes) = self.storage.carried_envelope(&sender, &message_id)? {
                offered.insert(id);
                packets.push(Packet::Envelope(bytes));
            }
        }
        Ok(packets)
    }

    /// What we carry for people who are not linked, for another carrier that may
    /// meet them first. We keep our own copy.
    pub(crate) fn pass_on(
        &self,
        carrier: &Peer,
        is_linked: impl Fn(&PublicKey) -> bool,
        offered: &mut HashSet<Id>,
    ) -> Result<Vec<Packet>, CoreError> {
        let mut packets = Vec::new();
        if !carrier.carries || !self.relay_wanted()? || !self.is_added(&carrier.key)? {
            return Ok(packets);
        }
        for (sender, message_id) in self.storage.all_carried()? {
            if packets.len() >= MAX_OFFERED {
                break;
            }
            let id = Id::try_from(message_id.as_slice()).map_err(|_| E2eeError::Damaged)?;
            if offered.contains(&id) {
                continue;
            }
            let bytes = self.storage.carried_envelope(&sender, &message_id)?;
            let Some(Ok(envelope)) = bytes.as_deref().map(Envelope::decode) else {
                continue;
            };
            let body = envelope.body();
            let wanted = envelope.hop_limit() > 0
                && body.sender != carrier.key
                && body.recipient.is_some_and(|key| !is_linked(&key))
                && self.is_added(&body.sender)?;
            if wanted {
                offered.insert(id);
                packets.push(Packet::Envelope(envelope.encode()));
            }
        }
        Ok(packets)
    }

    /// Takes an envelope for a contact of ours, from a contact who wrote it or
    /// carried it here.
    fn carry(&self, peer: &Peer, envelope: &Envelope) -> Result<Received, CoreError> {
        let body = envelope.body();
        let id = body.message_id;
        let refuse = |reason| Ok(vec![Packet::Rejected(id, reason)].into());
        let (Some(recipient), Ok(forwarded)) = (body.recipient, envelope.forwarded()) else {
            return refuse(Reason::Refused);
        };
        if recipient == peer.key
            || body.sender == self.our_key()?
            || body.cipher_suite != CipherSuite::OneToOneV1
            || !self.relay_wanted()?
            || !self.is_added(&peer.key)?
            || !self.is_added(&body.sender)?
            || !self.is_added(&recipient)?
        {
            return refuse(Reason::Refused);
        }
        let sender = body.sender.as_bytes();
        if !self.storage.has_carried(sender, &id)? {
            let bytes = forwarded.encode();
            let full = |sender: Option<&[u8]>, (messages, size): (u32, u64)| {
                let (count, used) = self.storage.carried_load(sender)?;
                Ok::<_, CoreError>(count >= messages || used + bytes.len() as u64 > size)
            };
            if full(Some(sender), CARRY_FROM_ONE)? || full(None, CARRY_IN_ALL)? {
                return refuse(Reason::Busy);
            }
            let expires = i64::try_from(body.expires_at_ms).unwrap_or(i64::MAX);
            self.storage.carry(&CarriedRow {
                sender: sender.to_vec(),
                message_id: id.to_vec(),
                recipient: recipient.as_bytes().to_vec(),
                envelope: bytes,
                // The sender's clock may be wrong.
                expires_at_ms: expires.min(now_ms() + LIFETIME_MS),
            })?;
        }
        Ok(Received {
            replies: vec![Packet::Accepted(id)],
            arrival: None,
            pump: vec![recipient],
            carried: Some(id),
        })
    }

    /// A device confirmed something from `offer` or `deliver_carried`.
    pub(crate) fn carried_accepted(&self, peer: &Peer, id: &Id) -> Result<(), CoreError> {
        self.storage.handed_over(peer.key.as_bytes(), id)?;
        if self.storage.ack_carried(id)? {
            return Ok(());
        }
        if let Some(row) = self.storage.outgoing(id)?
            && row.contact != peer.key.as_bytes()
            && is_waiting(&row)
        {
            self.storage.update_outgoing(
                &row,
                DeliveryState::Relayed.name(),
                row.envelope.as_deref(),
                row.attempts,
            )?;
        }
        Ok(())
    }

    /// A device did not take something from `offer` or `deliver_carried`.
    pub(crate) fn carried_rejected(
        &self,
        peer: &Peer,
        id: &Id,
        reason: Reason,
    ) -> Result<(), CoreError> {
        if reason != Reason::Busy {
            self.storage.handed_over(peer.key.as_bytes(), id)?;
        }
        Ok(())
    }

    /// The link to a carrier ended, so receipts it did not confirm may be lost.
    pub(crate) fn offers_lost(&self, offered: &HashSet<Id>) -> Result<(), CoreError> {
        self.storage.atomically(|| {
            for id in offered {
                self.storage.acks_lost(None, Some(id))?;
            }
            Ok(())
        })
    }

    /// An encrypted receipt. It is sent again if the link is lost before the
    /// other device confirms it.
    fn acknowledge(&self, peer: &Peer, message_id: &[u8]) -> Result<(Id, Packet), CoreError> {
        let ack_id = random_id().map_err(|_| E2eeError::Randomness)?;
        let delivered = Id::try_from(message_id).map_err(|_| E2eeError::Damaged)?;
        let now = now_ms();
        self.storage.atomically(|| {
            self.storage
                .ack_sent(peer.key.as_bytes(), message_id, &ack_id)?;
            self.envelope(
                peer,
                Kind::DeliveryAck,
                ack_id,
                (now, now + LIFETIME_MS),
                Content::Delivered(delivered),
            )
            .map(|bytes| (ack_id, Packet::Envelope(bytes)))
        })
    }

    fn envelope(
        &self,
        peer: &Peer,
        kind: Kind,
        message_id: Id,
        (created, expires): (i64, i64),
        content: Content,
    ) -> Result<Vec<u8>, CoreError> {
        let payload = self.encrypt(peer, &content.encode())?;
        let identity = &self.unlocked()?.identity;
        let ours = identity.public_key();
        let body = Body {
            message_id,
            conversation_id: conversation_id(&ours, &peer.key),
            sender: ours,
            recipient: Some(peer.key),
            created_at_ms: created.unsigned_abs(),
            expires_at_ms: expires.unsigned_abs(),
            kind,
            max_hops: MAX_RELAYS,
            cipher_suite: CipherSuite::OneToOneV1,
            payload,
        };
        Envelope::seal(body, identity)
            .map(|envelope| envelope.encode())
            .map_err(|_| CoreError::TextTooLong)
    }

    fn save_ratchet(
        &self,
        contact: &[u8],
        session: &Ratchet,
        received: bool,
    ) -> Result<(), CoreError> {
        let session_id = session.id();
        let place = session_place(contact, &session_id);
        let sealed = self.unlocked()?.vault.seal(&place, &session.save()?)?;
        let row = SessionRow { session_id, sealed };
        Ok(self.storage.save_session(contact, &row, received)?)
    }

    fn ratchets(&self, contact: &[u8]) -> Result<Vec<Ratchet>, CoreError> {
        let vault = &self.unlocked()?.vault;
        self.storage
            .sessions(contact)?
            .iter()
            .map(|row| {
                let place = session_place(contact, &row.session_id);
                Ok(Ratchet::restore(&vault.open(&place, &row.sealed)?)?)
            })
            .collect()
    }

    fn encrypt(&self, peer: &Peer, plain: &[u8]) -> Result<Vec<u8>, CoreError> {
        let contact = peer.key.as_bytes();
        let mut session = match self.ratchets(contact)?.into_iter().next() {
            Some(session) => session,
            None => self
                .encryption_account()?
                .start_session(&Bundle::decode(&peer.bundle, &peer.key)?)?,
        };
        let ciphertext = session.encrypt(plain)?;
        self.save_ratchet(contact, &session, false)?;
        Ok(ciphertext)
    }

    /// Must run in the transaction that stores the result.
    fn decrypt(&self, peer: &Peer, ciphertext: &[u8]) -> Result<Content, CoreError> {
        let contact = peer.key.as_bytes();
        let mut opened = None;
        for mut session in self.ratchets(contact)? {
            if let Ok(plain) = session.decrypt(ciphertext) {
                opened = Some((session, plain));
                break;
            }
        }
        let (session, plain) = match opened {
            Some(opened) => opened,
            None => self
                .encryption_account()?
                .accept_session(&Bundle::decode(&peer.bundle, &peer.key)?, ciphertext)?,
        };
        self.save_ratchet(contact, &session, true)?;
        Content::decode(&plain).ok_or(CoreError::Encryption(E2eeError::Undecryptable))
    }

    /// Handles an envelope from a linked device and returns the replies.
    pub(crate) fn receive(&self, peer: &Peer, bytes: &[u8]) -> Result<Received, CoreError> {
        let Ok(envelope) = Envelope::decode(bytes) else {
            return Ok(Vec::new().into());
        };
        let body = envelope.body();
        let id = body.message_id;
        let refuse = |reason| Ok(vec![Packet::Rejected(id, reason)].into());
        if envelope.is_expired(now_ms().unsigned_abs()) {
            return refuse(Reason::Refused);
        }
        if body.recipient != Some(self.our_key()?) {
            return self.carry(peer, &envelope);
        }
        if body.cipher_suite != CipherSuite::OneToOneV1 {
            return refuse(Reason::Refused);
        }
        if body.sender != peer.key {
            return self.receive_carried(body);
        }
        match body.kind {
            Kind::Text => self.receive_text(peer, body),
            Kind::DeliveryAck => self.receive_ack(peer, body).map(Received::from),
            Kind::EmergencySos => refuse(Reason::Refused),
        }
    }

    /// An envelope from a contact that another device brought. The signature
    /// proves who wrote it. Strangers must connect themselves.
    fn receive_carried(&self, body: &Body) -> Result<Received, CoreError> {
        let id = body.message_id;
        let contact = self.storage.contact(body.sender.as_bytes())?;
        let Some(contact) = contact.filter(|contact| contact.relationship == ADDED) else {
            return Ok(vec![Packet::Rejected(id, Reason::Refused)].into());
        };
        let sender = Peer::absent(contact)?;
        let mut received = match body.kind {
            Kind::Text => self.receive_text(&sender, body)?,
            Kind::DeliveryAck => self.receive_ack(&sender, body)?.into(),
            Kind::EmergencySos => vec![Packet::Rejected(id, Reason::Refused)].into(),
        };
        // The receipt is for the sender, not for the device that brought this.
        let replies = received.replies.len();
        received
            .replies
            .retain(|packet| !matches!(packet, Packet::Envelope(_)));
        if received.replies.len() != replies {
            self.storage.set_ack_pending(sender.key.as_bytes(), &id)?;
            received.pump.push(sender.key);
        }
        Ok(received)
    }

    fn receive_text(&self, peer: &Peer, body: &Body) -> Result<Received, CoreError> {
        let contact = peer.key.as_bytes();
        let id = body.message_id;
        if self.storage.message(contact, false, &id)?.is_some() {
            // Our receipt was lost. Send it again, but don't store a second copy.
            self.storage.set_ack_pending(contact, &id)?;
            return Ok(vec![Packet::Accepted(id), self.acknowledge(peer, &id)?.1].into());
        }
        let known = self.storage.contact(contact)?;
        let full = match &known {
            None => self.storage.request_count()? >= MAX_REQUESTS,
            Some(row) if row.relationship == REQUEST => {
                self.storage.message_count(contact)? >= MAX_MESSAGES_PER_REQUEST
            }
            Some(_) => false,
        };
        if full {
            return Ok(vec![Packet::Rejected(id, Reason::Busy)].into());
        }
        let mut noted = false;
        let stored = self.storage.atomically(|| {
            if known.is_none() {
                self.insert_contact(peer, REQUEST)?;
            }
            let trusted = known.as_ref().is_some_and(|row| row.relationship == ADDED);
            noted = false;
            let mut draft = Draft::default();
            let mut pump = Vec::new();
            let mut group_news = None;
            // A later update of a live location: kept, but no notification and not unread.
            let mut quiet_update = false;
            let plain = match self.decrypt(peer, &body.payload)? {
                Content::Text { text, reply_to }
                    if !text.trim().is_empty() && text.chars().count() <= MAX_TEXT_CHARS =>
                {
                    draft.reply_to = reply_to;
                    text.into_bytes()
                }
                Content::Alert(alert, text) if text.chars().count() <= MAX_ALERT_CHARS => {
                    draft.alert = Some(alert);
                    text.into_bytes()
                }
                Content::Place(place) => {
                    draft.place = true;
                    quiet_update = place.live.is_some_and(|live| !live.first);
                    Content::Place(place).encode()
                }
                // Only contacts can offer files.
                Content::File(_) | Content::FileNote { .. } if !trusted => {
                    return Err(CoreError::Later);
                }
                Content::File(offer) => {
                    let Some(offer) = self.receive_file(contact, &id, None, offer)? else {
                        return Ok(None);
                    };
                    draft.file = Some(id);
                    Content::File(offer).encode()
                }
                Content::FileNote { file, note } => {
                    self.receive_note(contact, &file, note)?;
                    draft.note = true;
                    noted = true;
                    Content::FileNote { file, note }.encode()
                }
                content @ (Content::Group(_)
                | Content::GroupAnswer { .. }
                | Content::GroupText { .. }) => {
                    // Only contacts can write to groups or invite us.
                    if !trusted {
                        return Err(CoreError::Later);
                    }
                    (group_news, pump) = self.receive_group(&peer.key, &content)?;
                    // Files for someone who left are not needed any more.
                    noted = !matches!(content, Content::GroupText { .. });
                    draft.group = Some(match &content {
                        Content::Group(state) => (state.id, None),
                        Content::GroupAnswer { group, .. } => (*group, None),
                        Content::GroupText { group, message, .. } => (*group, Some(*message)),
                        _ => return Ok(None),
                    });
                    content.encode()
                }
                Content::GroupFile {
                    group,
                    message,
                    epoch,
                    file,
                } => {
                    if !trusted {
                        return Err(CoreError::Later);
                    }
                    group_news = Some(self.may_write(&peer.key, &group, epoch)?);
                    let file = self.receive_file(contact, &id, Some(&message), file)?;
                    let Some(file) = file else {
                        return Ok(None);
                    };
                    draft.file = Some(id);
                    draft.group = Some((group, Some(message)));
                    Content::GroupFile {
                        group,
                        message,
                        epoch,
                        file,
                    }
                    .encode()
                }
                _ => return Ok(None),
            };
            let now = now_ms();
            let recent = self.storage.last_alert(Some(contact))?;
            let quiet = recent.is_some_and(|at| (0..ALERT_QUIET_MS).contains(&(now - at)));
            let hidden = draft.is_hidden();
            let news = match draft.alert {
                _ if draft.group.is_some() => group_news,
                _ if draft.note || quiet_update => None,
                Some(_) if trusted && !quiet => Some(News::Alert),
                _ => Some(News::Message),
            };
            let chat = draft.group.as_ref().map_or(&contact[..], |(id, _)| id);
            let news = match news {
                Some(News::Message) if self.is_muted(chat)? => None,
                news => news,
            };
            let arrival = match news {
                Some(news) => Some(self.arrival(news, peer, &draft, &plain)?),
                None => None,
            };
            let place = message_place(contact, false, &id);
            self.storage.add_message(&MessageRow {
                contact: contact.to_vec(),
                outgoing: false,
                message_id: id.to_vec(),
                sealed: self.unlocked()?.vault.seal(&place, &plain)?,
                // Our own clock: the sender's may be wrong.
                created_at_ms: now,
                expires_at_ms: i64::try_from(body.expires_at_ms).unwrap_or(i64::MAX),
                state: DeliveryState::Delivered.name().into(),
                envelope: None,
                attempts: 0,
                unread: !hidden && !quiet_update,
                alert: draft.alert.map_or(0, |alert| alert as u32),
                sent_at_ms: i64::try_from(body.created_at_ms).unwrap_or(i64::MAX),
                group_id: draft.group.map(|(group, _)| group.to_vec()),
                group_message: draft
                    .group
                    .and_then(|(_, message)| message)
                    .map(|message| message.to_vec()),
                hidden,
                place: draft.place,
                file: draft.file.is_some(),
                reply_to: draft.reply_to.map(|id| id.to_vec()),
                seen_at_ms: None,
            })?;
            self.storage.set_ack_pending(contact, &id)?;
            Ok(Some((self.acknowledge(peer, &id)?.1, arrival, pump)))
        });
        if noted {
            self.tidy_files()?;
        }
        match stored {
            Ok(Some((receipt, arrival, pump))) => Ok(Received {
                replies: vec![Packet::Accepted(id), receipt],
                arrival,
                pump,
                carried: None,
            }),
            // Nothing was saved, so the same envelope can be opened later.
            Err(CoreError::Later) => Ok(vec![Packet::Rejected(id, Reason::Busy)].into()),
            Err(CoreError::NotAllowed) => Ok(vec![Packet::Rejected(id, Reason::Refused)].into()),
            Ok(None) => Ok(vec![Packet::Rejected(id, Reason::Refused)].into()),
            Err(CoreError::Encryption(E2eeError::Undecryptable)) => {
                Ok(vec![Packet::Rejected(id, Reason::Undecryptable)].into())
            }
            Err(error) => Err(error),
        }
    }

    /// What a notification about a new message may say, by the person's choice.
    fn arrival(&self, news: News, peer: &Peer, draft: &Draft, plain: &[u8]) -> Result<Arrival, CoreError> {
        let detail = self.notification_detail()?;
        let text = (detail == "all").then(|| {
            let words = if draft.place {
                "Shared a place".into()
            } else if draft.file.is_some() {
                "Sent a file".into()
            } else if draft.group.is_some() {
                match Content::decode(plain) {
                    Some(Content::GroupText { text, .. }) => text,
                    _ => "Wrote in a group".into(),
                }
            } else {
                String::from_utf8_lossy(plain).into_owned()
            };
            let words = hide_spoilers(&words);
            match words.trim() {
                "" if draft.alert.is_some() => "Emergency alert".into(),
                words => words.chars().take(NOTE_CHARS).collect(),
            }
        });
        Ok(Arrival {
            news,
            from: (detail != "none").then(|| peer.username.clone()),
            text,
        })
    }

    fn receive_ack(&self, peer: &Peer, body: &Body) -> Result<Vec<Packet>, CoreError> {
        let contact = peer.key.as_bytes();
        let id = body.message_id;
        if self.storage.contact(contact)?.is_none() {
            return Ok(vec![Packet::Rejected(id, Reason::Refused)]);
        }
        let result = self.storage.atomically(|| {
            match self.decrypt(peer, &body.payload)? {
                Content::Delivered(delivered) => {
                    if let Some(row) = self.storage.message(contact, true, &delivered)?
                        && let Some(state) = step(&row, DeliveryState::Delivered)
                    {
                        self.storage
                            .update_outgoing(&row, state, None, row.attempts)?;
                    }
                }
                Content::Seen { up_to, at_ms } => {
                    let at_ms = i64::try_from(at_ms).unwrap_or(i64::MAX);
                    self.storage.mark_seen(contact, &up_to, at_ms)?;
                }
                _ => {}
            }
            Ok::<_, CoreError>(())
        });
        match result {
            Ok(()) => Ok(vec![Packet::Accepted(id)]),
            Err(CoreError::Encryption(E2eeError::Undecryptable)) => {
                Ok(vec![Packet::Rejected(id, Reason::Undecryptable)])
            }
            Err(error) => Err(error),
        }
    }

    /// The linked device has stored or handled one of our envelopes.
    pub(crate) fn accepted(&self, peer: &Peer, id: &Id) -> Result<(), CoreError> {
        let contact = peer.key.as_bytes();
        let setting = SeenNote::setting(contact);
        if let Some(note) = self.storage.setting(&setting)?.as_deref().and_then(SeenNote::read)
            && note.sent_as == Some(*id)
        {
            // An empty setting means there is no note.
            return Ok(self.storage.set_setting(&setting, "")?);
        }
        if !self.storage.ack_accepted(contact, id)?
            && let Some(row) = self.storage.message(contact, true, id)?
            && let Some(state) = step(&row, DeliveryState::SentToPeer)
        {
            self.storage
                .update_outgoing(&row, state, row.envelope.as_deref(), row.attempts)?;
        }
        Ok(())
    }

    /// Returns whether the message should be sent again straight away.
    pub(crate) fn rejected(&self, peer: &Peer, id: &Id, reason: Reason) -> Result<bool, CoreError> {
        let contact = peer.key.as_bytes();
        self.storage.atomically(|| {
            let row = self.storage.message(contact, true, id)?;
            if reason == Reason::Undecryptable {
                self.storage.forget_sessions(contact)?;
            }
            // A refused receipt is sent again with the next keep-alive.
            self.storage.acks_lost(Some(contact), Some(id))?;
            let Some(row) = row else {
                return Ok(false);
            };
            let attempts = row.attempts + u32::from(reason != Reason::Busy);
            let give_up = reason == Reason::Refused || attempts >= MAX_ATTEMPTS;
            let to = if give_up {
                DeliveryState::FailedPermanent
            } else {
                DeliveryState::FailedRetryable
            };
            let Some(state) = step(&row, to) else {
                return Ok(false);
            };
            let envelope = match reason {
                Reason::Busy => row.envelope.as_deref(),
                _ => None,
            };
            self.storage
                .update_outgoing(&row, state, envelope, attempts)?;
            if give_up {
                self.offer_failed(&row)?;
            }
            Ok(reason == Reason::Undecryptable && !give_up)
        })
    }

    /// After a link is lost, or at start, nothing is on its way any more.
    /// `None` means every contact.
    pub(crate) fn link_lost(&self, key: Option<&PublicKey>) -> Result<(), CoreError> {
        let contact = key.map(|key| key.as_bytes().as_slice());
        self.storage.acks_lost(contact, None)?;
        for row in self.storage.unfinished(contact)? {
            // Another device still carries it.
            if row.state == DeliveryState::Relayed.name() {
                continue;
            }
            if let Some(state) = step(&row, DeliveryState::FailedRetryable) {
                self.storage
                    .update_outgoing(&row, state, row.envelope.as_deref(), row.attempts)?;
            }
        }
        Ok(())
    }
}

/// The same for both people, and the same every time.
fn conversation_id(one: &PublicKey, other: &PublicKey) -> Id {
    let (first, second) = if one <= other {
        (one, other)
    } else {
        (other, one)
    };
    let mut id = [0; 16];
    for (index, byte) in first.as_bytes().iter().chain(second.as_bytes()).enumerate() {
        id[index % 16] ^= byte;
    }
    id
}

#[cfg(test)]
mod tests {
    use finalhope_identity::{IdentityError, KeyProtector};
    use zeroize::Zeroizing;

    use super::*;

    struct Plain;

    impl KeyProtector for Plain {
        fn protect(&self, secret: &[u8]) -> Result<Vec<u8>, IdentityError> {
            Ok(secret.to_vec())
        }
        fn unprotect(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, IdentityError> {
            Ok(Zeroizing::new(sealed.to_vec()))
        }
    }

    fn device(name: &str) -> (tempfile::TempDir, Core, Peer) {
        let folder = tempfile::tempdir().unwrap();
        let mut core = Core::open(folder.path(), Box::new(Plain)).unwrap();
        core.create_profile(name).unwrap();
        let Packet::Hello {
            username,
            bundle,
            carries,
            ..
        } = core.hello().unwrap()
        else {
            unreachable!()
        };
        let key = core.our_key().unwrap();
        let peer = Peer {
            key,
            username,
            bundle,
            carries,
        };
        (folder, core, peer)
    }

    #[test]
    fn the_chosen_picture_travels_in_the_hello_and_shows_on_the_contact() {
        let (_a, alice, _) = device("alice");
        let (_b, bobby, _) = device("bobby");
        assert_eq!(bobby.picture().unwrap(), 0);
        assert!(matches!(bobby.set_picture(crate::PICTURES + 1), Err(CoreError::PictureUnknown)));
        bobby.set_picture(4).unwrap();
        let Packet::Hello { username, bundle, carries, picture, hides_seen } = bobby.hello().unwrap() else { unreachable!() };
        assert_eq!(picture, 4);
        let peer = alice.meet(bobby.our_key().unwrap(), &username, bundle.clone(), carries, picture, hides_seen).unwrap();
        alice.add_contact(&peer).unwrap();
        let shown = |core: &Core| core.conversations().unwrap().into_iter().find(|c| c.username == "bobby").unwrap().picture;
        assert_eq!(shown(&alice), 4);
        // A number from a newer version that this one does not have is shown as none.
        alice.meet(bobby.our_key().unwrap(), &username, bundle, carries, 99, false).unwrap();
        assert_eq!(shown(&alice), 0);
    }

    #[test]
    fn contact_info_counts_messages_and_last_seen_follows_both_privacy_choices() {
        let (_a, alice, _) = device("alice");
        let (_b, bobby, bobby_peer) = device("bobby");
        alice.add_contact(&bobby_peer).unwrap();
        alice.queue_text(&bobby_peer.key, "one", None).unwrap();
        alice.queue_text(&bobby_peer.key, "two", None).unwrap();
        let info = alice.contact_info(&bobby_peer.key).unwrap();
        assert_eq!((info.sent, info.received, info.files_sent, info.voice_sent), (2, 0, 0, 0));
        assert!(info.first_met_ms > 0);
        assert_eq!(info.last_seen_ms, None);
        assert!(!info.last_seen_hidden);
        alice.saw(bobby_peer.key.as_bytes()).unwrap();
        assert!(alice.contact_info(&bobby_peer.key).unwrap().last_seen_ms.is_some());

        // Bobby hides his: his hello says so, and Alice no longer sees it.
        bobby.set_shows_last_seen(false).unwrap();
        let Packet::Hello { username, bundle, carries, picture, hides_seen } = bobby.hello().unwrap() else { unreachable!() };
        assert!(hides_seen);
        alice.meet(bobby_peer.key, &username, bundle.clone(), carries, picture, hides_seen).unwrap();
        let info = alice.contact_info(&bobby_peer.key).unwrap();
        assert!(info.last_seen_hidden);
        assert_eq!(info.last_seen_ms, None);

        // He shows it again, but now Alice hides hers, so she doesn't see his either.
        alice.meet(bobby_peer.key, &username, bundle, carries, picture, false).unwrap();
        assert!(!alice.contact_info(&bobby_peer.key).unwrap().last_seen_hidden);
        alice.set_shows_last_seen(false).unwrap();
        assert!(alice.contact_info(&bobby_peer.key).unwrap().last_seen_hidden);
    }

    #[test]
    fn a_backup_restores_identity_and_messages_on_an_empty_device_only() {
        const WORDS: &str = "river lamp seven doors";
        let (_a, alice, _) = device("alice");
        let (_b, _bobby, bobby_peer) = device("bobby");
        alice.add_contact(&bobby_peer).unwrap();
        alice.queue_text(&bobby_peer.key, "kept in the backup", None).unwrap();
        let file = alice.export_backup(WORDS).unwrap();
        assert!(matches!(alice.export_backup("too short"), Err(CoreError::BackupPassphraseShort)));

        let empty = tempfile::tempdir().unwrap();
        let mut fresh = Core::open(empty.path(), Box::new(Plain)).unwrap();
        assert!(matches!(fresh.restore_backup(&file, "river lamp seven doorz"), Err(CoreError::BackupWrong)));
        let mut cut = file.clone();
        cut.truncate(file.len() - 1);
        assert!(fresh.restore_backup(&cut, WORDS).is_err());
        assert_eq!(*fresh.session(), Session::NeedsProfile, "refusals change nothing");
        assert!(std::fs::read_dir(empty.path()).unwrap().all(|entry| {
            let name = entry.unwrap().file_name();
            name != "identity.key" && !name.to_string_lossy().contains("backup")
        }));

        fresh.restore_backup(&file, WORDS).unwrap();
        assert_eq!(fresh.our_key().unwrap(), alice.our_key().unwrap());
        let Session::Ready { profile } = fresh.session() else { panic!("not ready") };
        assert_eq!(profile.username, "alice");
        let kept = fresh.messages(&bobby_peer.key, 10).unwrap();
        assert!(kept.iter().any(|message| message.text == "kept in the backup"));
        drop(fresh);
        let reopened = Core::open(empty.path(), Box::new(Plain)).unwrap();
        assert!(matches!(reopened.session(), Session::Ready { .. }), "it stays after a restart");

        let (_c, mut carol, _) = device("carol");
        let before = carol.our_key().unwrap();
        assert!(carol.restore_backup(&file, WORDS).is_err(), "never over an identity");
        assert_eq!(carol.our_key().unwrap(), before);
        assert_ne!(before, alice.our_key().unwrap());
    }

    #[test]
    fn a_notification_says_only_as_much_as_the_person_allows() {
        let mut said = Vec::new();
        for detail in ["none", "name", "all"] {
            let (_a, alice, alice_peer) = device("alice");
            let (_b, bobby, bobby_peer) = device("bobby");
            bobby.set_notification_detail(detail).unwrap();
            assert_eq!(bobby.notification_detail().unwrap(), detail);
            alice.add_contact(&bobby_peer).unwrap();
            alice.queue_text(&bobby_peer.key, "meet at five", None).unwrap();
            let sent = alice.outbox(&bobby_peer).unwrap();
            let [Packet::Envelope(text)] = sent.as_slice() else {
                panic!("expected one message");
            };
            let arrival = bobby.receive(&alice_peer, text).unwrap().arrival.unwrap();
            assert_eq!(arrival.news, News::Message);
            said.push((arrival.from, arrival.text));
        }
        assert_eq!(
            said,
            [
                (None, None),
                (Some("alice".into()), None),
                (Some("alice".into()), Some("meet at five".into())),
            ]
        );
        let (_c, carol, _) = device("carol");
        assert_eq!(carol.notification_detail().unwrap(), "none", "hidden unless chosen");
        assert!(carol.set_notification_detail("everything").is_err());
    }

    #[test]
    fn a_receipt_is_repeated_only_when_it_may_be_lost() {
        let (_a, alice, alice_peer) = device("alice");
        let (_b, bobby, bobby_peer) = device("bobby");
        alice.add_contact(&bobby_peer).unwrap();
        alice.queue_text(&bobby_peer.key, "hello", None).unwrap();
        let sent = alice.outbox(&bobby_peer).unwrap();
        let [Packet::Envelope(text)] = sent.as_slice() else {
            panic!("expected one message");
        };
        let received = bobby.receive(&alice_peer, text).unwrap();
        assert_eq!(received.arrival.map(|arrival| arrival.news), Some(News::Message));
        bobby.delete_messages(&alice_peer.key).unwrap();
        let repeat = bobby.receive(&alice_peer, text).unwrap();
        assert!(repeat.arrival.is_none());
        assert!(bobby.messages(&alice_peer.key, 1).unwrap().is_empty());
        let replies = received.replies;
        let [Packet::Accepted(_), Packet::Envelope(receipt)] = replies.as_slice() else {
            panic!("expected a confirmation and a receipt");
        };
        let waiting = || bobby.outbox(&alice_peer).unwrap().len();
        assert_eq!(waiting(), 0, "it is on its way");

        bobby.link_lost(Some(&alice_peer.key)).unwrap();
        assert_eq!(waiting(), 1, "the link was lost");
        assert_eq!(waiting(), 0);

        // The repeated receipt has a new number, so refuse that one.
        let id = Envelope::decode(receipt).unwrap().body().message_id;
        bobby.rejected(&alice_peer, &id, Reason::Busy).unwrap();
        assert_eq!(waiting(), 0, "an old receipt no longer matters");

        bobby.link_lost(None).unwrap();
        let again = bobby.outbox(&alice_peer).unwrap();
        let [Packet::Envelope(receipt)] = again.as_slice() else {
            panic!("expected a receipt");
        };
        let replies = alice.receive(&bobby_peer, receipt).unwrap().replies;
        let [Packet::Accepted(id)] = replies.as_slice() else {
            panic!("expected a confirmation");
        };
        assert_eq!(
            alice.messages(&bobby_peer.key, 1).unwrap()[0].state,
            "delivered"
        );
        bobby.accepted(&alice_peer, id).unwrap();
        bobby.link_lost(None).unwrap();
        assert_eq!(waiting(), 0, "confirmed for good");
    }
    /// Only the owner's word counts, and only if it is newer.
    #[test]
    fn old_messages_are_deleted_only_when_wanted_and_finished() {
        let (_a, alice, _) = device("alice");
        let (_b, _, bobby) = device("bobby");
        alice.add_contact(&bobby).unwrap();
        let day = 24 * 60 * 60 * 1000;
        for (text, age) in [("old", 10 * day), ("new", day), ("waits", 6 * day)] {
            alice
                .queue(
                    bobby.key.as_bytes(),
                    text.as_bytes(),
                    &Draft::default(),
                    now_ms() - age,
                )
                .unwrap();
        }
        let texts = || -> Vec<String> {
            let messages = alice.messages(&bobby.key, 10).unwrap();
            messages.into_iter().map(|message| message.text).collect()
        };
        assert!(
            alice.expire().unwrap(),
            "one could not be delivered in time"
        );
        assert_eq!(texts(), ["old", "new", "waits"]);
        assert!(alice.set_keep_days(1).is_err());
        alice.set_keep_days(7).unwrap();
        assert_eq!(texts(), ["new", "waits"]);
        assert_eq!(alice.outbox(&bobby).unwrap().len(), 2);
        assert_eq!(alice.keep_days().unwrap(), 7);
    }

    #[test]
    fn a_member_cannot_change_a_group_and_old_states_are_ignored() {
        use finalhope_protocol::packet::{Group, Member};

        let (_a, alice, alice_peer) = device("alice");
        let (_b, bobby, bobby_peer) = device("bobby");
        let (_c, carol, carol_peer) = device("carol");
        for (core, peers) in [
            (&alice, [&bobby_peer, &carol_peer]),
            (&bobby, [&alice_peer, &carol_peer]),
            (&carol, [&alice_peer, &bobby_peer]),
        ] {
            for peer in peers {
                core.add_contact(peer).unwrap();
            }
        }
        // Sends everything that waits, and returns the last answer.
        let send = |from: &Core, from_peer: &Peer, to: &Core, to_peer: &Peer| {
            let mut answer = None;
            for packet in from.outbox(to_peer).unwrap() {
                let Packet::Envelope(bytes) = packet else {
                    unreachable!()
                };
                answer = to
                    .receive(from_peer, &bytes)
                    .unwrap()
                    .replies
                    .into_iter()
                    .next();
            }
            answer.unwrap()
        };
        let (id, _) = alice
            .create_group("Street", &[bobby_peer.key, carol_peer.key])
            .unwrap();
        send(&alice, &alice_peer, &bobby, &bobby_peer);
        bobby.answer_group(&id, true).unwrap();
        send(&bobby, &bobby_peer, &alice, &alice_peer);
        send(&alice, &alice_peer, &bobby, &bobby_peer);
        let seen = || bobby.groups().unwrap().remove(0);
        assert_eq!(
            (seen().status.as_str(), seen().members.len()),
            ("member", 3)
        );

        let member = |peer: &Peer| Member {
            key: peer.key,
            username: peer.username.clone(),
            joined: true,
            since: 1,
        };
        let state = |epoch, owner: &Peer| {
            Content::Group(Group {
                id,
                epoch,
                name: "Stolen".into(),
                members: vec![member(owner), member(&bobby_peer)],
            })
        };
        let draft = Draft {
            group: Some((id, None)),
            ..Draft::default()
        };
        let to_bobby = bobby_peer.key.as_bytes();
        // Carol, a real member, says that the group is hers.
        carol
            .queue(to_bobby, &state(99, &carol_peer).encode(), &draft, now_ms())
            .unwrap();
        let answer = send(&carol, &carol_peer, &bobby, &bobby_peer);
        assert!(matches!(answer, Packet::Rejected(_, Reason::Refused)));
        // The owner's own state, but an old one.
        alice
            .queue(to_bobby, &state(1, &alice_peer).encode(), &draft, now_ms())
            .unwrap();
        let answer = send(&alice, &alice_peer, &bobby, &bobby_peer);
        assert!(matches!(answer, Packet::Accepted(_)));
        assert_eq!((seen().name.as_str(), seen().members.len()), ("Street", 3));
        // Carol answers for nobody but herself, and has not joined.
        let text = Content::GroupText {
            group: id,
            message: [1; 16],
            epoch: 1,
            text: "hi".into(),
        };
        let draft = Draft {
            group: Some((id, Some([1; 16]))),
            ..Draft::default()
        };
        carol
            .queue(to_bobby, &text.encode(), &draft, now_ms())
            .unwrap();
        let answer = send(&carol, &carol_peer, &bobby, &bobby_peer);
        assert!(matches!(answer, Packet::Rejected(_, Reason::Refused)));
        assert!(bobby.group_messages(&id, 1).unwrap().is_empty());
    }
}

#[cfg(test)]
mod spoiler_tests {
    use super::hide_spoilers;

    #[test]
    fn hidden_words_never_reach_a_notification() {
        assert_eq!(hide_spoilers("the code is ||4821|| ok"), "the code is [hidden] ok");
        assert_eq!(hide_spoilers("||a|| and ||b||"), "[hidden] and [hidden]");
        assert_eq!(hide_spoilers("no marks"), "no marks");
        assert_eq!(hide_spoilers("one || only"), "one || only");
        assert_eq!(hide_spoilers("empty |||| pair"), "empty |||| pair");
    }
}
