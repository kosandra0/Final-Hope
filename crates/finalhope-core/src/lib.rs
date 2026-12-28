//! Application services shared by the desktop and Android apps.

mod backup;
mod code;
mod directory;
pub mod console;
mod files;
mod groups;
mod lock;
mod messaging;
mod node;
mod picture;
mod search;

pub use files::{
    FileInfo, FileList, FileNotice, MAX_BLUETOOTH_BYTES, MAX_FILE_BYTES, PIECE_BYTES, Picture,
    safe_name,
};
pub use groups::{Copy, Group, GroupMember, GroupMessage};
pub use messaging::{Arrival, AlertNote, Conversation, MAX_TEXT_CHARS, Message, News, SharedPlace};
pub use node::{BluetoothState, Expected, InternetState, LanState, Nearby, Node, Route, Snapshot};
pub use search::Found;

use std::{
    cell::RefCell,
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use messaging::hex;

use finalhope_e2ee::{E2eeError, Vault};
use finalhope_identity::{Identity, IdentityError, KeyProtector, KeyStore, PublicKey};
use finalhope_protocol::Id;
use finalhope_storage::{ProfileRow, Storage, StorageError};
use finalhope_username::{Username, UsernameError};
use serde::Serialize;
use zeroize::Zeroizing;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const REDUCED_MOTION: &str = "reduced_motion";
const LAN: &str = "lan";
const INTERNET: &str = "internet";
const EXPECTED: &str = "expected";
const MAX_EXPECTED: usize = 50;
const BLUETOOTH: &str = "bluetooth";
const BACKGROUND: &str = "background";
const RELAY: &str = "relay";
const KEEP_DAYS: &str = "keep_days";
const HIDE_TYPING: &str = "hide_typing";
const HIDE_SEEN: &str = "hide_seen";
/// Keep the time you were last connected from contacts (1.5.0).
const HIDE_LAST_SEEN: &str = "hide_last_seen";
/// Don't fetch voice notes and small pictures without a tap.
const NO_AUTO_DOWNLOAD: &str = "no_auto_download";
/// When this device was last linked with a contact, by their key in hex.
const LAST_SEEN: &str = "last_seen/";
/// The contact keeps their last-seen time private, as their last hello said.
const THEY_HIDE: &str = "hides_seen/";
const NOTE_DETAIL: &str = "note_detail";
const FINDABLE: &str = "findable_by_name";
/// The name whose public record holds our code, until that record is emptied.
const NAME_LISTED: &str = "name_listed";
/// What notifications may show: nothing but that a message came, who sent it, or also what it says.
pub const NOTE_DETAILS: [&str; 3] = ["none", "name", "all"];
/// Followed by the ID of a contact or group.
const MUTED: &str = "muted/";
/// The animated picture the person chose: a number from 1 to `PICTURES`; missing is none.
const PICTURE: &str = "picture";
/// The picture each contact chose, as their last hello said, by their key in hex.
const THEIR_PICTURE: &str = "picture/";
/// How many animated pictures the app comes with.
pub const PICTURES: u32 = 10;

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error(transparent)]
    Username(#[from] UsernameError),
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error("the data folder could not be created")]
    DataFolder,
    #[error("the identity is not available")]
    NotReady,
    #[error(transparent)]
    Encryption(#[from] E2eeError),
    #[error("the message is empty")]
    TextEmpty,
    #[error("the message is too long")]
    TextTooLong,
    #[error("the kind of alert is not known")]
    UnknownAlert,
    #[error("there is nobody to alert")]
    NoContacts,
    #[error("an alert was sent a moment ago")]
    AlertTooSoon,
    #[error("the place is not valid")]
    BadPlace,
    #[error("the file is empty")]
    FileEmpty,
    #[error("the file is too large")]
    FileTooLarge,
    #[error("the file changed while it was read")]
    FileChanged,
    #[error("the file can't be used")]
    FileUnavailable,
    #[error("the file is not one that can be shown")]
    NotShowable,
    #[error("too much space is used by files")]
    FilesFull,
    #[error("there is not enough free space")]
    NoSpace,
    #[error("the group is not known")]
    UnknownGroup,
    #[error("the message is not in this conversation")]
    UnknownMessage,
    #[error("a PIN has 4 or 6 digits")]
    PinInvalid,
    #[error("that is not the PIN")]
    PinWrong,
    #[error("too many wrong PINs: wait a moment")]
    PinWait,
    #[error("the name of the group is not valid")]
    BadGroupName,
    #[error("there is no room for more")]
    GroupFull,
    #[error("nobody else is in the group yet")]
    GroupEmpty,
    #[error("that is not allowed")]
    NotAllowed,
    #[error("that is not possible yet")]
    Later,
    #[error("this person is not in the contact list")]
    UnknownContact,
    #[error("this person is blocked")]
    Blocked,
    #[error("the local network could not be used")]
    LanUnavailable,
    #[error("the address is not valid")]
    BadAddress,
    #[error("the contact code is not valid")]
    BadCode,
    #[error("the contact code belongs to this device")]
    OwnCode,
    #[error("no device answered at that address")]
    NoAnswer,
    #[error("nobody can be found by that username")]
    NameNotFound,
    #[error("there is no picture with that number")]
    PictureUnknown,
    #[error("the internet is off")]
    InternetOff,
    #[error("the lookup server did not answer")]
    LookupFailed,
    #[error("the passphrase is too short")]
    BackupPassphraseShort,
    #[error("no secure random numbers for the backup")]
    BackupRandomness,
    #[error("wrong passphrase, or the backup was changed")]
    BackupWrong,
    #[error("the backup is damaged")]
    BackupDamaged,
    #[error("this is not a FINAL-HOPE backup")]
    BackupNotOne,
    #[error("the backup was made by a newer version")]
    BackupNewer,
}

