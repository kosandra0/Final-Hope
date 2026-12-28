//! Sending files to one contact, or to each member of a group (ADR-0022).
//!
//! An offer is an ordinary encrypted message with the file's name, size, hash
//! and key. The receiver then asks for the pieces, so it can stop and go on
//! whenever it likes. Every piece is encrypted with the file's own key, on the
//! way and on both disks. A readable file exists only where the person saves it.

use std::{
    collections::HashSet,
    fs::{self, File as DiskFile, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use finalhope_e2ee::{E2eeError, Vault};
use finalhope_identity::PublicKey;
use finalhope_protocol::{
    Id,
    packet::{Content, File, FileNote, Packet},
    random_id,
};
use finalhope_storage::{FileRow, MessageRow};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{
    Core, CoreError,
    messaging::{Draft, Message, Peer, hex, message_place},
    now_ms, picture,
};

/// Bytes of the file in one piece.
pub const PIECE_BYTES: usize = 32 * 1024;
/// A nonce and a tag are added to every piece.
const SEALED_BYTES: u64 = PIECE_BYTES as u64 + 40;
pub const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;
/// Everything in the folder, sent and received.
const MAX_ALL_BYTES: u64 = 1024 * 1024 * 1024;
/// Measured between a PC and a phone: 1 to 4 KB in a second.
pub const MAX_BLUETOOTH_BYTES: u64 = 1024 * 1024;
const SPARE_BYTES: u64 = 100 * 1024 * 1024;
const SHOWN_FILES: u32 = 200;
const MAX_OPEN_OFFERS: u32 = 50;
/// After this, a file that was never fetched is not kept any longer.
const KEEP_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// Pieces on their way at once.
const WINDOW: u64 = 48;
const WINDOW_BLUETOOTH: u64 = 2;
const PATIENCE: Duration = Duration::from_secs(20);
const MAX_NAME_CHARS: usize = 120;
/// Voice notes and pictures up to this size start arriving without a tap (1.5.0).
pub const AUTO_BYTES: u64 = 5 * 1024 * 1024;
const AUTO_ENDINGS: [&str; 6] = [".webm", ".png", ".jpg", ".jpeg", ".gif", ".webp"];

// States of an outgoing file: `offered`, `received`, `declined`, `cancelled`.
// Of an incoming one: `offered`, `getting`, `paused`, `no_space`, `received`,
// `declined`, `failed`, `gone`.
const OFFERED: &str = "offered";
const GETTING: &str = "getting";
const PAUSED: &str = "paused";
const NO_SPACE: &str = "no_space";
const RECEIVED: &str = "received";
const DECLINED: &str = "declined";
const CANCELLED: &str = "cancelled";
const FAILED: &str = "failed";
const GONE: &str = "gone";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileInfo {
    pub size: u64,
    pub state: String,
    /// Bytes that arrived, or that the other device has so far.
    pub done: u64,
    /// `program` or `mismatch`, if the person should be careful.
    pub warning: Option<&'static str>,
    /// Too large for Bluetooth.
    pub needs_wifi: bool,
}

/// A file that was offered, and by or to whom.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileNotice {
    /// The person, or the group for a file that we sent there.
    pub contact: String,
    /// The conversation or group it is in.
    pub chat: String,
    pub username: String,
    pub message: Message,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileList {
    /// Bytes that files take up, or will when they arrive.
    pub used: u64,
    pub limit: u64,
    /// Newest first.
    pub files: Vec<FileNotice>,
}

/// A received picture that the app can show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub kind: &'static str,
    pub bytes: Vec<u8>,
}

fn pieces(size: u64) -> u64 {
    size.div_ceil(PIECE_BYTES as u64)
}

fn sealed_size(size: u64) -> u64 {
    size + pieces(size) * (SEALED_BYTES - PIECE_BYTES as u64)
}

fn piece_place(id: &Id, index: u64) -> Vec<u8> {
    [b"file".as_slice(), id, &index.to_be_bytes()].concat()
}

/// The ID that the pieces of a file are tied to.
fn sealed_for(row: &FileRow) -> Result<Id, CoreError> {
    let id = row.shared.as_ref().unwrap_or(&row.message_id);
    Ok(Id::try_from(id.as_slice()).map_err(|_| E2eeError::Damaged)?)
}

/// A name that is safe to show and to save under, whatever the sender wrote.
pub fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last
        .chars()
        .filter(|c| {
            !c.is_control()
                // Invisible, or turns text around to hide the real ending.
                && !matches!(*c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                    | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
                    | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
        })
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\u{2044}' | '\u{2215}' | '\u{29f8}'
            | '\u{ff0f}' | '\u{ff3c}' => '_',
            c if c.is_whitespace() => ' ',
            c => c,
        })
        .collect();
    let clean = clean.trim_matches([' ', '.']);
    let (stem, ending) = match clean.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() && ending.chars().count() <= 16 => {
            (stem, format!(".{ending}"))
        }
        _ => (clean, String::new()),
    };
    let room = MAX_NAME_CHARS - ending.chars().count();
    let stem: String = stem.chars().take(room).collect();
    let stem = stem.trim_end();
    if stem.is_empty() {
        return format!("file{ending}");
    }
    // Windows gives these names to devices, with any ending.
    let device = stem.split('.').next().unwrap_or_default().trim_end();
    let device = device.to_ascii_uppercase();
    let numbered = |prefix| {
        device.strip_prefix(prefix).is_some_and(|rest: &str| {
            let mut rest = rest.chars();
            matches!(
                (rest.next(), rest.next()),
                (Some('0'..='9' | '¹' | '²' | '³'), None)
            )
        })
    };
    let reserved = matches!(
        device.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || numbered("COM")
        || numbered("LPT");
    format!("{}{stem}{ending}", if reserved { "_" } else { "" })
}

