//! Small groups (ADR-0031). The person who made a group decides who is in it.
//! There is no group key: each message goes to every member separately, with the
//! same encryption and receipts as any other message. So someone who is removed
//! gets nothing more, without any change of keys.

use std::collections::HashSet;

use finalhope_domain::DeliveryState;
use finalhope_e2ee::E2eeError;
use finalhope_identity::PublicKey;
use finalhope_protocol::{
    Id,
    packet::{Content, Group as GroupState, Member},
    random_id,
};
use finalhope_storage::GroupRow;
use finalhope_username::Username;
use serde::Serialize;

use crate::{
    Core, CoreError, Session,
    files::FileInfo,
    messaging::{ADDED, Draft, MAX_TEXT_CHARS, News, hex, is_finished},
    now_ms,
};

const MAX_MEMBERS: usize = 32;
const MAX_NAME_CHARS: usize = 40;
const MAX_GROUPS: usize = 200;
/// One person can't fill the list with invitations.
const MAX_GROUPS_FROM_ONE: usize = 20;
/// Messages shown. Each can have one row for every member.
pub(crate) const SHOWN_MESSAGES: u32 = 200;

const INVITED: &str = "invited";
/// We accepted, and the owner has not confirmed it yet.
const JOINING: &str = "joining";
const MEMBER: &str = "member";
const LEFT: &str = "left";
const REMOVED: &str = "removed";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GroupMember {
    pub id: String,
    pub username: String,
    pub joined: bool,
    pub owner: bool,
    pub ourselves: bool,
    /// Messages only go to members who are contacts.
    pub contact: bool,
    pub short_code: String,
    /// Their animated picture, if they are a contact who chose one.
    pub picture: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub status: String,
    /// We made it.
    pub owned: bool,
    pub owner: String,
    pub members: Vec<GroupMember>,
    pub unread: u32,
    /// New messages don't make a notification.
    pub muted: bool,
    pub last_text: Option<String>,
    pub last_at_ms: i64,
}

/// How far a message has come to one member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Copy {
    pub username: String,
    pub state: String,
    /// What became of the file there.
    pub file: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GroupMessage {
    pub id: String,
    pub outgoing: bool,
    /// Who wrote it, or who got the first copy.
    pub contact: String,
    pub username: String,
    /// Its text, or the name of its file.
    pub text: String,
    pub created_at_ms: i64,
    pub file: Option<FileInfo>,
    /// For messages we sent: one entry for each person it went to.
    pub copies: Vec<Copy>,
}

pub(crate) fn parse_group(text: &str) -> Result<Id, CoreError> {
    if text.len() != 32 || !text.is_ascii() {
        return Err(CoreError::UnknownGroup);
    }
    let mut id = [0; 16];
    for (n, byte) in id.iter_mut().enumerate() {
        *byte =
            u8::from_str_radix(&text[n * 2..n * 2 + 2], 16).map_err(|_| CoreError::UnknownGroup)?;
    }
    Ok(id)
}

/// A name that can't hide or reorder other text on the screen.
fn group_name(name: &str) -> Result<String, CoreError> {
    let name = name.trim();
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let length = name.chars().count();
    if length == 0 || length > MAX_NAME_CHARS || name.chars().any(hidden) {
        return Err(CoreError::BadGroupName);
    }
    Ok(name.to_owned())
}

fn place(id: &[u8]) -> Vec<u8> {
    [b"group", id].concat()
}

fn find<'a>(state: &'a GroupState, key: &PublicKey) -> Option<&'a Member> {
    state.members.iter().find(|member| member.key == *key)
}

impl Core {
    fn open_group(&self, row: &GroupRow) -> Result<GroupState, CoreError> {
        let plain = self.unlocked()?.vault.open(&place(&row.id), &row.sealed)?;
        match Content::decode(&plain) {
            Some(Content::Group(state)) => Ok(state),
            _ => Err(E2eeError::Damaged.into()),
        }
    }