impl CoreError {
    /// Stable code for the interface. Carries no paths or private data.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Username(UsernameError::Empty) => "username_empty",
            Self::Username(UsernameError::TooShort) => "username_too_short",
            Self::Username(UsernameError::TooLong) => "username_too_long",
            Self::Username(UsernameError::InvalidCharacter) => "username_invalid_character",
            Self::Username(UsernameError::MustStartWithLetter) => "username_must_start_with_letter",
            Self::Username(UsernameError::BadSeparator) => "username_bad_separator",
            Self::Username(UsernameError::Reserved) => "username_reserved",
            Self::Identity(IdentityError::Randomness) => "secure_random_unavailable",
            Self::Identity(_) => "identity_unavailable",
            Self::Storage(StorageError::NewerSchema) => "storage_newer",
            Self::Storage(StorageError::Damaged) => "storage_damaged",
            Self::Storage(StorageError::ProfileExists) => "profile_exists",
            Self::Storage(_) | Self::DataFolder => "storage_unavailable",
            Self::NotReady => "not_ready",
            Self::Encryption(E2eeError::Randomness) => "secure_random_unavailable",
            Self::Encryption(_) => "encryption_failed",
            Self::TextEmpty => "text_empty",
            Self::TextTooLong => "text_too_long",
            Self::UnknownAlert => "alert_unknown",
            Self::NoContacts => "alert_no_contacts",
            Self::AlertTooSoon => "alert_too_soon",
            Self::BadPlace => "place_invalid",
            Self::FileEmpty => "file_empty",
            Self::FileTooLarge => "file_too_large",
            Self::FileChanged => "file_changed",
            Self::FileUnavailable => "file_unavailable",
            Self::NotShowable => "not_showable",
            Self::FilesFull => "files_full",
            Self::NoSpace => "no_space",
            Self::UnknownGroup => "group_unknown",
            Self::UnknownMessage => "message_unknown",
            Self::PinInvalid => "pin_invalid",
            Self::PinWrong => "pin_wrong",
            Self::PinWait => "pin_wait",
            Self::BadGroupName => "group_name_invalid",
            Self::GroupFull => "group_full",
            Self::GroupEmpty => "group_empty",
            Self::NotAllowed | Self::Later => "not_allowed",
            Self::UnknownContact => "contact_unknown",
            Self::Blocked => "contact_blocked",
            Self::LanUnavailable => "lan_unavailable",
            Self::BadAddress => "address_invalid",
            Self::NoAnswer => "address_no_answer",
            Self::NameNotFound => "name_not_found",
            Self::PictureUnknown => "picture_unknown",
            Self::InternetOff => "internet_off",
            Self::LookupFailed => "lookup_failed",
            Self::BackupPassphraseShort => "backup_passphrase_short",
            Self::BackupRandomness => "secure_random_unavailable",
            Self::BackupWrong => "backup_wrong",
            Self::BackupDamaged => "backup_damaged",
            Self::BackupNotOne => "backup_not_one",
            Self::BackupNewer => "backup_newer",
            Self::BadCode => "code_invalid",
            Self::OwnCode => "code_own",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Profile {
    pub username: String,
    pub short_code: String,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentityProblem {
    KeyMissing,
    KeyUnreadable,
    KeyMismatch,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Session {
    NeedsProfile,
    Ready {
        profile: Profile,
    },
    /// A profile exists but its key cannot be used. A new key is never made
    /// silently, because contacts would see a different identity.
    IdentityProblem {
        problem: IdentityProblem,
    },
}

/// What is needed to talk to others. Present only when the key can be used.
struct Unlocked {
    identity: Arc<Identity>,
    vault: Vault,
}

impl Unlocked {
    fn new(identity: Identity) -> Self {
        Self {
            vault: Vault::new(&identity.derive_key(b"FINAL-HOPE stored data v1")),
            identity: Arc::new(identity),
        }
    }
}

pub struct Core {
    storage: Storage,
    keys: KeyStore,
    session: Session,
    unlocked: Option<Unlocked>,
    /// Where files wait, encrypted.
    files: PathBuf,
    /// How much of our files the other devices have, since the app started.
    served: RefCell<HashMap<Id, u64>>,
}

impl Core {
    pub fn open(directory: &Path, protector: Box<dyn KeyProtector>) -> Result<Self, CoreError> {
        fs::create_dir_all(directory).map_err(|_| CoreError::DataFolder)?;
        let storage = Storage::open(&directory.join("finalhope.db"))?;
        let keys = KeyStore::new(directory, protector);
        let mut unlocked = None;
        let session = match storage.profile()? {
            None => Session::NeedsProfile,
            Some(row) => match keys.load() {
                Ok(Some(identity)) if identity.public_key().as_bytes()[..] == row.public_key => {
                    let profile = profile(&row, &identity);
                    unlocked = Some(Unlocked::new(identity));
                    Session::Ready { profile }
                }
                Ok(Some(_)) => problem(IdentityProblem::KeyMismatch),
                Ok(None) => problem(IdentityProblem::KeyMissing),
                Err(_) => problem(IdentityProblem::KeyUnreadable),
            },
        };
        let core = Self {
            storage,
            keys,
            session,
            unlocked,
            files: directory.join("files"),
            served: RefCell::default(),
        };
        core.open_files()?;
        Ok(core)
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    pub fn create_profile(&mut self, username: &str) -> Result<(), CoreError> {
        let username = Username::parse(username)?;
        if self.session != Session::NeedsProfile {
            return Err(StorageError::ProfileExists.into());
        }
        // A key without a profile means setup was interrupted: carry on with it.
        let identity = match self.keys.load()? {
            Some(identity) => identity,
            None => self.keys.create()?,
        };
        let row = ProfileRow {
            username: username.as_str().to_owned(),
            public_key: identity.public_key().as_bytes().to_vec(),
            created_at_ms: now_ms(),
        };
        self.storage.create_profile(&row)?;
        self.session = Session::Ready {
            profile: profile(&row, &identity),
        };
        self.unlocked = Some(Unlocked::new(identity));
        Ok(())
    }

    /// The identity key and a copy of the database, sealed with the passphrase.
    pub fn export_backup(&self, passphrase: &str) -> Result<Vec<u8>, CoreError> {
        let unlocked = self.unlocked.as_ref().ok_or(CoreError::NotReady)?;
        let copy = self.scratch("backup-export.tmp")?;
        self.storage.export_to(&copy)?;
        let database = fs::read(&copy).map(Zeroizing::new);
        let _ = fs::remove_file(&copy);
        let database = database.map_err(|_| CoreError::DataFolder)?;
        backup::seal(passphrase, &unlocked.identity.secret(), &database)
    }

    /// Restores a backup on a device that has no identity yet. Nothing changes
    /// unless the passphrase is right and the copy is whole and fits its key.
    pub fn restore_backup(&mut self, file: &[u8], passphrase: &str) -> Result<(), CoreError> {
        if self.session != Session::NeedsProfile || self.keys.load()?.is_some() {
            return Err(StorageError::ProfileExists.into());
        }
        let opened = backup::open(passphrase, file)?;
        let identity = Identity::from_seed(&opened.seed);
        let copy = self.scratch("backup-restore.tmp")?;
        let restored = (|| {
            fs::write(&copy, opened.database.as_slice()).map_err(|_| CoreError::DataFolder)?;
            let row = Storage::open(&copy)
                .and_then(|storage| storage.profile())
                .map_err(|_| CoreError::BackupDamaged)?
                .ok_or(CoreError::BackupDamaged)?;
            if row.public_key != identity.public_key().as_bytes()[..] {
                return Err(CoreError::BackupDamaged);
            }
            self.keys.import(&opened.seed)?;
            self.storage.restore_from(&copy)?;
            Ok(row)
        })();
        for leftover in [copy.clone(), copy.with_extension("tmp-wal"), copy.with_extension("tmp-shm")] {
            let _ = fs::remove_file(leftover);
        }
        let row = restored?;
        self.session = Session::Ready {
            profile: profile(&row, &identity),
        };
        self.unlocked = Some(Unlocked::new(identity));
        self.open_files()
    }

    /// A fresh path for a temporary file in the data folder.
    fn scratch(&self, name: &str) -> Result<PathBuf, CoreError> {
        let path = self.files.with_file_name(name);
        match fs::remove_file(&path) {
            Ok(()) => Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(path),
            Err(_) => Err(CoreError::DataFolder),
        }
    }

    /// Changes the label only. The identity stays the same.
    pub fn rename(&mut self, username: &str) -> Result<(), CoreError> {
        let username = Username::parse(username)?;
        let Session::Ready { profile } = &mut self.session else {
            return Err(CoreError::NotReady);
        };
        self.storage.rename(username.as_str())?;
        profile.username = username.as_str().to_owned();
        Ok(())
    }

    pub fn reduced_motion(&self) -> Result<bool, CoreError> {
        self.is_on(REDUCED_MOTION)
    }

    pub fn set_reduced_motion(&self, enabled: bool) -> Result<(), CoreError> {
        self.turn(REDUCED_MOTION, enabled)
    }
}

impl Core {
    /// Off until the person turns it on, because it makes the device visible
    /// to others on the same network.
    pub fn lan_wanted(&self) -> Result<bool, CoreError> {
        self.is_on(LAN)
    }

    pub fn set_lan_wanted(&self, wanted: bool) -> Result<(), CoreError> {
        self.turn(LAN, wanted)
    }

    /// Off until the person turns it on, for the same reason.
    pub fn bluetooth_wanted(&self) -> Result<bool, CoreError> {
        self.is_on(BLUETOOTH)
    }

    pub fn set_bluetooth_wanted(&self, wanted: bool) -> Result<(), CoreError> {
        self.turn(BLUETOOTH, wanted)
    }

    /// Off until the person turns it on, because servers on the internet help.
    pub fn internet_wanted(&self) -> Result<bool, CoreError> {
        self.is_on(INTERNET)
    }

    pub fn set_internet_wanted(&self, wanted: bool) -> Result<(), CoreError> {
        self.turn(INTERNET, wanted)
    }

    /// People whose code was entered, but who were never connected yet. They
    /// become contacts when they prove who they are.
    pub(crate) fn expected(&self) -> Result<Vec<PublicKey>, CoreError> {
        let list = self.storage.setting(EXPECTED)?.unwrap_or_default();
        Ok(list
            .split(',')
            .filter_map(|key| messaging::parse_key(key).ok())
            .collect())
    }

    fn set_expected(&self, keys: &[PublicKey]) -> Result<(), CoreError> {
        let list: Vec<_> = keys.iter().map(|key| hex(key.as_bytes())).collect();
        Ok(self.storage.set_setting(EXPECTED, &list.join(","))?)
    }

    /// Returns false if the person is already known, and then is a contact now.
    pub(crate) fn expect(&self, key: &PublicKey) -> Result<bool, CoreError> {
        if self.our_key()? == *key {
            return Err(CoreError::OwnCode);
        }
        if self.storage.contact(key.as_bytes())?.is_some() {
            self.accept_contact(key)?;
            return Ok(false);
        }
        let mut keys = self.expected()?;
        if !keys.contains(key) {
            if keys.len() >= MAX_EXPECTED {
                return Err(CoreError::GroupFull);
            }
            keys.push(*key);
            self.set_expected(&keys)?;
        }
        Ok(true)
    }

    /// Returns whether this person was expected.
    pub(crate) fn stop_expecting(&self, key: &PublicKey) -> Result<bool, CoreError> {
        let mut keys = self.expected()?;
        let before = keys.len();
        keys.retain(|other| other != key);
        if keys.len() != before {
            self.set_expected(&keys)?;
        }
        Ok(keys.len() != before)
    }

    /// Keep working while the app is not on screen. Only Android asks.
    pub fn background_wanted(&self) -> Result<bool, CoreError> {
        self.is_on(BACKGROUND)
    }

    pub fn set_background_wanted(&self, wanted: bool) -> Result<(), CoreError> {
        self.turn(BACKGROUND, wanted)
    }

    /// Carry messages for contacts, and let contacts carry ours.
    pub fn relay_wanted(&self) -> Result<bool, CoreError> {
        self.is_on(RELAY)
    }

    /// Turning it off also deletes what was being carried for others.
    pub fn set_relay_wanted(&self, wanted: bool) -> Result<(), CoreError> {
        self.turn(RELAY, wanted)?;
        if !wanted {
            self.storage.drop_carried(now_ms(), true)?;
        }
        Ok(())
    }

    /// Let contacts see when we are writing to them.
    pub fn shows_typing(&self) -> Result<bool, CoreError> {
        Ok(!self.is_on(HIDE_TYPING)?)
    }

    pub fn set_shows_typing(&self, shown: bool) -> Result<(), CoreError> {
        self.turn(HIDE_TYPING, !shown)
    }

    /// How much notifications show: one of `NOTE_DETAILS`. Nothing but "a message came" unless chosen.
    pub fn notification_detail(&self) -> Result<&'static str, CoreError> {
        let chosen = self.storage.setting(NOTE_DETAIL)?;
        Ok(NOTE_DETAILS
            .into_iter()
            .find(|detail| chosen.as_deref() == Some(*detail))
            .unwrap_or("none"))
    }

    pub fn set_notification_detail(&self, detail: &str) -> Result<(), CoreError> {
        if !NOTE_DETAILS.contains(&detail) {
            return Err(CoreError::NotAllowed);
        }
        Ok(self.storage.set_setting(NOTE_DETAIL, detail)?)
    }

    /// Whether others may find this person by username over the internet. Off unless chosen.
    pub fn findable_by_name(&self) -> Result<bool, CoreError> {
        self.is_on(FINDABLE)
    }

    pub fn set_findable_by_name(&self, findable: bool) -> Result<(), CoreError> {
        self.turn(FINDABLE, findable)
    }

    /// The animated picture this person chose, 0 for none.
    pub fn picture(&self) -> Result<u32, CoreError> {
        Ok(read_picture(self.storage.setting(PICTURE)?))
    }

    pub fn set_picture(&self, picture: u32) -> Result<(), CoreError> {
        if picture > PICTURES {
            return Err(CoreError::PictureUnknown);
        }
        Ok(self.storage.set_setting(PICTURE, &picture.to_string())?)
    }

    /// The picture a contact chose, as they last said.
    pub(crate) fn their_picture(&self, key: &[u8]) -> Result<u32, CoreError> {
        Ok(read_picture(self.storage.setting(&format!("{THEIR_PICTURE}{}", hex(key)))?))
    }

    /// A number this version does not have is kept as none.
    pub(crate) fn set_their_picture(&self, key: &[u8], picture: u32) -> Result<(), CoreError> {
        let picture = if picture > PICTURES { 0 } else { picture };
        Ok(self
            .storage
            .set_setting(&format!("{THEIR_PICTURE}{}", hex(key)), &picture.to_string())?)
    }

    pub fn listed_name(&self) -> Result<Option<String>, CoreError> {
        Ok(self.storage.setting(NAME_LISTED)?.filter(|name| !name.is_empty()))
    }

    pub fn set_listed_name(&self, name: Option<&str>) -> Result<(), CoreError> {
        Ok(self.storage.set_setting(NAME_LISTED, name.unwrap_or(""))?)
    }

    /// Tell contacts when we saw their messages.
    pub fn shows_seen(&self) -> Result<bool, CoreError> {
        Ok(!self.is_on(HIDE_SEEN)?)
    }

    pub fn set_shows_seen(&self, shown: bool) -> Result<(), CoreError> {
        self.turn(HIDE_SEEN, !shown)
    }

    /// Voice notes and pictures up to 5 MB from contacts start arriving by themselves.
    pub fn auto_download(&self) -> Result<bool, CoreError> {
        Ok(!self.is_on(NO_AUTO_DOWNLOAD)?)
    }

    pub fn set_auto_download(&self, on: bool) -> Result<(), CoreError> {
        self.turn(NO_AUTO_DOWNLOAD, !on)
    }

    /// Let contacts see when this device was last connected to them.
    pub fn shows_last_seen(&self) -> Result<bool, CoreError> {
        Ok(!self.is_on(HIDE_LAST_SEEN)?)
    }

    /// Contacts learn it when they next connect.
    pub fn set_shows_last_seen(&self, shown: bool) -> Result<(), CoreError> {
        self.turn(HIDE_LAST_SEEN, !shown)
    }

    pub(crate) fn set_their_privacy(&self, key: &[u8], hides_seen: bool) -> Result<(), CoreError> {
        self.turn(&format!("{THEY_HIDE}{}", hex(key)), hides_seen)
    }

    /// Called while a link with the contact is up and when it ends.
    pub(crate) fn saw(&self, key: &[u8]) -> Result<(), CoreError> {
        Ok(self.storage.set_setting(&format!("{LAST_SEEN}{}", hex(key)), &now_ms().to_string())?)
    }

    /// What can be said about a contact: counts are of what is on this device.
    pub fn contact_info(&self, key: &PublicKey) -> Result<ContactInfo, CoreError> {
        let contact = self.storage.contact(key.as_bytes())?.ok_or(CoreError::UnknownContact)?;
        let bytes = key.as_bytes();
        let mut info = ContactInfo {
            first_met_ms: contact.created_at_ms,
            sent: self.storage.direct_count(bytes, true)?,
            received: self.storage.direct_count(bytes, false)?,
            ..ContactInfo::default()
        };
        for row in self.storage.files_with(bytes)? {
            if row.shared.is_some() {
                continue;
            }
            let voice = self
                .storage
                .message(bytes, row.outgoing, &row.message_id)?
                .and_then(|message| self.file_name(&message).ok())
                .is_some_and(|name| name.starts_with("Voice note "));
            let count = match (voice, row.outgoing) {
                (true, true) => &mut info.voice_sent,
                (true, false) => &mut info.voice_received,
                (false, true) => &mut info.files_sent,
                (false, false) => &mut info.files_received,
            };
            *count += 1;
        }
        // Like the other apps: who hides theirs doesn't see others'.
        info.last_seen_hidden = !self.shows_last_seen()? || self.is_on(&format!("{THEY_HIDE}{}", hex(bytes)))?;
        if !info.last_seen_hidden {
            info.last_seen_ms = self
                .storage
                .setting(&format!("{LAST_SEEN}{}", hex(bytes)))?
                .and_then(|value| value.parse().ok());
        }
        Ok(info)
    }

    /// How many days messages are kept on this device. 0 is for ever.
    pub fn keep_days(&self) -> Result<u32, CoreError> {
        let days = self.storage.setting(KEEP_DAYS)?;
        Ok(days.and_then(|days| days.parse().ok()).unwrap_or(0))
    }

    /// Older messages are deleted at once.
    pub fn set_keep_days(&self, days: u32) -> Result<(), CoreError> {
        // Until then a message may still be on its way to someone in a group.
        if days != 0 && !(7..=3650).contains(&days) {
            return Err(CoreError::NotAllowed);
        }
        self.storage.set_setting(KEEP_DAYS, &days.to_string())?;
        self.expire().map(|_| ())
    }

    /// `chat` is a contact or a group.
    pub(crate) fn is_muted(&self, chat: &[u8]) -> Result<bool, CoreError> {
        self.is_on(&format!("{MUTED}{}", hex(chat)))
    }

    pub(crate) fn set_muted(&self, chat: &[u8], muted: bool) -> Result<(), CoreError> {
        self.turn(&format!("{MUTED}{}", hex(chat)), muted)
    }

    pub fn carried_count(&self) -> Result<u32, CoreError> {
        Ok(self.storage.carried_waiting()?)
    }

    fn is_on(&self, setting: &str) -> Result<bool, CoreError> {
        Ok(self.storage.setting(setting)?.as_deref() == Some("true"))
    }

    fn turn(&self, setting: &str, on: bool) -> Result<(), CoreError> {
        let value = if on { "true" } else { "false" };
        Ok(self.storage.set_setting(setting, value)?)
    }
}

fn problem(problem: IdentityProblem) -> Session {
    Session::IdentityProblem { problem }
}

fn profile(row: &ProfileRow, identity: &Identity) -> Profile {
    Profile {
        username: row.username.clone(),
        short_code: identity.public_key().short_code(),
        created_at_ms: row.created_at_ms,
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// Shown when a person's name is tapped. Files and voice notes are not counted as messages.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct ContactInfo {
    pub first_met_ms: i64,
    /// When this device was last linked with them; `None` if never, or hidden.
    pub last_seen_ms: Option<i64>,
    pub last_seen_hidden: bool,
    pub sent: u32,
    pub received: u32,
    pub files_sent: u32,
    pub files_received: u32,
    pub voice_sent: u32,
    pub voice_received: u32,
}

fn read_picture(value: Option<String>) -> u32 {
    value
        .and_then(|value| value.parse().ok())
        .filter(|picture| *picture <= PICTURES)
        .unwrap_or(0)
}