/// Endings of files that can run something when they are opened.
const PROGRAMS: &[&str] = &[
    "apk",
    "apks",
    "app",
    "appinstaller",
    "appx",
    "bat",
    "chm",
    "cmd",
    "com",
    "cpl",
    "deb",
    "dll",
    "dmg",
    "docm",
    "exe",
    "gadget",
    "hta",
    "htm",
    "html",
    "inf",
    "iso",
    "jar",
    "js",
    "jse",
    "lnk",
    "msc",
    "msi",
    "msix",
    "msp",
    "pif",
    "pkg",
    "pptm",
    "ps1",
    "psm1",
    "py",
    "reg",
    "rpm",
    "scf",
    "scr",
    "sh",
    "svg",
    "sys",
    "url",
    "vb",
    "vbe",
    "vbs",
    "vhd",
    "vhdx",
    "wsf",
    "wsh",
    "xapk",
    "xhtml",
    "xlsm",
    "xll",
    "xml",
];

/// What to warn about. `start` is empty until the file is here.
fn warning(name: &str, start: &[u8]) -> Option<&'static str> {
    let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
    let ending = ending.to_ascii_lowercase();
    let runs = [
        b"MZ".as_slice(),
        b"\x7fELF",
        b"#!",
        b"\xca\xfe\xba\xbe",
        b"dex\n",
    ];
    if PROGRAMS.contains(&ending.as_str()) || runs.iter().any(|sign| start.starts_with(sign)) {
        return Some("program");
    }
    let signs: &[&[u8]] = match ending.as_str() {
        "png" => &[b"\x89PNG\r\n\x1a\n"],
        "jpg" | "jpeg" => &[b"\xff\xd8\xff"],
        "gif" => &[b"GIF87a", b"GIF89a"],
        "webp" | "wav" | "avi" => &[b"RIFF"],
        "pdf" => &[b"%PDF-"],
        "zip" | "docx" | "xlsx" | "pptx" | "odt" | "ods" | "epub" => &[b"PK"],
        "7z" => &[b"7z\xbc\xaf\x27\x1c"],
        "rar" => &[b"Rar!"],
        "gz" => &[b"\x1f\x8b"],
        "ogg" | "opus" => &[b"OggS"],
        _ => return None,
    };
    let matches = start.is_empty() || signs.iter().any(|sign| start.starts_with(sign));
    (!matches).then_some("mismatch")
}

/// Who a file is for.
#[derive(Clone, Copy)]
pub(crate) enum To {
    Contact(PublicKey),
    Group(Id),
}

/// A file that is being copied into the app before it is offered. What is left
/// of it disappears when this is dropped.
pub(crate) struct Upload {
    to: To,
    pub token: u64,
    id: Id,
    name: String,
    size: u64,
    key: [u8; 32],
    vault: Vault,
    hasher: Sha256,
    written: u64,
    path: PathBuf,
    file: Option<DiskFile>,
}

impl Drop for Upload {
    fn drop(&mut self) {
        // Windows can't delete a file that is still open.
        self.file = None;
        let _ = fs::remove_file(&self.path);
    }
}

impl Upload {
    /// Every part except the last must be a whole number of pieces.
    pub fn add(&mut self, part: &[u8]) -> Result<(), CoreError> {
        let whole = self.written.is_multiple_of(PIECE_BYTES as u64);
        if part.is_empty() || !whole || self.written + part.len() as u64 > self.size {
            return Err(CoreError::FileChanged);
        }
        for piece in part.chunks(PIECE_BYTES) {
            self.hasher.update(piece);
            let index = self.written / PIECE_BYTES as u64;
            let sealed = self.vault.seal(&piece_place(&self.id, index), piece)?;
            let file = self.file.as_mut().ok_or(CoreError::FileUnavailable)?;
            file.write_all(&sealed).map_err(|_| CoreError::NoSpace)?;
            self.written += piece.len() as u64;
        }
        Ok(())
    }
}

/// The file that a link is receiving now.
pub(crate) struct Getting {
    pub id: Id,
    sealed_for: Id,
    vault: Vault,
    file: DiskFile,
    size: u64,
    /// The first piece that is not here yet.
    pub next: u64,
    /// Up to here, pieces were asked for.
    asked: u64,
    window: u64,
    /// What is here of the next piece.
    part: Vec<u8>,
    at: Instant,
}

impl Getting {
    pub fn is_complete(&self) -> bool {
        self.next == pieces(self.size)
    }

    /// Nothing came for a while, so ask again.
    pub fn is_stuck(&self) -> bool {
        !self.is_complete() && self.at.elapsed() > PATIENCE
    }