    fn save_group(
        &self,
        state: &GroupState,
        owner: &PublicKey,
        status: &str,
        since: i64,
    ) -> Result<(), CoreError> {
        let plain = Content::Group(state.clone()).encode();
        Ok(self.storage.save_group(&GroupRow {
            id: state.id.to_vec(),
            owner: owner.as_bytes().to_vec(),
            epoch: i64::try_from(state.epoch).map_err(|_| CoreError::NotAllowed)?,
            status: status.into(),
            since,
            sealed: self.unlocked()?.vault.seal(&place(&state.id), &plain)?,
            created_at_ms: now_ms(),
        })?)
    }

    fn known_group(&self, id: &Id) -> Result<(GroupRow, GroupState), CoreError> {
        let row = self.storage.group(id)?.ok_or(CoreError::UnknownGroup)?;
        let state = self.open_group(&row)?;
        Ok((row, state))
    }

    /// A group that only we can change.
    fn own_group(&self, id: &Id) -> Result<GroupState, CoreError> {
        let (row, state) = self.known_group(id)?;
        if row.owner != self.our_key()?.as_bytes() || row.status != MEMBER {
            return Err(CoreError::NotAllowed);
        }
        Ok(state)
    }

    /// Sends something about a group that is not shown as a message.
    fn notice(&self, to: &PublicKey, group: &Id, content: Content) -> Result<(), CoreError> {
        let draft = Draft {
            group: Some((*group, None)),
            ..Draft::default()
        };
        self.queue(to.as_bytes(), &content.encode(), &draft, now_ms())
    }

    /// Tells everyone in the group, and those in `also`, who is in it now.
    fn publish(&self, state: &GroupState, also: &[PublicKey]) -> Result<Vec<PublicKey>, CoreError> {
        let ours = self.our_key()?;
        let mut told = Vec::new();
        for key in state.members.iter().map(|member| &member.key).chain(also) {
            if *key != ours && self.is_added(key)? {
                self.notice(key, &state.id, Content::Group(state_for(state, key)))?;
                told.push(*key);
            }
        }
        Ok(told)
    }

    /// Returns the ID, and who should be told.
    pub(crate) fn create_group(
        &self,
        name: &str,
        people: &[PublicKey],
    ) -> Result<(Id, Vec<PublicKey>), CoreError> {
        let Session::Ready { profile } = self.session() else {
            return Err(CoreError::NotReady);
        };
        let name = group_name(name)?;
        if self.storage.groups()?.len() >= MAX_GROUPS {
            return Err(CoreError::GroupFull);
        }
        let ours = self.our_key()?;
        let mut state = GroupState {
            id: random_id().map_err(|_| E2eeError::Randomness)?,
            epoch: 1,
            name,
            members: vec![Member {
                key: ours,
                username: profile.username.clone(),
                joined: true,
                since: 1,
            }],
        };
        for key in people {
            self.add_member(&mut state, key)?;
        }
        self.storage.atomically(|| {
            self.save_group(&state, &ours, MEMBER, 1)?;
            Ok((state.id, self.publish(&state, &[])?))
        })
    }

    fn add_member(&self, state: &mut GroupState, key: &PublicKey) -> Result<(), CoreError> {
        let contact = self.known(key)?;
        if contact.relationship != ADDED {
            return Err(CoreError::UnknownContact);
        }
        if find(state, key).is_some() {
            return Ok(());
        }
        if state.members.len() >= MAX_MEMBERS {
            return Err(CoreError::GroupFull);
        }
        state.members.push(Member {
            key: *key,
            username: contact.username,
            joined: false,
            since: state.epoch,
        });
        Ok(())
    }

    pub(crate) fn invite(&self, id: &Id, key: &PublicKey) -> Result<Vec<PublicKey>, CoreError> {
        let mut state = self.own_group(id)?;
        if find(&state, key).is_some() {
            return Ok(Vec::new());
        }
        state.epoch += 1;
        self.add_member(&mut state, key)?;
        self.storage.atomically(|| {
            self.save_group(&state, &self.our_key()?, MEMBER, 1)?;
            self.publish(&state, &[])
        })
    }

