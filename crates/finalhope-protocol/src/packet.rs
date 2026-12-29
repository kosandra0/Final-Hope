//! What two linked devices say to each other inside a secure channel, and what
//! an encrypted envelope contains once opened.

use prost::Message;

use finalhope_identity::PublicKey;

use crate::Id;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Packet {
    /// First packet on every link: the sender's name and encryption keys.
    Hello {
        username: String,
        bundle: Vec<u8>,
        /// It carries messages for its contacts.
        carries: bool,
        /// The animated picture the person chose, by number; 0 is none. Versions
        /// before 1.4.0 do not send it and read it as 0.
        picture: u32,
        /// They keep their last-seen time private (1.5.0). Then they don't see others' either.
        hides_seen: bool,
    },
    Envelope(Vec<u8>),
    /// The envelope was stored or handled by the device at the other end.
    Accepted(Id),
    /// The device at the other end could not use the envelope.
    Rejected(Id, Reason),
    Ping,
    /// Asks for pieces of a file that the other device offered.
    FileWant {
        file: Id,
        first: u64,
        count: u32,
    },
    /// Encrypted with the file's own key. `data` can be a part of the piece, which
    /// begins at `offset`.
    FilePiece {
        file: Id,
        index: u64,
        offset: u32,
        data: Vec<u8>,
    },
    /// The file is no longer offered.
    FileGone(Id),
    /// The person is writing a message to us now, or stopped.
    Typing(bool),
    /// The same in a group that both are in.
    GroupTyping(Id, bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Start a new session and send it again.
    Undecryptable = 1,
    /// Sending it again will not help.
    Refused = 2,
    /// Try again later.
    Busy = 3,
}

#[derive(Clone, PartialEq, Message)]
struct WireHello {
    #[prost(string, tag = "1")]
    username: String,
    #[prost(bytes = "vec", tag = "2")]
    bundle: Vec<u8>,
    #[prost(bool, tag = "3")]
    carries: bool,
    #[prost(uint32, tag = "4")]
    picture: u32,
    #[prost(bool, tag = "5")]
    hides_seen: bool,
}

#[derive(Clone, PartialEq, Message)]
struct WireRejected {
    #[prost(bytes = "vec", tag = "1")]
    message_id: Vec<u8>,
    #[prost(uint32, tag = "2")]
    reason: u32,
}

#[derive(Clone, PartialEq, Message)]
struct WirePing {}

#[derive(Clone, PartialEq, Message)]
struct WireFileWant {
    #[prost(bytes = "vec", tag = "1")]
    file: Vec<u8>,
    #[prost(uint64, tag = "2")]
    first: u64,
    #[prost(uint32, tag = "3")]
    count: u32,
}

#[derive(Clone, PartialEq, Message)]
struct WireFilePiece {
    #[prost(bytes = "vec", tag = "1")]
    file: Vec<u8>,
    #[prost(uint64, tag = "2")]
    index: u64,
    #[prost(bytes = "vec", tag = "3")]
    data: Vec<u8>,
    #[prost(uint32, tag = "4")]
    offset: u32,
}

#[derive(Clone, PartialEq, Message)]
struct WireGroupTyping {
    #[prost(bytes = "vec", tag = "1")]
    group: Vec<u8>,
    #[prost(bool, tag = "2")]
    now: bool,
}

#[derive(Clone, PartialEq, prost::Oneof)]
enum WireKind {
    #[prost(message, tag = "1")]
    Hello(WireHello),
    #[prost(bytes = "vec", tag = "2")]
    Envelope(Vec<u8>),
    #[prost(bytes = "vec", tag = "3")]
    Accepted(Vec<u8>),
    #[prost(message, tag = "4")]
    Rejected(WireRejected),
    #[prost(message, tag = "5")]
    Ping(WirePing),
    #[prost(message, tag = "6")]
    FileWant(WireFileWant),
    #[prost(message, tag = "7")]
    FilePiece(WireFilePiece),
    #[prost(bytes = "vec", tag = "8")]
    FileGone(Vec<u8>),
    #[prost(bool, tag = "9")]
    Typing(bool),
    #[prost(message, tag = "10")]
    GroupTyping(WireGroupTyping),
}

#[derive(Clone, PartialEq, Message)]
struct WirePacket {
    #[prost(oneof = "WireKind", tags = "1, 2, 3, 4, 5, 6, 7, 8, 9, 10")]
    kind: Option<WireKind>,
}

impl Packet {
    pub fn encode(self) -> Vec<u8> {
        let kind = match self {
            Self::Hello {
                username,
                bundle,
                carries,
                picture,
                hides_seen,
            } => WireKind::Hello(WireHello {
                username,
                bundle,
                carries,
                picture,
                hides_seen,
            }),
            Self::Envelope(bytes) => WireKind::Envelope(bytes),
            Self::Accepted(id) => WireKind::Accepted(id.to_vec()),
            Self::Rejected(id, reason) => WireKind::Rejected(WireRejected {
                message_id: id.to_vec(),
                reason: reason as u32,
            }),
            Self::Ping => WireKind::Ping(WirePing {}),
            Self::FileWant { file, first, count } => WireKind::FileWant(WireFileWant {
                file: file.to_vec(),
                first,
                count,
            }),
            Self::FilePiece {
                file,
                index,
                offset,
                data,
            } => WireKind::FilePiece(WireFilePiece {
                file: file.to_vec(),
                index,
                offset,
                data,
            }),
            Self::FileGone(id) => WireKind::FileGone(id.to_vec()),
            Self::Typing(now) => WireKind::Typing(now),
            Self::GroupTyping(group, now) => WireKind::GroupTyping(WireGroupTyping {
                group: group.to_vec(),
                now,
            }),
        };
        WirePacket { kind: Some(kind) }.encode_to_vec()
    }

    /// `None` means the packet is malformed or from a newer version.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        Some(match WirePacket::decode(bytes).ok()?.kind? {
            WireKind::Hello(hello) => Self::Hello {
                username: hello.username,
                bundle: hello.bundle,
                carries: hello.carries,
                picture: hello.picture,
                hides_seen: hello.hides_seen,
            },
            WireKind::Envelope(bytes) => Self::Envelope(bytes),
            WireKind::Accepted(id) => Self::Accepted(id.try_into().ok()?),
            WireKind::Rejected(rejected) => Self::Rejected(
                rejected.message_id.try_into().ok()?,
                match rejected.reason {
                    1 => Reason::Undecryptable,
                    2 => Reason::Refused,
                    3 => Reason::Busy,
                    _ => return None,
                },
            ),
            WireKind::Ping(_) => Self::Ping,
            WireKind::FileWant(want) => Self::FileWant {
                file: want.file.try_into().ok()?,
                first: want.first,
                count: want.count,
            },
            WireKind::FilePiece(piece) => Self::FilePiece {
                file: piece.file.try_into().ok()?,
                index: piece.index,
                offset: piece.offset,
                data: piece.data,
            },
            WireKind::FileGone(id) => Self::FileGone(id.try_into().ok()?),
            WireKind::Typing(now) => Self::Typing(now),
            WireKind::GroupTyping(wire) => Self::GroupTyping(wire.group.try_into().ok()?, wire.now),
        })
    }
}