    pub fn ask(&mut self) -> Option<Packet> {
        let open = self.asked - self.next;
        let count = (self.window - open).min(pieces(self.size) - self.asked);
        if count == 0 || open > self.window / 2 {
            return None;
        }
        let first = self.asked;
        self.asked += count;
        Some(Packet::FileWant {
            file: self.id,
            first,
            count: u32::try_from(count).ok()?,
        })
    }

    pub fn expects(&self, id: &Id, index: u64, offset: u32) -> bool {
        let here = self.part.len() as u64;
        self.id == *id && self.next == index && index < self.asked && here == u64::from(offset)
    }

    /// Takes a part. If its piece is complete, checks it and stores it as it came.
    pub fn add(&mut self, data: &[u8]) -> Result<(), CoreError> {
        self.at = Instant::now();
        self.part.extend_from_slice(data);
        let rest = self.size - self.next * PIECE_BYTES as u64;
        let wanted = sealed_size(rest.min(PIECE_BYTES as u64));
        if (self.part.len() as u64) < wanted {
            return Ok(());
        }
        let sealed = &std::mem::take(&mut self.part);
        let plain = self
            .vault
            .open(&piece_place(&self.sealed_for, self.next), sealed)?;
        let before = self.next * PIECE_BYTES as u64;
        if plain.len() as u64 != (self.size - before).min(PIECE_BYTES as u64) {
            return Err(E2eeError::Damaged.into());
        }
        self.file
            .write_all(sealed)
            .map_err(|_| CoreError::NoSpace)?;
        self.next += 1;
        Ok(())
    }
}

/// Everything needed to read a stored file without holding up the app.
pub(crate) struct Stored {
    pub id: Id,
    sealed_for: Id,
    pub name: String,
    file: File,
    path: PathBuf,
}

pub(crate) enum Checked {
    Good,
    /// This piece can't be read, so it has to be sent again.
    Broken(u64),
    /// It is not the file that was offered.
    Wrong,
}

impl Stored {
    /// The picture in this file, if it is one that can be shown.
    pub fn picture(&self) -> Result<Picture, CoreError> {
        if self.file.size > picture::MAX_SHOWN_BYTES {
            return Err(CoreError::NotShowable);
        }
        let mut bytes = Vec::new();
        let Checked::Good = self.read_into(&mut bytes)? else {
            return Err(CoreError::FileUnavailable);
        };
        let kind = picture::kind(&bytes).ok_or(CoreError::NotShowable)?;
        Ok(Picture { kind, bytes })
    }

    /// Writes the readable file, and checks all of it on the way.
    pub fn read_into(&self, mut to: impl Write) -> Result<Checked, CoreError> {
        let vault = Vault::new(&self.file.key);
        let mut from = DiskFile::open(&self.path).map_err(|_| CoreError::FileUnavailable)?;
        let mut hasher = Sha256::new();
        for index in 0..pieces(self.file.size) {
            let mut sealed = Vec::with_capacity(SEALED_BYTES as usize);
            let read = (&mut from).take(SEALED_BYTES).read_to_end(&mut sealed);
            let Some(plain) = read.ok().and_then(|_| {
                vault
                    .open(&piece_place(&self.sealed_for, index), &sealed)
                    .ok()
            }) else {
                return Ok(Checked::Broken(index));
            };
            hasher.update(&plain);
            to.write_all(&plain).map_err(|_| CoreError::NoSpace)?;
        }
        Ok(if hasher.finalize()[..] == self.file.hash {
            Checked::Good
        } else {
            Checked::Wrong
        })
    }
}

impl Core {
    fn file_path(&self, row: &FileRow) -> PathBuf {
        let id = hex(&row.message_id);
        self.files.join(match (&row.shared, row.outgoing) {
            // Everyone in the group gets it from the same copy.
            (Some(shared), true) => format!("out-group-{}", hex(shared)),
            (None, true) => format!("out-{}-{id}", hex(&row.contact)),
            (_, false) => format!("in-{}-{id}", hex(&row.contact)),
        })
    }

    /// Deletes every file that nothing needs any more.
    pub(crate) fn tidy_files(&self) -> Result<(), CoreError> {
        let needed: HashSet<_> = self
            .storage
            .kept_files()?
            .iter()
            .map(|row| self.file_path(row))
            .collect();
        let Ok(entries) = fs::read_dir(&self.files) else {
            return Ok(());
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            let copying = path.extension().is_some_and(|ending| ending == "new");
            if !copying && !needed.contains(&path) {
                // If it is still being read, the next time gets it.
                let _ = fs::remove_file(path);
            }
        }
        Ok(())
    }

    /// At start: what was being copied is lost, and old offers end.
    pub(crate) fn open_files(&self) -> Result<(), CoreError> {
        fs::create_dir_all(&self.files).map_err(|_| CoreError::DataFolder)?;
        for path in fs::read_dir(&self.files)
            .map_err(|_| CoreError::DataFolder)?
            .flatten()
            .map(|entry| entry.path())
        {
            if path.extension().is_some_and(|ending| ending == "new") {
                let _ = fs::remove_file(path);
            }
        }
        self.storage.end_old_files(now_ms() - KEEP_MS)?;
        self.tidy_files()
    }

    fn used_by_files(&self) -> Result<u64, CoreError> {
        let mut seen = HashSet::new();
        let files = self.storage.kept_files()?;
        let single = files.iter().filter(|row| seen.insert(self.file_path(row)));
        Ok(single.map(|row| row.size).sum())
    }

