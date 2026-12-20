//! Finding old messages. They are encrypted one by one on this device, so a
//! search opens them in turn, newest first.

use std::collections::HashSet;

use serde::Serialize;

use crate::{Core, CoreError, messaging::hex};

/// How many messages are opened before others get a turn.
const PAGE: u32 = 200;
const MAX_FOUND: usize = 100;
const MAX_WORDS_CHARS: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Found {
    /// The contact or group it belongs to.
    pub chat: String,
    /// The ID that `messages` or `group_messages` gives it.
    pub message: String,
    pub outgoing: bool,
    /// Its text, or the name of its file.
    pub text: String,
    pub created_at_ms: i64,
}

pub(crate) struct Search {
    words: String,
    /// Older messages than this one were not looked at yet.
    before: i64,
    /// Messages to groups have one copy for each member.
    seen: HashSet<Vec<u8>>,
    pub found: Vec<Found>,
}

impl Search {
    pub fn new(words: &str) -> Self {
        let words: String = words.trim().chars().take(MAX_WORDS_CHARS).collect();
        Self {
            words: words.to_lowercase(),
            before: i64::MAX,
            seen: HashSet::new(),
            found: Vec::new(),
        }
    }
}

impl Core {
    /// Looks through the next messages. Returns whether there may be more.
    pub(crate) fn search(&self, search: &mut Search) -> Result<bool, CoreError> {
        if search.words.is_empty() {
            return Ok(false);
        }
        let rows = self.storage.messages_with_text(search.before, PAGE)?;
        for (number, row) in &rows {
            search.before = *number;
            let copies = row.group_message.as_ref().filter(|_| row.outgoing);
            if copies.is_some_and(|message| !search.seen.insert(message.clone())) {
                continue;
            }
            let text = self.read_text(row)?;
            if text.to_lowercase().contains(&search.words) {
                search.found.push(Found {
                    chat: hex(row.group_id.as_ref().unwrap_or(&row.contact)),
                    message: hex(copies.unwrap_or(&row.message_id)),
                    outgoing: row.outgoing,
                    text,
                    created_at_ms: row.created_at_ms,
                });
                if search.found.len() == MAX_FOUND {
                    return Ok(false);
                }
            }
        }
        Ok(rows.len() == PAGE as usize)
    }
}