/// The content of a decrypted envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    Text {
        text: String,
        /// The ID of the message this answers. Versions without replies show only the text.
        reply_to: Option<Id>,
    },
    /// The message with this ID is stored on the recipient's device.
    Delivered(Id),
    /// The recipient saw the messages up to and including this one, at this time by its clock.
    /// Travels as a receipt, so versions without it take it for one more `Delivered`.
    Seen { up_to: Id, at_ms: u64 },
    /// The text may be empty.
    Alert(Alert, String),
    /// From the owner of a group: who is in it now. Also an invitation.
    Group(Group),
    /// To the owner of a group: joins it, or declines or leaves.
    GroupAnswer {
        group: Id,
        /// Which invitation this answers.
        since: u64,
        joined: bool,
    },
    GroupText {
        group: Id,
        /// The same in every copy of this message.
        message: Id,
        /// The newest state of the group that the sender knows.
        epoch: u64,
        text: String,
    },
    Place(Place),
    /// Offers a file. The message's ID is also the ID of the file.
    File(File),
    /// Offers a file to everyone in a group. Each copy of this message has its
    /// own ID, but the pieces are sealed for the shared one.
    GroupFile {
        group: Id,
        message: Id,
        epoch: u64,
        file: File,
    },
    /// What became of a file that was offered before.
    FileNote {
        file: Id,
        note: FileNote,
    },
}