    /// The newest files with all contacts.
    pub(crate) fn file_list(&self) -> Result<FileList, CoreError> {
        let contacts = self.storage.contacts()?;
        let mut seen = HashSet::new();
        let mut files = Vec::new();
        for row in self.storage.file_messages(SHOWN_FILES)? {
            let Some(contact) = contacts.iter().find(|c| c.public_key == row.contact) else {
                continue;
            };
            let mut message = self.shown(&row)?;
            let chat = hex(row.group_id.as_ref().unwrap_or(&row.contact));
            let (contact, username) = match (&row.group_id, &row.group_message) {
                (Some(group), Some(shared)) if row.outgoing => {
                    if !seen.insert(shared.clone()) {
                        continue;
                    }
                    message.id = hex(shared);
                    message.file = self.shared_info(shared)?;
                    (chat.clone(), self.name_of_group(group)?)
                }
                _ => (hex(&row.contact), contact.username.clone()),
            };
            files.push(FileNotice {
                contact,
                chat,
                username,
                message,
            });
        }
        Ok(FileList {
            used: self.used_by_files()?,
            limit: MAX_ALL_BYTES,
            files,
        })
    }

    fn check_room(&self, size: u64) -> Result<(), CoreError> {
        let used = self.used_by_files()?;
        if used + size > MAX_ALL_BYTES {
            return Err(CoreError::FilesFull);
        }
        let free = fs4::available_space(&self.files).map_err(|_| CoreError::FileUnavailable)?;
        if free < sealed_size(size) + SPARE_BYTES {
            return Err(CoreError::NoSpace);
        }
        Ok(())
    }