    pub(crate) fn remove(&self, id: &Id, key: &PublicKey) -> Result<Vec<PublicKey>, CoreError> {
        let state = self.own_group(id)?;
        if *key == self.our_key()? {
            return Err(CoreError::NotAllowed);
        }
        if find(&state, key).is_none() {
            return Ok(Vec::new());
        }
        let told = self
            .storage
            .atomically(|| self.drop_member(state, key, &[*key]))?;
        self.tidy_files()?;
        Ok(told)
    }

    fn drop_member(
        &self,
        mut state: GroupState,
        key: &PublicKey,
        also: &[PublicKey],
    ) -> Result<Vec<PublicKey>, CoreError> {
        state.epoch += 1;
        state.members.retain(|member| member.key != *key);
        self.save_group(&state, &self.our_key()?, MEMBER, 1)?;
        self.stop_sending(&state)?;
        self.publish(&state, also)
    }

    /// Messages that still wait for someone who is no longer in the group.
    fn stop_sending(&self, state: &GroupState) -> Result<(), CoreError> {
        let joined: HashSet<&[u8]> = state
            .members
            .iter()
            .filter(|member| member.joined)
            .map(|member| member.key.as_bytes().as_slice())
            .collect();
        for row in self.storage.unfinished(None)? {
            if row.group_id.as_deref() == Some(state.id.as_slice())
                && !row.hidden
                && !joined.contains(row.contact.as_slice())
            {
                self.give_up(&row)?;
            }
        }
        self.stop_group_files(&state.id, |contact| joined.contains(contact))
    }

    /// Accepts an invitation, or declines it or leaves. When the owner leaves,
    /// the group is closed for everyone.
    pub(crate) fn answer_group(&self, id: &Id, join: bool) -> Result<Vec<PublicKey>, CoreError> {
        let (row, mut state) = self.known_group(id)?;
        let ours = self.our_key()?;
        let owner = PublicKey::from_bytes(&row.owner).ok_or(CoreError::UnknownGroup)?;
        let status = match (row.status.as_str(), join) {
            (INVITED, true) => JOINING,
            (INVITED | JOINING | MEMBER, false) => LEFT,
            _ => return Err(CoreError::NotAllowed),
        };
        let told = self.storage.atomically(|| {
            if owner == ours {
                let everyone: Vec<_> = state.members.drain(..).map(|member| member.key).collect();
                state.epoch += 1;
                self.save_group(&state, &ours, LEFT, 1)?;
                self.stop_sending(&state)?;
                return self.publish(&state, &everyone);
            }
            self.save_group(&state, &owner, status, row.since)?;
            if !join {
                state.members.clear();
                self.stop_sending(&state)?;
            }
            let answer = Content::GroupAnswer {
                group: *id,
                since: row.since.unsigned_abs(),
                joined: join,
            };
            self.notice(&owner, id, answer)?;
            Ok::<_, CoreError>(vec![owner])
        })?;
        self.tidy_files()?;
        Ok(told)
    }

    pub(crate) fn queue_group_text(
        &self,
        id: &Id,
        text: &str,
    ) -> Result<Vec<PublicKey>, CoreError> {
        if text.trim().is_empty() {
            return Err(CoreError::TextEmpty);
        }
        if text.chars().count() > MAX_TEXT_CHARS {
            return Err(CoreError::TextTooLong);
        }
        let (epoch, people) = self.group_receivers(id)?;
        let message = random_id().map_err(|_| E2eeError::Randomness)?;
        let content = Content::GroupText {
            group: *id,
            message,
            epoch,
            text: text.to_owned(),
        }
        .encode();
        let draft = Draft {
            group: Some((*id, Some(message))),
            ..Draft::default()
        };
        let now = now_ms();
        self.storage.atomically(|| {
            for key in &people {
                self.queue(key.as_bytes(), &content, &draft, now)?;
            }
            Ok::<_, CoreError>(())
        })?;
        Ok(people)
    }