#[derive(Clone, PartialEq, Eq)]
pub struct File {
    /// Only a claim: never use it as a path without cleaning it.
    pub name: String,
    pub size: u64,
    /// SHA-256 of the whole file.
    pub hash: [u8; 32],
    /// Opens the pieces.
    pub key: [u8; 32],
}

/// The key must not end up in any output.
impl std::fmt::Debug for File {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("File")
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileNote {
    /// From the receiver: all of it arrived and was checked.
    Received = 1,
    /// From the receiver.
    Declined = 2,
    /// From the sender.
    Cancelled = 3,
}

/// Where its sender says they were, once. It never means "here now".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// WGS 84, in ten-millionths of a degree.
    pub latitude_e7: i32,
    pub longitude_e7: i32,
    /// Radius in metres, or `None` if it was typed in.
    pub accuracy_m: Option<u32>,
    pub taken_at_ms: u64,
    /// Part of a live location: the same `session` in every update, shown until `until_ms` (sender's
    /// clock). An update with `until_ms` at or before its `taken_at_ms` ends the session. Versions
    /// without live locations skip these fields and show each update as a place.
    pub live: Option<Live>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Live {
    pub session: Id,
    pub until_ms: u64,
    /// The first update of the session: only it notifies and counts as unread.
    pub first: bool,
}

impl Place {
    const MAX_ACCURACY_M: u32 = 100_000;

    pub fn is_valid(&self) -> bool {
        self.latitude_e7.unsigned_abs() <= 900_000_000
            && self.longitude_e7.unsigned_abs() <= 1_800_000_000
            && self
                .accuracy_m
                .is_none_or(|metres| (1..=Self::MAX_ACCURACY_M).contains(&metres))
            && i64::try_from(self.taken_at_ms).is_ok()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub id: Id,
    /// Grows with every change, so that an old state can't replace a newer one.
    pub epoch: u64,
    pub name: String,
    /// Empty when the group is closed, or the receiver is no longer in it.
    pub members: Vec<Member>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub key: PublicKey,
    pub username: String,
    /// They accepted the invitation.
    pub joined: bool,
    /// The epoch in which they were invited.
    pub since: u64,
}

/// What an emergency alert says. It is only a claim by its sender.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alert {
    Help = 1,
    Medical = 2,
    Safe = 3,
    Supplies = 4,
    Danger = 5,
}

impl Alert {
    pub const ALL: [Self; 5] = [
        Self::Help,
        Self::Medical,
        Self::Safe,
        Self::Supplies,
        Self::Danger,
    ];

    pub fn from_number(number: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|alert| *alert as u32 == number)
    }

    /// The name used by the interface.
    pub fn name(self) -> &'static str {
        match self {
            Self::Help => "help",
            Self::Medical => "medical",
            Self::Safe => "safe",
            Self::Supplies => "supplies",
            Self::Danger => "danger",
        }
    }
}

#[derive(Clone, PartialEq, Message)]
struct WireAlert {
    #[prost(uint32, tag = "1")]
    alert: u32,
    #[prost(string, tag = "2")]
    text: String,
}

#[derive(Clone, PartialEq, Message)]
struct WireMember {
    #[prost(bytes = "vec", tag = "1")]
    key: Vec<u8>,
    #[prost(string, tag = "2")]
    username: String,
    #[prost(bool, tag = "3")]
    joined: bool,
    #[prost(uint64, tag = "4")]
    since: u64,
}