    /// Prepares to copy a file into the app, to offer it to a contact or a group.
    pub(crate) fn begin_file(
        &self,
        to: To,
        name: &str,
        size: u64,
        token: u64,
    ) -> Result<Upload, CoreError> {
        self.receivers(to)?;
        if size == 0 {
            return Err(CoreError::FileEmpty);
        }
        if size > MAX_FILE_BYTES {
            return Err(CoreError::FileTooLarge);
        }
        self.check_room(size)?;
        let id = random_id().map_err(|_| E2eeError::Randomness)?;
        let mut key = [0; 32];
        for half in key.chunks_mut(16) {
            half.copy_from_slice(&random_id().map_err(|_| E2eeError::Randomness)?);
        }
        let path = self.files.join(format!("{}.new", hex(&id)));
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| CoreError::FileUnavailable)?;
        Ok(Upload {
            to,
            token,
            id,
            name: safe_name(name),
            size,
            vault: Vault::new(&key),
            key,
            hasher: Sha256::new(),
            written: 0,
            path,
            file: Some(file),
        })
    }

    fn receivers(&self, to: To) -> Result<Vec<PublicKey>, CoreError> {
        match to {
            To::Contact(key) if self.is_added(&key)? => Ok(vec![key]),
            To::Contact(_) => Err(CoreError::UnknownContact),
            To::Group(group) => Ok(self.group_receivers(&group)?.1),
        }
    }

    /// Offers a file that was copied completely. Returns to whom.
    pub(crate) fn offer_file(&self, mut upload: Upload) -> Result<Vec<PublicKey>, CoreError> {
        if upload.written != upload.size {
            return Err(CoreError::FileChanged);
        }
        let people = self.receivers(upload.to)?;
        if let Some(file) = upload.file.take() {
            file.sync_all().map_err(|_| CoreError::NoSpace)?;
        }
        let file = File {
            name: upload.name.clone(),
            size: upload.size,
            hash: upload.hasher.clone().finalize().into(),
            key: upload.key,
        };
        let now = now_ms();
        let mut row = FileRow {
            contact: people
                .first()
                .map_or(Vec::new(), |key| key.as_bytes().to_vec()),
            outgoing: true,
            message_id: upload.id.to_vec(),
            shared: None,
            size: upload.size,
            state: OFFERED.into(),
            warning: String::new(),
            created_at_ms: now,
        };
        let (offer, group) = match upload.to {
            To::Contact(_) => (Content::File(file), None),
            To::Group(group) => {
                row.shared = Some(upload.id.to_vec());
                let content = Content::GroupFile {
                    group,
                    message: upload.id,
                    epoch: self.group_receivers(&group)?.0,
                    file,
                };
                (content, Some((group, Some(upload.id))))
            }
        };
        let offer = offer.encode();
        let path = self.file_path(&row);
        fs::rename(&upload.path, &path).map_err(|_| CoreError::FileUnavailable)?;
        let saved = self.storage.atomically(|| {
            for key in &people {
                let id = match group {
                    Some(_) => random_id().map_err(|_| E2eeError::Randomness)?,
                    None => upload.id,
                };
                self.storage.add_file(&FileRow {
                    contact: key.as_bytes().to_vec(),
                    message_id: id.to_vec(),
                    ..row.clone()
                })?;
                let draft = Draft {
                    file: Some(id),
                    group,
                    ..Draft::default()
                };
                self.queue(key.as_bytes(), &offer, &draft, now)?;
            }
            Ok::<_, CoreError>(())
        });
        if let Err(error) = saved {
            let _ = fs::remove_file(path);
            return Err(error);
        }
        Ok(people)
    }

    fn note(&self, contact: &[u8], file: &Id, note: FileNote) -> Result<(), CoreError> {
        let draft = Draft {
            note: true,
            ..Draft::default()
        };
        let content = Content::FileNote { file: *file, note };
        self.queue(contact, &content.encode(), &draft, now_ms())
    }

    /// Checks an offer that arrived. Returns what to store, or nothing if it
    /// makes no sense.
    pub(crate) fn receive_file(
        &self,
        contact: &[u8],
        id: &Id,
        shared: Option<&Id>,
        offer: File,
    ) -> Result<Option<File>, CoreError> {
        if offer.size == 0 || offer.size > MAX_FILE_BYTES {
            return Ok(None);
        }
        if self.storage.open_offers(contact)? >= MAX_OPEN_OFFERS {
            return Err(CoreError::Later);
        }
        let offer = File {
            name: safe_name(&offer.name),
            ..offer
        };
        let warned = warning(&offer.name, &[]).unwrap_or_default();
        let lower = offer.name.to_lowercase();
        let automatic = shared.is_none()
            && warned.is_empty()
            && offer.size <= AUTO_BYTES
            && AUTO_ENDINGS.iter().any(|ending| lower.ends_with(ending))
            && self.auto_download()?
            && PublicKey::from_bytes(contact).is_some_and(|key| self.is_added(&key).unwrap_or(false))
            && self.check_room(offer.size).is_ok();
        self.storage.add_file(&FileRow {
            contact: contact.to_vec(),
            outgoing: false,
            message_id: id.to_vec(),
            shared: shared.map(|shared| shared.to_vec()),
            size: offer.size,
            state: if automatic { GETTING } else { OFFERED }.into(),
            warning: warned.into(),
            created_at_ms: now_ms(),
        })?;
        Ok(Some(offer))
    }

    /// The other device says what became of a file.
    pub(crate) fn receive_note(
        &self,
        contact: &[u8],
        id: &Id,
        note: FileNote,
    ) -> Result<(), CoreError> {
        let outgoing = note != FileNote::Cancelled;
        let Some(row) = self.storage.file(contact, outgoing, id)? else {
            return Ok(());
        };
        let state = match note {
            FileNote::Received if row.state == OFFERED => RECEIVED,
            FileNote::Declined if row.state == OFFERED => DECLINED,
            FileNote::Cancelled
                if [OFFERED, GETTING, PAUSED, NO_SPACE].contains(&row.state.as_str()) =>
            {
                GONE
            }
            _ => return Ok(()),
        };
        Ok(self.storage.set_file(&row, state)?)
    }

    /// `accept`, `pause` or `stop`. Stopping declines or cancels.
    pub(crate) fn answer_file(
        &self,
        contact: &PublicKey,
        id: &Id,
        outgoing: bool,
        answer: &str,
    ) -> Result<(), CoreError> {
        let key = contact.as_bytes();
        let row = self
            .storage
            .file(key, outgoing, id)?
            .ok_or(CoreError::FileUnavailable)?;
        let state = match (outgoing, answer, row.state.as_str()) {
            (false, "accept", OFFERED | PAUSED | NO_SPACE | FAILED) => {
                let kept = row.state == PAUSED || row.state == NO_SPACE;
                // What was set aside before is already counted.
                self.check_room(if kept { 0 } else { row.size })?;
                GETTING
            }
            (false, "pause", GETTING) => PAUSED,
            (false, "stop", OFFERED | GETTING | PAUSED | NO_SPACE | FAILED) => DECLINED,
            (true, "stop", OFFERED) => CANCELLED,
            _ => return Err(CoreError::FileUnavailable),
        };
        self.storage.atomically(|| {
            self.storage.set_file(&row, state)?;
            match state {
                DECLINED => self.note(key, id, FileNote::Declined),
                CANCELLED => self.cancel(&row),
                _ => Ok(()),
            }
        })?;
        self.tidy_files()
    }

    /// Takes an offer back, whether or not it arrived.
    fn cancel(&self, row: &FileRow) -> Result<(), CoreError> {
        let id = Id::try_from(row.message_id.as_slice()).map_err(|_| E2eeError::Damaged)?;
        if let Some(message) = self.storage.message(&row.contact, true, &id)?
            && message.state != "delivered"
        {
            self.give_up(&message)?;
        }
        self.note(&row.contact, &id, FileNote::Cancelled)
    }

    /// Ends every file with a contact, because the conversation is deleted.
    pub(crate) fn end_files(&self, contact: &[u8]) -> Result<(), CoreError> {
        for row in self.storage.files_with(contact)? {
            if row.shared.is_none() {
                self.say_ended(&row)?;
                self.storage.forget_file(&row)?;
            }
        }
        Ok(())
    }

    /// The group's messages are deleted, so its files are too.
    pub(crate) fn forget_group_files(&self, group: &Id) -> Result<(), CoreError> {
        for row in self.storage.group_files(group)? {
            self.say_ended(&row)?;
            self.storage.forget_file(&row)?;
        }
        Ok(())
    }

    /// Takes back our offers to those who are no longer in the group.
    pub(crate) fn stop_group_files(
        &self,
        group: &Id,
        is_in: impl Fn(&[u8]) -> bool,
    ) -> Result<(), CoreError> {
        for row in self.storage.group_files(group)? {
            if row.outgoing && !is_in(&row.contact) {
                self.take_back(&row)?;
            }
        }
        Ok(())
    }

    fn take_back(&self, row: &FileRow) -> Result<(), CoreError> {
        if row.state == OFFERED {
            self.storage.set_file(row, CANCELLED)?;
            self.cancel(row)?;
        }
        Ok(())
    }

    /// Takes back a file that we offered in a group. Returns who to tell.
    pub(crate) fn stop_group_file(&self, shared: &Id) -> Result<Vec<PublicKey>, CoreError> {
        let rows = self.storage.shared_files(shared)?;
        self.storage
            .atomically(|| rows.iter().try_for_each(|row| self.take_back(row)))?;
        self.tidy_files()?;
        let people = rows.iter().filter(|row| row.state == OFFERED);
        Ok(people
            .filter_map(|row| PublicKey::from_bytes(&row.contact))
            .collect())
    }

    /// Whether the file of a message, or any copy of it, is not finished.
    pub(crate) fn is_open(&self, message: &MessageRow) -> Result<bool, CoreError> {
        let rows = match &message.group_message {
            Some(shared) if message.outgoing => self.storage.shared_files(shared)?,
            _ => self
                .storage
                .file(&message.contact, message.outgoing, &message.message_id)?
                .into_iter()
                .collect(),
        };
        let open = [OFFERED, GETTING, PAUSED, NO_SPACE];
        Ok(rows.iter().any(|row| open.contains(&row.state.as_str())))
    }

    /// The same for one file, because its message is deleted.
    pub(crate) fn end_file(
        &self,
        contact: &[u8],
        outgoing: bool,
        id: &Id,
    ) -> Result<(), CoreError> {
        if let Some(row) = self.storage.file(contact, outgoing, id)? {
            self.say_ended(&row)?;
            self.storage.forget_file(&row)?;
        }
        Ok(())
    }

    /// Tells the other device, unless the file was finished.
    fn say_ended(&self, row: &FileRow) -> Result<(), CoreError> {
        let id = Id::try_from(row.message_id.as_slice()).map_err(|_| E2eeError::Damaged)?;
        match (row.outgoing, row.state.as_str()) {
            (true, OFFERED) => self.cancel(row),
            (false, OFFERED | GETTING | PAUSED | NO_SPACE) => {
                self.note(&row.contact, &id, FileNote::Declined)
            }
            _ => Ok(()),
        }
    }

    /// The offer could not be delivered, so nobody will ask for the file.
    pub(crate) fn offer_failed(&self, message: &MessageRow) -> Result<(), CoreError> {
        if message.file
            && let Some(row) =
                self.storage
                    .file(&message.contact, message.outgoing, &message.message_id)?
            && row.state == OFFERED
        {
            self.storage.set_file(&row, CANCELLED)?;
        }
        Ok(())
    }

    fn read_offer(&self, message: &MessageRow) -> Result<File, CoreError> {
        let place = message_place(&message.contact, message.outgoing, &message.message_id);
        let plain = self.unlocked()?.vault.open(&place, &message.sealed)?;
        match Content::decode(&plain) {
            Some(Content::File(file) | Content::GroupFile { file, .. }) => Ok(file),
            _ => Err(E2eeError::Damaged.into()),
        }
    }

    pub(crate) fn file_name(&self, message: &MessageRow) -> Result<String, CoreError> {
        Ok(self.read_offer(message)?.name)
    }

    pub(crate) fn file_info(&self, message: &MessageRow) -> Result<Option<FileInfo>, CoreError> {
        if !message.file {
            return Ok(None);
        }
        let row = self
            .storage
            .file(&message.contact, message.outgoing, &message.message_id)?;
        row.map(|row| self.info(row)).transpose()
    }

    /// One answer for all copies of a file that we offered in a group.
    pub(crate) fn shared_info(&self, shared: &[u8]) -> Result<Option<FileInfo>, CoreError> {
        let rows = self.storage.shared_files(shared)?;
        let mut files = rows
            .into_iter()
            .map(|row| self.info(row))
            .collect::<Result<Vec<_>, _>>()?;
        let order = [CANCELLED, DECLINED, RECEIVED, OFFERED];
        files.sort_by_key(|file| {
            let place = order.iter().position(|state| *state == file.state);
            (place, file.done)
        });
        Ok(files.pop())
    }

    fn info(&self, row: FileRow) -> Result<FileInfo, CoreError> {
        let done = match (row.outgoing, row.state.as_str()) {
            (_, RECEIVED) => row.size,
            (true, _) => Id::try_from(row.message_id.as_slice())
                .ok()
                .and_then(|id| self.served.borrow().get(&id).copied())
                .unwrap_or(0),
            (false, GETTING | PAUSED | NO_SPACE) => {
                let path = self.file_path(&row);
                let here = fs::metadata(path).map_or(0, |meta| meta.len());
                (here / SEALED_BYTES * PIECE_BYTES as u64).min(row.size)
            }
            _ => 0,
        };
        Ok(FileInfo {
            size: row.size,
            done,
            warning: ["program", "mismatch"]
                .into_iter()
                .find(|warning| *warning == row.warning),
            needs_wifi: row.size > MAX_BLUETOOTH_BYTES,
            state: row.state,
        })
    }

    /// The next file to fetch from a linked contact.
    pub(crate) fn next_file(
        &self,
        peer: &Peer,
        bluetooth: bool,
    ) -> Result<Option<Getting>, CoreError> {
        if !self.is_added(&peer.key)? {
            return Ok(None);
        }
        let contact = peer.key.as_bytes();
        let rows = self.storage.files_with(contact)?;
        let Some(row) = rows.iter().find(|row| {
            !row.outgoing && row.state == GETTING && !(bluetooth && row.size > MAX_BLUETOOTH_BYTES)
        }) else {
            return Ok(None);
        };
        let id = Id::try_from(row.message_id.as_slice()).map_err(|_| E2eeError::Damaged)?;
        let message = self.storage.message(contact, false, &id)?;
        let offer = self.read_offer(&message.ok_or(CoreError::FileUnavailable)?)?;
        match self.open_partial(row) {
            Ok((file, next)) => {
                let window = if bluetooth { WINDOW_BLUETOOTH } else { WINDOW };
                Ok(Some(Getting {
                    id,
                    sealed_for: sealed_for(row)?,
                    vault: Vault::new(&offer.key),
                    file,
                    size: row.size,
                    next,
                    asked: next,
                    window,
                    part: Vec::new(),
                    at: Instant::now(),
                }))
            }
            Err(_) => {
                self.storage.set_file(row, NO_SPACE)?;
                Ok(None)
            }
        }
    }

    /// Opens what is already here, without a piece that was cut off.
    fn open_partial(&self, row: &FileRow) -> std::io::Result<(DiskFile, u64)> {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.file_path(row))?;
        // If all of it seems to be here, the app stopped before it was checked.
        // The last piece is then fetched again, and its arrival starts the check.
        let next = (file.metadata()?.len() / SEALED_BYTES).min(pieces(row.size) - 1);
        file.set_len(next * SEALED_BYTES)?;
        file.seek(SeekFrom::End(0))?;
        Ok((file, next))
    }

    /// Receiving stopped because of `error`.
    pub(crate) fn file_stopped(
        &self,
        peer: &Peer,
        id: &Id,
        error: &CoreError,
    ) -> Result<(), CoreError> {
        let state = match error {
            CoreError::NoSpace => NO_SPACE,
            _ => FAILED,
        };
        self.end_getting(peer, id, state)
    }

    pub(crate) fn is_getting(&self, peer: &Peer, id: &Id) -> Result<bool, CoreError> {
        let row = self.storage.file(peer.key.as_bytes(), false, id)?;
        Ok(row.is_some_and(|row| row.state == GETTING))
    }

    /// The person blocked this contact: nothing goes either way any more.
    pub(crate) fn stop_files(&self, contact: &[u8]) -> Result<(), CoreError> {
        for row in self.storage.files_with(contact)? {
            match (row.outgoing, row.state.as_str()) {
                (true, OFFERED) => self.storage.set_file(&row, CANCELLED)?,
                (false, GETTING) => self.storage.set_file(&row, PAUSED)?,
                _ => {}
            }
        }
        Ok(())
    }

    pub(crate) fn file_gone(&self, peer: &Peer, id: &Id) -> Result<(), CoreError> {
        self.end_getting(peer, id, GONE)
    }

    fn end_getting(&self, peer: &Peer, id: &Id, state: &str) -> Result<(), CoreError> {
        if let Some(row) = self.storage.file(peer.key.as_bytes(), false, id)?
            && row.state == GETTING
        {
            self.storage.set_file(&row, state)?;
            self.tidy_files()?;
        }
        Ok(())
    }

    /// For checking or saving. Only received files can be saved.
    pub(crate) fn stored_file(
        &self,
        contact: &PublicKey,
        id: &Id,
        to_save: bool,
    ) -> Result<Stored, CoreError> {
        let contact = contact.as_bytes();
        let wanted = if to_save { RECEIVED } else { GETTING };
        let row = self.storage.file(contact, false, id)?;
        let message = self.storage.message(contact, false, id)?;
        let (Some(row), Some(message)) = (row.filter(|row| row.state == wanted), message) else {
            return Err(CoreError::FileUnavailable);
        };
        let file = self.read_offer(&message)?;
        Ok(Stored {
            id: *id,
            sealed_for: sealed_for(&row)?,
            name: file.name.clone(),
            file,
            path: self.file_path(&row),
        })
    }

    /// Records the result of a check. Tells the sender if the file is good.
    pub(crate) fn file_checked(
        &self,
        peer: &Peer,
        stored: &Stored,
        result: &Result<Checked, CoreError>,
    ) -> Result<(), CoreError> {
        let contact = peer.key.as_bytes();
        let Some(row) = self.storage.file(contact, false, &stored.id)? else {
            return Ok(());
        };
        // It may have been stopped, or begun again, during the check.
        let whole = fs::metadata(&stored.path)
            .is_ok_and(|meta| meta.len() == sealed_size(stored.file.size));
        if row.state != GETTING || !whole {
            return Ok(());
        }
        match result {
            Ok(Checked::Good) => {
                let start = self.file_start(stored)?;
                let warning = warning(&stored.file.name, &start).unwrap_or_default();
                self.storage.atomically(|| {
                    self.storage.set_file(&row, RECEIVED)?;
                    self.storage.set_file_warning(&row, warning)?;
                    self.note(contact, &stored.id, FileNote::Received)
                })
            }
            Ok(Checked::Broken(index)) => OpenOptions::new()
                .write(true)
                .open(&stored.path)
                .and_then(|file| file.set_len(index * SEALED_BYTES))
                .map_err(|_| CoreError::FileUnavailable),
            Ok(Checked::Wrong) | Err(_) => {
                self.storage.set_file(&row, FAILED)?;
                self.tidy_files()
            }
        }
    }

    fn file_start(&self, stored: &Stored) -> Result<Vec<u8>, CoreError> {
        let mut sealed = Vec::new();
        DiskFile::open(&stored.path)
            .and_then(|file| file.take(SEALED_BYTES).read_to_end(&mut sealed))
            .map_err(|_| CoreError::FileUnavailable)?;
        let plain =
            Vault::new(&stored.file.key).open(&piece_place(&stored.sealed_for, 0), &sealed)?;
        Ok(plain[..plain.len().min(16)].to_vec())
    }

    /// The pieces that a contact asks for.
    pub(crate) fn serve_file(
        &self,
        peer: &Peer,
        id: &Id,
        first: u64,
        count: u32,
    ) -> Result<Vec<Packet>, CoreError> {
        let contact = peer.key.as_bytes();
        let row = self.storage.file(contact, true, id)?;
        let Some(row) = row.filter(|row| row.state == OFFERED) else {
            return Ok(vec![Packet::FileGone(*id)]);
        };
        if first >= pieces(row.size) || !self.is_added(&peer.key)? {
            return Ok(Vec::new());
        }
        let read = |path: &Path| {
            let mut file = DiskFile::open(path)?;
            file.seek(SeekFrom::Start(first * SEALED_BYTES))?;
            let mut packets = Vec::new();
            let last = pieces(row.size).min(first + u64::from(count).min(WINDOW));
            for index in first..last {
                let mut data = Vec::with_capacity(SEALED_BYTES as usize);
                (&mut file).take(SEALED_BYTES).read_to_end(&mut data)?;
                packets.push(Packet::FilePiece {
                    file: *id,
                    index,
                    offset: 0,
                    data,
                });
            }
            Ok::<_, std::io::Error>(packets)
        };
        let Ok(packets) = read(&self.file_path(&row)) else {
            // Our own copy is lost, so this can never end well.
            self.storage.set_file(&row, CANCELLED)?;
            return Ok(vec![Packet::FileGone(*id)]);
        };
        self.served
            .borrow_mut()
            .insert(*id, (first * PIECE_BYTES as u64).min(row.size));
        Ok(packets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_others_cannot_do_harm() {
        for (given, safe) in [
            ("photo.jpg", "photo.jpg"),
            ("नमस्ते é.pdf", "नमस्ते é.pdf"),
            ("../../etc/passwd", "passwd"),
            ("C:\\Windows\\evil.exe", "evil.exe"),
            ("a/b\\", "file"),
            ("", "file"),
            ("...", "file"),
            (".hidden", "hidden"),
            ("CON", "_CON"),
            ("nul.txt", "_nul.txt"),
            ("com1.tar.gz", "_com1.tar.gz"),
            ("LPT¹.txt", "_LPT¹.txt"),
            ("common.txt", "common.txt"),
            ("a:b.txt", "a_b.txt"),
            ("x.txt. . ", "x.txt"),
            ("tab\tand\nline.txt", "tabandline.txt"),
            // Shown by some systems as "annexe.txt".
            ("ann\u{202e}txt.exe", "anntxt.exe"),
            ("a\u{2215}b\u{ff0f}c.txt", "a_b_c.txt"),
        ] {
            assert_eq!(safe_name(given), safe, "{given:?}");
            assert_eq!(safe_name(safe), safe, "stays the same");
        }
        let long = safe_name(&format!("{}.pdf", "é".repeat(500)));
        assert_eq!(long.chars().count(), MAX_NAME_CHARS);
        assert!(long.ends_with(".pdf"));
    }

    #[test]
    fn programs_and_wrong_endings_are_noticed() {
        assert_eq!(warning("setup.EXE", &[]), Some("program"));
        assert_eq!(warning("photo.jpg.exe", &[]), Some("program"));
        assert_eq!(warning("page.html", &[]), Some("program"));
        assert_eq!(warning("photo.jpg", &[]), None);
        assert_eq!(warning("photo.jpg", b"\xff\xd8\xff\xe0"), None);
        assert_eq!(warning("photo.jpg", b"MZ\x90"), Some("program"));
        assert_eq!(warning("photo.jpg", b"hello"), Some("mismatch"));
        assert_eq!(warning("notes.txt", b"hello"), None);
        assert_eq!(warning("no ending", b"hello"), None);
    }

    #[test]
    fn sizes_add_up() {
        let piece = PIECE_BYTES as u64;
        assert_eq!((pieces(1), pieces(piece), pieces(piece + 1)), (1, 1, 2));
        assert_eq!(sealed_size(piece + 1), piece + 1 + 80);
    }
}