    /// The newest epoch of a group, and everyone who gets what we send to it.
    pub(crate) fn group_receivers(&self, id: &Id) -> Result<(u64, Vec<PublicKey>), CoreError> {
        let (row, state) = self.known_group(id)?;
        if row.status != MEMBER {
            return Err(CoreError::NotAllowed);
        }
        let ours = self.our_key()?;
        let mut people = Vec::new();
        for member in &state.members {
            if member.joined && member.key != ours && self.is_added(&member.key)? {
                people.push(member.key);
            }
        }
        if people.is_empty() {
            return Err(CoreError::GroupEmpty);
        }
        Ok((state.epoch, people))
    }

    /// Whether a contact may write to a group now. `epoch` is the newest state
    /// of it that they know.
    pub(crate) fn may_write(
        &self,
        sender: &PublicKey,
        group: &Id,
        epoch: u64,
    ) -> Result<News, CoreError> {
        let row = self.storage.group(group)?.ok_or(CoreError::NotAllowed)?;
        if row.status == JOINING {
            return Err(CoreError::Later);
        }
        let state = self.open_group(&row)?;
        let joined = find(&state, sender).is_some_and(|member| member.joined);
        match (row.status.as_str(), joined) {
            (MEMBER, true) => Ok(News::Message),
            (MEMBER, false) if epoch > state.epoch => Err(CoreError::Later),
            _ => Err(CoreError::NotAllowed),
        }
    }

    pub(crate) fn name_of_group(&self, id: &[u8]) -> Result<String, CoreError> {
        let row = self.storage.group(id)?;
        row.map_or(Ok(String::new()), |row| Ok(self.open_group(&row)?.name))
    }

    /// Something about a group from a contact. `Later` asks the sender to try
    /// again, because we may not have heard yet what they know.
    pub(crate) fn receive_group(
        &self,
        sender: &PublicKey,
        content: &Content,
    ) -> Result<(Option<News>, Vec<PublicKey>), CoreError> {
        match content {
            Content::Group(state) => Ok((self.receive_state(sender, state)?, Vec::new())),
            Content::GroupAnswer {
                group,
                since,
                joined,
            } => Ok((None, self.receive_answer(sender, group, *since, *joined)?)),
            Content::GroupText {
                group, epoch, text, ..
            } => {
                if text.trim().is_empty() || text.chars().count() > MAX_TEXT_CHARS {
                    return Err(CoreError::NotAllowed);
                }
                Ok((Some(self.may_write(sender, group, *epoch)?), Vec::new()))
            }
            _ => Err(CoreError::NotAllowed),
        }
    }

    fn receive_state(
        &self,
        sender: &PublicKey,
        state: &GroupState,
    ) -> Result<Option<News>, CoreError> {
        let mut state = state.clone();
        state.name = group_name(&state.name).map_err(|_| CoreError::NotAllowed)?;
        let epoch = i64::try_from(state.epoch).map_err(|_| CoreError::NotAllowed)?;
        let mut seen = HashSet::new();
        for member in &mut state.members {
            let name = Username::parse(&member.username).map_err(|_| CoreError::NotAllowed)?;
            member.username = name.as_str().to_owned();
            if member.since > state.epoch || !seen.insert(member.key.as_bytes().to_vec()) {
                return Err(CoreError::NotAllowed);
            }
        }
        let has_owner = find(&state, sender).is_some_and(|member| member.joined);
        if state.members.len() > MAX_MEMBERS || !(state.members.is_empty() || has_owner) {
            return Err(CoreError::NotAllowed);
        }
        let ours = find(&state, &self.our_key()?).map(|member| {
            let since = i64::try_from(member.since).unwrap_or(i64::MAX);
            (member.joined, since)
        });
        let (status, since, news) = match (self.storage.group(&state.id)?, ours) {
            (Some(row), _) if row.owner != sender.as_bytes() => return Err(CoreError::NotAllowed),
            (Some(row), _) if epoch <= row.epoch => return Ok(None),
            (None, None) => return Ok(None),
            (None, Some((_, since))) => {
                let groups = self.storage.groups()?;
                let from_one = groups.iter().filter(|row| row.owner == sender.as_bytes());
                if groups.len() >= MAX_GROUPS || from_one.count() >= MAX_GROUPS_FROM_ONE {
                    return Err(CoreError::NotAllowed);
                }
                (INVITED.to_owned(), since, Some(News::Message))
            }
            (Some(row), None) if row.status == LEFT => (row.status, row.since, None),
            (Some(row), None) => (REMOVED.to_owned(), row.since, None),
            // A new invitation must be accepted again.
            (Some(row), Some((_, since))) if since > row.since => {
                (INVITED.to_owned(), since, Some(News::Message))
            }
            (Some(row), Some((true, _))) if row.status == JOINING => {
                (MEMBER.to_owned(), row.since, None)
            }
            (Some(row), Some(_)) => (row.status, row.since, None),
        };
        self.save_group(&state, sender, &status, since)?;
        self.stop_sending(&state)?;
        Ok(news)
    }