#[derive(Clone, PartialEq, Message)]
struct WireGroup {
    #[prost(bytes = "vec", tag = "1")]
    group: Vec<u8>,
    #[prost(uint64, tag = "2")]
    epoch: u64,
    #[prost(string, tag = "3")]
    name: String,
    #[prost(message, repeated, tag = "4")]
    members: Vec<WireMember>,
}

#[derive(Clone, PartialEq, Message)]
struct WireGroupAnswer {
    #[prost(bytes = "vec", tag = "1")]
    group: Vec<u8>,
    #[prost(uint64, tag = "2")]
    since: u64,
    #[prost(bool, tag = "3")]
    joined: bool,
}

#[derive(Clone, PartialEq, Message)]
struct WireGroupText {
    #[prost(bytes = "vec", tag = "1")]
    group: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    message: Vec<u8>,
    #[prost(uint64, tag = "3")]
    epoch: u64,
    #[prost(string, tag = "4")]
    text: String,
}

#[derive(Clone, PartialEq, Message)]
struct WirePlace {
    #[prost(sint32, tag = "1")]
    latitude_e7: i32,
    #[prost(sint32, tag = "2")]
    longitude_e7: i32,
    #[prost(uint32, tag = "3")]
    accuracy_m: u32,
    #[prost(uint64, tag = "4")]
    taken_at_ms: u64,
    #[prost(bytes = "vec", optional, tag = "5")]
    live_session: Option<Vec<u8>>,
    #[prost(uint64, optional, tag = "6")]
    live_until_ms: Option<u64>,
    #[prost(bool, optional, tag = "7")]
    live_first: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
struct WireFile {
    #[prost(string, tag = "1")]
    name: String,
    #[prost(uint64, tag = "2")]
    size: u64,
    #[prost(bytes = "vec", tag = "3")]
    hash: Vec<u8>,
    #[prost(bytes = "vec", tag = "4")]
    key: Vec<u8>,
}

impl From<File> for WireFile {
    fn from(file: File) -> Self {
        Self {
            name: file.name,
            size: file.size,
            hash: file.hash.to_vec(),
            key: file.key.to_vec(),
        }
    }
}

impl WireFile {
    fn read(self) -> Option<File> {
        Some(File {
            name: self.name,
            size: self.size,
            hash: self.hash.try_into().ok()?,
            key: self.key.try_into().ok()?,
        })
    }
}

#[derive(Clone, PartialEq, Message)]
struct WireGroupFile {
    #[prost(bytes = "vec", tag = "1")]
    group: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    message: Vec<u8>,
    #[prost(uint64, tag = "3")]
    epoch: u64,
    #[prost(message, optional, tag = "4")]
    file: Option<WireFile>,
}

#[derive(Clone, PartialEq, Message)]
struct WireFileNote {
    #[prost(bytes = "vec", tag = "1")]
    file: Vec<u8>,
    #[prost(uint32, tag = "2")]
    note: u32,
}

#[derive(Clone, PartialEq, prost::Oneof)]
enum WireContentKind {
    #[prost(string, tag = "1")]
    Text(String),
    #[prost(bytes = "vec", tag = "2")]
    Delivered(Vec<u8>),
    #[prost(message, tag = "3")]
    Alert(WireAlert),
    #[prost(message, tag = "4")]
    Group(WireGroup),
    #[prost(message, tag = "5")]
    GroupAnswer(WireGroupAnswer),
    #[prost(message, tag = "6")]
    GroupText(WireGroupText),
    #[prost(message, tag = "7")]
    Place(WirePlace),
    #[prost(message, tag = "8")]
    File(WireFile),
    #[prost(message, tag = "9")]
    FileNote(WireFileNote),
    #[prost(message, tag = "10")]
    GroupFile(WireGroupFile),
}

#[derive(Clone, PartialEq, Message)]
struct WireContent {
    #[prost(oneof = "WireContentKind", tags = "1, 2, 3, 4, 5, 6, 7, 8, 9, 10")]
    kind: Option<WireContentKind>,
    /// Outside the kinds, so that older versions skip it. Tags from 100 up are for such additions.
    #[prost(bytes = "vec", optional, tag = "100")]
    reply_to: Option<Vec<u8>>,
    #[prost(uint64, optional, tag = "101")]
    seen_at_ms: Option<u64>,
}

impl Content {
    pub fn encode(self) -> Vec<u8> {
        let (mut reply, mut seen) = (None, None);
        let kind = match self {
            Self::Seen { up_to, at_ms } => {
                seen = Some(at_ms);
                WireContentKind::Delivered(up_to.to_vec())
            }
            Self::Text { text, reply_to } => {
                reply = reply_to.map(|id| id.to_vec());
                WireContentKind::Text(text)
            }
            Self::Delivered(id) => WireContentKind::Delivered(id.to_vec()),
            Self::Alert(alert, text) => WireContentKind::Alert(WireAlert {
                alert: alert as u32,
                text,
            }),
            Self::Place(place) => WireContentKind::Place(WirePlace {
                latitude_e7: place.latitude_e7,
                longitude_e7: place.longitude_e7,
                accuracy_m: place.accuracy_m.unwrap_or(0),
                taken_at_ms: place.taken_at_ms,
                live_session: place.live.map(|live| live.session.to_vec()),
                live_until_ms: place.live.map(|live| live.until_ms),
                live_first: place.live.map(|live| live.first),
            }),
            Self::File(file) => WireContentKind::File(file.into()),
            Self::GroupFile {
                group,
                message,
                epoch,
                file,
            } => WireContentKind::GroupFile(WireGroupFile {
                group: group.to_vec(),
                message: message.to_vec(),
                epoch,
                file: Some(file.into()),
            }),
            Self::FileNote { file, note } => WireContentKind::FileNote(WireFileNote {
                file: file.to_vec(),
                note: note as u32,
            }),
            Self::Group(group) => WireContentKind::Group(WireGroup {
                group: group.id.to_vec(),
                epoch: group.epoch,
                name: group.name,
                members: group
                    .members
                    .into_iter()
                    .map(|member| WireMember {
                        key: member.key.as_bytes().to_vec(),
                        username: member.username,
                        joined: member.joined,
                        since: member.since,
                    })
                    .collect(),
            }),
            Self::GroupAnswer {
                group,
                since,
                joined,
            } => WireContentKind::GroupAnswer(WireGroupAnswer {
                group: group.to_vec(),
                since,
                joined,
            }),
            Self::GroupText {
                group,
                message,
                epoch,
                text,
            } => WireContentKind::GroupText(WireGroupText {
                group: group.to_vec(),
                message: message.to_vec(),
                epoch,
                text,
            }),
        };
        WireContent {
            kind: Some(kind),
            reply_to: reply,
            seen_at_ms: seen,
        }
        .encode_to_vec()
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let wire = WireContent::decode(bytes).ok()?;
        Some(match wire.kind? {
            WireContentKind::Text(text) => Self::Text {
                text,
                // A damaged reference only loses the quote, not the message.
                reply_to: wire.reply_to.and_then(|id| id.try_into().ok()),
            },
            WireContentKind::Delivered(id) => match wire.seen_at_ms {
                Some(at_ms) => Self::Seen {
                    up_to: id.try_into().ok()?,
                    at_ms,
                },
                None => Self::Delivered(id.try_into().ok()?),
            },
            WireContentKind::Alert(wire) => Self::Alert(Alert::from_number(wire.alert)?, wire.text),
            WireContentKind::Place(wire) => {
                let place = Place {
                    latitude_e7: wire.latitude_e7,
                    longitude_e7: wire.longitude_e7,
                    accuracy_m: (wire.accuracy_m > 0).then_some(wire.accuracy_m),
                    taken_at_ms: wire.taken_at_ms,
                    // A damaged live part leaves an ordinary place.
                    live: match (wire.live_session.map(<Id>::try_from), wire.live_until_ms) {
                        (Some(Ok(session)), Some(until_ms)) => Some(Live {
                            session,
                            until_ms,
                            first: wire.live_first.unwrap_or(false),
                        }),
                        _ => None,
                    },
                };
                return place.is_valid().then_some(Self::Place(place));
            }
            WireContentKind::File(wire) => Self::File(wire.read()?),
            WireContentKind::GroupFile(wire) => Self::GroupFile {
                group: wire.group.try_into().ok()?,
                message: wire.message.try_into().ok()?,
                epoch: wire.epoch,
                file: wire.file?.read()?,
            },
            WireContentKind::FileNote(wire) => Self::FileNote {
                file: wire.file.try_into().ok()?,
                note: match wire.note {
                    1 => FileNote::Received,
                    2 => FileNote::Declined,
                    3 => FileNote::Cancelled,
                    _ => return None,
                },
            },
            WireContentKind::Group(wire) => Self::Group(Group {
                id: wire.group.try_into().ok()?,
                epoch: wire.epoch,
                name: wire.name,
                members: wire
                    .members
                    .into_iter()
                    .map(|member| {
                        Some(Member {
                            key: PublicKey::from_bytes(&member.key)?,
                            username: member.username,
                            joined: member.joined,
                            since: member.since,
                        })
                    })
                    .collect::<Option<_>>()?,
            }),
            WireContentKind::GroupAnswer(wire) => Self::GroupAnswer {
                group: wire.group.try_into().ok()?,
                since: wire.since,
                joined: wire.joined,
            },
            WireContentKind::GroupText(wire) => Self::GroupText {
                group: wire.group.try_into().ok()?,
                message: wire.message.try_into().ok()?,
                epoch: wire.epoch,
                text: wire.text,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hello_from_before_pictures_has_none() {
        #[derive(Clone, PartialEq, Message)]
        struct OldHello {
            #[prost(string, tag = "1")]
            username: String,
            #[prost(bytes = "vec", tag = "2")]
            bundle: Vec<u8>,
            #[prost(bool, tag = "3")]
            carries: bool,
        }
        let old = OldHello { username: "pibu".into(), bundle: vec![1], carries: false };
        let bytes = WirePacket { kind: Some(WireKind::Hello(WireHello::decode(old.encode_to_vec().as_slice()).unwrap())) }.encode_to_vec();
        let Some(Packet::Hello { picture, hides_seen, .. }) = Packet::decode(&bytes) else { panic!() };
        assert_eq!(picture, 0);
        assert!(!hides_seen);
    }

    #[test]
    fn packets_and_content_round_trip() {
        for packet in [
            Packet::Hello {
                username: "pibu".into(),
                bundle: vec![1, 2],
                carries: true,
                picture: 7,
                hides_seen: true,
            },
            Packet::Envelope(vec![3; 100]),
            Packet::Accepted([4; 16]),
            Packet::Rejected([5; 16], Reason::Undecryptable),
            Packet::Rejected([5; 16], Reason::Refused),
            Packet::Rejected([5; 16], Reason::Busy),
            Packet::Ping,
            Packet::FileWant {
                file: [6; 16],
                first: 7,
                count: 8,
            },
            Packet::FilePiece {
                file: [6; 16],
                index: u64::MAX,
                offset: 2048,
                data: vec![9; 100],
            },
            Packet::FileGone([6; 16]),
            Packet::Typing(true),
            Packet::Typing(false),
            Packet::GroupTyping([7; 16], true),
        ] {
            assert_eq!(Packet::decode(&packet.clone().encode()), Some(packet));
        }
        let alerts = Alert::ALL.map(|alert| Content::Alert(alert, "here".into()));
        let key = finalhope_identity::Identity::generate()
            .unwrap()
            .public_key();
        let place = |latitude_e7, longitude_e7, accuracy_m| Place {
            latitude_e7,
            longitude_e7,
            accuracy_m,
            taken_at_ms: 1,
            live: None,
        };
        for wrong in [
            place(900_000_001, 0, None),
            place(0, -1_800_000_001, None),
            place(i32::MIN, i32::MIN, None),
            place(0, 0, Some(100_001)),
        ] {
            assert_eq!(Content::decode(&Content::Place(wrong).encode()), None);
        }
        let groups = [
            Content::Place(place(-900_000_000, 1_800_000_000, Some(12))),
            Content::Place(place(1, -1, None)),
            Content::Place(Place { live: Some(Live { session: [9; 16], until_ms: 900_001, first: true }), ..place(5, 6, Some(8)) }),
            Content::File(File {
                name: "a.txt".into(),
                size: 5,
                hash: [1; 32],
                key: [2; 32],
            }),
            Content::GroupFile {
                group: [7; 16],
                message: [8; 16],
                epoch: 3,
                file: File {
                    name: "a.txt".into(),
                    size: 5,
                    hash: [1; 32],
                    key: [2; 32],
                },
            },
            Content::FileNote {
                file: [3; 16],
                note: FileNote::Received,
            },
            Content::FileNote {
                file: [3; 16],
                note: FileNote::Declined,
            },
            Content::FileNote {
                file: [3; 16],
                note: FileNote::Cancelled,
            },
            Content::Group(Group {
                id: [7; 16],
                epoch: 3,
                name: "Street".into(),
                members: vec![Member {
                    key,
                    username: "pibu".into(),
                    joined: true,
                    since: 2,
                }],
            }),
            Content::GroupAnswer {
                group: [7; 16],
                since: 2,
                joined: false,
            },
            Content::GroupText {
                group: [7; 16],
                message: [8; 16],
                epoch: 3,
                text: "hi".into(),
            },
        ];
        let texts = [
            Content::Text {
                text: "hé".into(),
                reply_to: None,
            },
            Content::Text {
                text: "yes".into(),
                reply_to: Some([4; 16]),
            },
        ];
        for content in texts
            .into_iter()
            .chain([
                Content::Delivered([6; 16]),
                Content::Seen {
                    up_to: [6; 16],
                    at_ms: 1_700_000_000_123,
                },
            ])
            .chain(alerts)
            .chain(groups)
        {
            assert_eq!(Content::decode(&content.clone().encode()), Some(content));
        }
    }

    /// What versions before replies decode: the same kinds, and nothing else.
    #[derive(Clone, PartialEq, Message)]
    struct ContentBeforeReplies {
        #[prost(oneof = "WireContentKind", tags = "1, 2, 3, 4, 5, 6, 7, 8, 9, 10")]
        kind: Option<WireContentKind>,
    }

    #[test]
    fn a_reply_reads_as_plain_text_on_versions_without_replies() {
        let reply = Content::Text {
            text: "yes".into(),
            reply_to: Some([4; 16]),
        };
        let old = ContentBeforeReplies::decode(reply.encode().as_slice()).unwrap();
        assert_eq!(old.kind, Some(WireContentKind::Text("yes".into())));
    }

    #[test]
    fn a_seen_note_is_a_repeated_receipt_on_versions_without_it() {
        let seen = Content::Seen {
            up_to: [6; 16],
            at_ms: 5,
        };
        let old = ContentBeforeReplies::decode(seen.encode().as_slice()).unwrap();
        assert_eq!(old.kind, Some(WireContentKind::Delivered(vec![6; 16])));
    }

    #[test]
    fn malformed_packets_are_refused_without_panicking() {
        assert_eq!(Packet::decode(&[]), None);
        assert_eq!(Content::decode(&[]), None);
        let short_id = WirePacket {
            kind: Some(WireKind::Accepted(vec![1; 15])),
        };
        assert_eq!(Packet::decode(&short_id.encode_to_vec()), None);
        for size in 0..300 {
            let mut noise = vec![0; size];
            getrandom::fill(&mut noise).unwrap();
            let _ = (Packet::decode(&noise), Content::decode(&noise));
        }
    }
}