    /// Answers to an older invitation, or to a closed group, change nothing.
    fn receive_answer(
        &self,
        sender: &PublicKey,
        group: &Id,
        since: u64,
        joined: bool,
    ) -> Result<Vec<PublicKey>, CoreError> {
        let Ok(mut state) = self.own_group(group) else {
            return Ok(Vec::new());
        };
        let member = state
            .members
            .iter_mut()
            .find(|member| member.key == *sender && member.since == since);
        let Some(member) = member else {
            return Ok(Vec::new());
        };
        if !joined {
            return self.drop_member(state, sender, &[]);
        }
        if member.joined {
            return Ok(Vec::new());
        }
        member.joined = true;
        state.epoch += 1;
        self.save_group(&state, &self.our_key()?, MEMBER, 1)?;
        self.publish(&state, &[])
    }

    /// Says again what someone may have missed because it was not delivered in
    /// time. Called when they connect.
    pub(crate) fn repeat_notices(&self, key: &PublicKey) -> Result<(), CoreError> {
        use DeliveryState::{Cancelled, Expired, FailedPermanent};
        let ours = self.our_key()?;
        for row in self.storage.groups()? {
            let last = self.storage.group_notice_state(&row.id, key.as_bytes())?;
            let last = last.as_deref().and_then(DeliveryState::from_name);
            if !matches!(last, Some(Cancelled | Expired | FailedPermanent)) {
                continue;
            }
            let state = self.open_group(&row)?;
            let content = if row.owner == ours.as_bytes() {
                Content::Group(state_for(&state, key))
            } else if row.owner == key.as_bytes() && row.status != INVITED && row.status != REMOVED
            {
                Content::GroupAnswer {
                    group: state.id,
                    since: row.since.unsigned_abs(),
                    joined: row.status != LEFT,
                }
            } else {
                continue;
            };
            self.notice(key, &state.id, content)?;
        }
        Ok(())
    }

    pub(crate) fn groups(&self) -> Result<Vec<Group>, CoreError> {
        let Session::Ready { .. } = self.session() else {
            return Ok(Vec::new());
        };
        let ours = self.our_key()?;
        let contacts = self.storage.contacts()?;
        let mut list = Vec::new();
        for row in self.storage.groups()? {
            let state = self.open_group(&row)?;
            let contact = |key: &[u8]| contacts.iter().find(|c| c.public_key == key);
            let last = self.storage.group_messages(&row.id, 1)?.pop();
            list.push(Group {
                id: hex(&row.id),
                name: state.name,
                status: row.status,
                owned: row.owner == ours.as_bytes(),
                owner: contact(&row.owner).map_or_else(String::new, |c| c.username.clone()),
                members: state
                    .members
                    .iter()
                    .map(|member| {
                        let key = member.key.as_bytes();
                        let known = contact(key);
                        GroupMember {
                            id: hex(key),
                            // The name they use themselves, if we know it.
                            username: known
                                .map_or_else(|| member.username.clone(), |c| c.username.clone()),
                            joined: member.joined,
                            owner: row.owner == key,
                            ourselves: member.key == ours,
                            contact: known.is_some_and(|c| c.relationship == ADDED),
                            short_code: member.key.short_code(),
                            picture: if member.key == ours {
                                self.picture().unwrap_or(0)
                            } else {
                                self.their_picture(key).unwrap_or(0)
                            },
                        }
                    })
                    .collect(),
                unread: self.storage.group_unread(&row.id)?,
                muted: self.is_muted(&row.id)?,
                last_at_ms: last
                    .as_ref()
                    .map_or(row.created_at_ms, |last| last.created_at_ms),
                last_text: last.map(|last| self.read_text(&last)).transpose()?,
            });
        }
        list.sort_by_key(|group| std::cmp::Reverse(group.last_at_ms));
        Ok(list)
    }

    pub(crate) fn group_messages(
        &self,
        id: &Id,
        limit: u32,
    ) -> Result<Vec<GroupMessage>, CoreError> {
        let contacts = self.storage.contacts()?;
        let username = |key: &[u8]| {
            let contact = contacts.iter().find(|contact| contact.public_key == key);
            contact.map_or_else(String::new, |contact| contact.username.clone())
        };
        let mut list: Vec<GroupMessage> = Vec::new();
        for row in self.storage.group_messages(id, limit)? {
            let own_id = row.group_message.as_deref().unwrap_or(&row.message_id);
            let id = if row.outgoing {
                hex(own_id)
            } else {
                hex(&row.message_id)
            };
            let file = self.file_info(&row)?;
            let copy = Copy {
                username: username(&row.contact),
                state: row.state.clone(),
                file: file.as_ref().map(|file| file.state.clone()),
            };
            // The copies of one message are stored together.
            if let Some(last) = list.last_mut()
                && row.outgoing
                && last.outgoing
                && last.id == id
            {
                last.copies.push(copy);
                continue;
            }
            list.push(GroupMessage {
                id,
                outgoing: row.outgoing,
                contact: hex(&row.contact),
                username: username(&row.contact),
                text: self.read_text(&row)?,
                created_at_ms: row.created_at_ms,
                file: if row.file && row.outgoing {
                    self.shared_info(own_id)?
                } else {
                    file
                },
                copies: if row.outgoing { vec![copy] } else { Vec::new() },
            });
        }
        Ok(list)
    }

    /// Deletes one message, with all copies that went to others, on this device.
    pub(crate) fn delete_group_message(
        &self,
        group: &Id,
        id: &Id,
        outgoing: bool,
    ) -> Result<(), CoreError> {
        self.storage.atomically(|| {
            for row in self.storage.group_messages(group, u32::MAX)? {
                let its_id = match &row.group_message {
                    Some(message) if row.outgoing => message,
                    _ => &row.message_id,
                };
                if row.outgoing != outgoing || its_id != id {
                    continue;
                }
                if let (true, Ok(file)) = (row.file, Id::try_from(row.message_id.as_slice())) {
                    self.end_file(&row.contact, outgoing, &file)?;
                }
                if outgoing && !is_finished(&row) {
                    self.give_up(&row)?;
                }
                self.storage.delete_message(&row)?;
            }
            Ok::<_, CoreError>(())
        })?;
        self.tidy_files()
    }

    /// Deletes the messages of a group on this device only, and the group too if
    /// we are no longer in it.
    pub(crate) fn delete_group_messages(&self, id: &Id) -> Result<(), CoreError> {
        let row = self.storage.group(id)?.ok_or(CoreError::UnknownGroup)?;
        self.storage.atomically(|| {
            for message in self.storage.unfinished(None)? {
                if message.group_id.as_deref() == Some(id.as_slice()) && !message.hidden {
                    self.give_up(&message)?;
                }
            }
            self.forget_group_files(id)?;
            self.storage.delete_messages(None, Some(id))?;
            if row.status == LEFT || row.status == REMOVED {
                self.storage.delete_group(id)?;
            }
            Ok::<_, CoreError>(())
        })?;
        self.tidy_files()
    }

    pub(crate) fn mark_group_read(&self, id: &Id) -> Result<bool, CoreError> {
        Ok(self.storage.mark_group_read(id)?)
    }
}

/// Someone who is no longer in the group does not learn who still is.
fn state_for(state: &GroupState, key: &PublicKey) -> GroupState {
    let mut state = state.clone();
    if find(&state, key).is_none() {
        state.members.clear();
    }
    state
}
