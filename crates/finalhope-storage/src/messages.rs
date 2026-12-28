//! Contacts, encryption sessions and messages.

use rusqlite::{OptionalExtension, Row, params};

use crate::{Storage, StorageError};

type Result<T> = std::result::Result<T, StorageError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactRow {
    pub public_key: Vec<u8>,
    pub username: String,
    /// `added`, `request` or `blocked`.
    pub relationship: String,
    pub verified: bool,
    pub bundle: Vec<u8>,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRow {
    pub session_id: String,
    pub sealed: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageRow {
    pub contact: Vec<u8>,
    pub outgoing: bool,
    pub message_id: Vec<u8>,
    pub sealed: Vec<u8>,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
    pub state: String,
    /// The encrypted form, kept until the recipient confirms it.
    pub envelope: Option<Vec<u8>>,
    pub attempts: u32,
    pub unread: bool,
    /// 0 for an ordinary message, otherwise the kind of alert.
    pub alert: u32,
    /// When it was written, by the sender's clock.
    pub sent_at_ms: i64,
    pub group_id: Option<Vec<u8>>,
    /// The same for every copy of one message to a group.
    pub group_message: Option<Vec<u8>>,
    /// About a group, and not shown as a message.
    pub hidden: bool,
    /// It holds a place, not text.
    pub place: bool,
    /// It offers a file.
    pub file: bool,
    /// The shared ID of the message it answers.
    pub reply_to: Option<Vec<u8>>,
    /// Ours only: when the recipient saw it, by its clock. Never written by `add_message`.
    pub seen_at_ms: Option<i64>,
}

pub(crate) const MESSAGE_COLUMNS: &str = "contact, outgoing, message_id, sealed, created_at_ms,
    expires_at_ms, state, envelope, attempts, unread, alert, sent_at_ms,
    group_id, group_message, hidden, place, file, reply_to, seen_at_ms";

fn contact(row: &Row) -> rusqlite::Result<ContactRow> {
    Ok(ContactRow {
        public_key: row.get(0)?,
        username: row.get(1)?,
        relationship: row.get(2)?,
        verified: row.get(3)?,
        bundle: row.get(4)?,
        created_at_ms: row.get(5)?,
    })
}

pub(crate) fn message(row: &Row) -> rusqlite::Result<MessageRow> {
    Ok(MessageRow {
        contact: row.get(0)?,
        outgoing: row.get(1)?,
        message_id: row.get(2)?,
        sealed: row.get(3)?,
        created_at_ms: row.get(4)?,
        expires_at_ms: row.get(5)?,
        state: row.get(6)?,
        envelope: row.get(7)?,
        attempts: row.get(8)?,
        unread: row.get(9)?,
        alert: row.get(10)?,
        sent_at_ms: row.get(11)?,
        group_id: row.get(12)?,
        group_message: row.get(13)?,
        hidden: row.get(14)?,
        place: row.get(15)?,
        file: row.get(16)?,
        reply_to: row.get(17)?,
        seen_at_ms: row.get(18)?,
    })
}

impl Storage {
    pub(crate) fn list<T>(
        &self,
        sql: &str,
        values: impl rusqlite::Params,
        read: fn(&Row) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>> {
        let mut statement = self.connection.prepare_cached(sql)?;
        let rows = statement.query_map(values, read)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn change(&self, sql: &str, values: impl rusqlite::Params) -> Result<usize> {
        Ok(self.connection.prepare_cached(sql)?.execute(values)?)
    }

    pub(crate) fn count(&self, sql: &str, values: impl rusqlite::Params) -> Result<u32> {
        Ok(self.connection.query_row(sql, values, |row| row.get(0))?)
    }

    pub fn account(&self) -> Result<Option<(Vec<u8>, i64)>> {
        Ok(self
            .connection
            .query_row(
                "SELECT sealed, rotated_at_ms FROM account WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    pub fn save_account(&self, sealed: &[u8], rotated_at_ms: i64) -> Result<()> {
        self.change(
            "INSERT INTO account (id, sealed, rotated_at_ms) VALUES (1, ?1, ?2)
             ON CONFLICT (id) DO UPDATE SET sealed = ?1, rotated_at_ms = ?2",
            params![sealed, rotated_at_ms],
        )?;
        Ok(())
    }

    pub fn contacts(&self) -> Result<Vec<ContactRow>> {
        self.list(
            "SELECT public_key, username, relationship, verified, bundle, created_at_ms
             FROM contacts ORDER BY username, public_key",
            [],
            contact,
        )
    }

    pub fn contact(&self, public_key: &[u8]) -> Result<Option<ContactRow>> {
        Ok(self
            .list(
                "SELECT public_key, username, relationship, verified, bundle, created_at_ms
                 FROM contacts WHERE public_key = ?1",
                [public_key],
                contact,
            )?
            .pop())
    }

    pub fn add_contact(&self, contact: &ContactRow) -> Result<()> {
        self.change(
            "INSERT INTO contacts
             (public_key, username, relationship, verified, bundle, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                contact.public_key,
                contact.username,
                contact.relationship,
                contact.verified,
                contact.bundle,
                contact.created_at_ms
            ],
        )?;
        Ok(())
    }

    /// Stores the name and keys a contact announced when it last connected.
    pub fn refresh_contact(&self, public_key: &[u8], username: &str, bundle: &[u8]) -> Result<()> {
        self.change(
            "UPDATE contacts SET username = ?2, bundle = ?3 WHERE public_key = ?1",
            params![public_key, username, bundle],
        )?;
        Ok(())
    }

    pub fn set_relationship(&self, public_key: &[u8], relationship: &str) -> Result<()> {
        self.change(
            "UPDATE contacts SET relationship = ?2 WHERE public_key = ?1",
            params![public_key, relationship],
        )?;
        Ok(())
    }

    pub fn set_verified(&self, public_key: &[u8], verified: bool) -> Result<()> {
        self.change(
            "UPDATE contacts SET verified = ?2 WHERE public_key = ?1",
            params![public_key, verified],
        )?;
        Ok(())
    }

    pub fn request_count(&self) -> Result<u32> {
        self.count(
            "SELECT count(*) FROM contacts WHERE relationship = 'request'",
            [],
        )
    }

    /// Sessions with one contact, the one that last received something first.
    pub fn sessions(&self, contact: &[u8]) -> Result<Vec<SessionRow>> {
        self.list(
            "SELECT session_id, sealed FROM sessions WHERE contact = ?1
             ORDER BY last_received DESC, rowid DESC",
            [contact],
            |row| {
                Ok(SessionRow {
                    session_id: row.get(0)?,
                    sealed: row.get(1)?,
                })
            },
        )
    }

    /// `received` marks the session as the newest one, to be used for replies.
    /// Only the five newest sessions are kept.
    pub fn save_session(&self, contact: &[u8], row: &SessionRow, received: bool) -> Result<()> {
        self.change(
            "INSERT INTO sessions (contact, session_id, sealed, last_received)
             VALUES (?1, ?2, ?3,
                (SELECT coalesce(max(last_received), 0) + 1 FROM sessions WHERE contact = ?1))
             ON CONFLICT (contact, session_id) DO UPDATE SET sealed = ?3,
                last_received = CASE WHEN ?4 THEN excluded.last_received ELSE last_received END",
            params![contact, row.session_id, row.sealed, received],
        )?;
        self.change(
            "DELETE FROM sessions WHERE contact = ?1 AND session_id NOT IN (
                SELECT session_id FROM sessions WHERE contact = ?1
                ORDER BY last_received DESC LIMIT 5)",
            [contact],
        )?;
        Ok(())
    }

    pub fn forget_sessions(&self, contact: &[u8]) -> Result<()> {
        self.change("DELETE FROM sessions WHERE contact = ?1", [contact])?;
        Ok(())
    }

    pub fn add_message(&self, message: &MessageRow) -> Result<()> {
        self.change(
            "INSERT INTO messages (contact, outgoing, message_id, sealed, created_at_ms,
                expires_at_ms, state, envelope, attempts, unread, alert, sent_at_ms,
                group_id, group_message, hidden, place, file, reply_to)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                ?17, ?18)",
            params![
                message.contact,
                message.outgoing,
                message.message_id,
                message.sealed,
                message.created_at_ms,
                message.expires_at_ms,
                message.state,
                message.envelope,
                message.attempts,
                message.unread,
                message.alert,
                message.sent_at_ms,
                message.group_id,
                message.group_message,
                message.hidden,
                message.place,
                message.file,
                message.reply_to
            ],
        )?;
        Ok(())
    }

    /// The newest messages with one contact outside groups, oldest first.
    pub fn messages(&self, contact: &[u8], limit: u32) -> Result<Vec<MessageRow>> {
        let mut rows = self.list(
            &format!(
                "SELECT {MESSAGE_COLUMNS} FROM messages
                 WHERE contact = ?1 AND group_id IS NULL AND hidden = 0 AND deleted = 0
                 ORDER BY id DESC LIMIT ?2"
            ),
            params![contact, limit],
            message,
        )?;
        rows.reverse();
        Ok(rows)
    }

    /// Messages in all conversations and groups that have a text or a file name,
    /// newest first, with a number to ask for the ones before them.
    pub fn messages_with_text(&self, before: i64, limit: u32) -> Result<Vec<(i64, MessageRow)>> {
        self.list(
            &format!(
                "SELECT {MESSAGE_COLUMNS}, id FROM messages
                 WHERE id < ?1 AND hidden = 0 AND deleted = 0 AND place = 0
                 ORDER BY id DESC LIMIT ?2"
            ),
            params![before, limit],
            |row| Ok((row.get(19)?, message(row)?)),
        )
    }

    pub fn message(
        &self,
        contact: &[u8],
        outgoing: bool,
        message_id: &[u8],
    ) -> Result<Option<MessageRow>> {
        Ok(self
            .list(
                &format!(
                    "SELECT {MESSAGE_COLUMNS} FROM messages
                     WHERE contact = ?1 AND outgoing = ?2 AND message_id = ?3"
                ),
                params![contact, outgoing, message_id],
                message,
            )?
            .pop())
    }

    /// Messages written to (`outgoing`) or by a contact in your own conversation; files are counted apart.
    pub fn direct_count(&self, contact: &[u8], outgoing: bool) -> Result<u32> {
        self.count(
            "SELECT count(*) FROM messages
             WHERE contact = ?1 AND outgoing = ?2 AND group_id IS NULL AND hidden = 0
             AND NOT EXISTS (SELECT 1 FROM files f WHERE f.contact = messages.contact
                 AND f.outgoing = messages.outgoing AND f.message_id = messages.message_id)",
            params![contact, outgoing],
        )
    }

    pub fn message_count(&self, contact: &[u8]) -> Result<u32> {
        self.count(
            "SELECT count(*) FROM messages WHERE contact = ?1",
            [contact],
        )
    }

    /// Outgoing messages that are not finished: alerts first, then oldest first.
    pub fn unfinished(&self, contact: Option<&[u8]>) -> Result<Vec<MessageRow>> {
        self.list(
            &format!(
                "SELECT {MESSAGE_COLUMNS} FROM messages
                 WHERE outgoing = 1 AND (?1 IS NULL OR contact = ?1)
                 AND state IN ('queued', 'waiting_for_peer', 'transmitting', 'sent_to_peer',
                    'relayed', 'failed_retryable')
                 ORDER BY alert = 0, id"
            ),
            [contact],
            message,
        )
    }

    pub fn update_outgoing(
        &self,
        message: &MessageRow,
        state: &str,
        envelope: Option<&[u8]>,
        attempts: u32,
    ) -> Result<()> {
        self.change(
            "UPDATE messages SET state = ?3, envelope = ?4, attempts = ?5
             WHERE contact = ?1 AND outgoing = 1 AND message_id = ?2",
            params![
                message.contact,
                message.message_id,
                state,
                envelope,
                attempts
            ],
        )?;
        Ok(())
    }

    pub fn set_ack_pending(&self, contact: &[u8], message_id: &[u8]) -> Result<()> {
        self.change(
            "UPDATE messages SET ack_pending = 1
             WHERE contact = ?1 AND outgoing = 0 AND message_id = ?2",
            [contact, message_id],
        )?;
        Ok(())
    }

    /// Received messages whose receipt should be sent now.
    pub fn pending_acks(&self, contact: &[u8]) -> Result<Vec<Vec<u8>>> {
        self.list(
            "SELECT message_id FROM messages
             WHERE contact = ?1 AND outgoing = 0 AND ack_pending = 1 ORDER BY id",
            [contact],
            |row| row.get(0),
        )
    }

    /// Remembers that this receipt is on its way.
    pub fn ack_sent(&self, contact: &[u8], message_id: &[u8], ack_id: &[u8]) -> Result<()> {
        self.change(
            "UPDATE messages SET ack_id = ?3, ack_pending = 2
             WHERE contact = ?1 AND outgoing = 0 AND message_id = ?2",
            [contact, message_id, ack_id],
        )?;
        Ok(())
    }

    /// Returns whether `ack_id` was one of our receipts.
    pub fn ack_accepted(&self, contact: &[u8], ack_id: &[u8]) -> Result<bool> {
        Ok(self.change(
            "UPDATE messages SET ack_pending = 0, ack_id = NULL
             WHERE contact = ?1 AND outgoing = 0 AND ack_id = ?2",
            [contact, ack_id],
        )? > 0)
    }

    /// Receipts that were on their way must be sent again: all of them, those
    /// for one contact, or a single one.
    pub fn acks_lost(&self, contact: Option<&[u8]>, ack_id: Option<&[u8]>) -> Result<()> {
        self.change(
            "UPDATE messages SET ack_pending = 1 WHERE ack_pending = 2
             AND (?1 IS NULL OR contact = ?1) AND (?2 IS NULL OR ack_id = ?2)",
            [contact, ack_id],
        )?;
        Ok(())
    }

    /// Another device carries this receipt to the sender.
    pub fn ack_carried(&self, ack_id: &[u8]) -> Result<bool> {
        Ok(self.change(
            "UPDATE messages SET ack_pending = 3 WHERE ack_id = ?1 AND ack_pending = 2",
            [ack_id],
        )? > 0)
    }

    /// With a direct link to the sender, tell them ourselves.
    pub fn acks_direct(&self, contact: &[u8]) -> Result<()> {
        self.change(
            "UPDATE messages SET ack_pending = 1 WHERE contact = ?1 AND ack_pending > 1",
            [contact],
        )?;
        Ok(())
    }

    /// An outgoing message to anyone.
    pub fn outgoing(&self, message_id: &[u8]) -> Result<Option<MessageRow>> {
        Ok(self
            .list(
                &format!(
                    "SELECT {MESSAGE_COLUMNS} FROM messages
                     WHERE outgoing = 1 AND message_id = ?1"
                ),
                [message_id],
                message,
            )?
            .pop())
    }

    /// The newest alerts, sent and received, newest first. Those from people
    /// who are not contacts are left out.
    pub fn alerts(&self, limit: u32) -> Result<Vec<MessageRow>> {
        self.list(
            &format!(
                "SELECT {MESSAGE_COLUMNS} FROM messages WHERE alert > 0 AND deleted = 0
                 AND contact IN (SELECT public_key FROM contacts WHERE relationship = 'added')
                 ORDER BY id DESC LIMIT ?1"
            ),
            [limit],
            message,
        )
    }

    /// When the last alert was stored: ours, or one from a contact.
    pub fn last_alert(&self, from: Option<&[u8]>) -> Result<Option<i64>> {
        Ok(self.connection.query_row(
            "SELECT max(created_at_ms) FROM messages WHERE alert > 0
             AND CASE WHEN ?1 IS NULL THEN outgoing = 1 ELSE outgoing = 0 AND contact = ?1 END",
            [from],
            |row| row.get(0),
        )?)
    }

    pub fn unread_alerts(&self) -> Result<u32> {
        self.count(
            "SELECT count(*) FROM messages WHERE alert > 0 AND unread = 1
             AND contact IN (SELECT public_key FROM contacts WHERE relationship = 'added')",
            [],
        )
    }

    pub fn mark_alerts_read(&self) -> Result<bool> {
        Ok(self.change(
            "UPDATE messages SET unread = 0 WHERE alert > 0 AND unread = 1",
            [],
        )? > 0)
    }

    /// Removes the content of all messages with one contact outside groups, or
    /// of all messages in one group.
    pub fn delete_messages(&self, contact: Option<&[u8]>, group: Option<&[u8]>) -> Result<()> {
        self.change(
            "UPDATE messages SET sealed = x'', deleted = 1, unread = 0
             WHERE hidden = 0 AND deleted = 0 AND group_id IS ?2
             AND (?1 IS NULL OR contact = ?1)",
            [contact, group],
        )?;
        Ok(())
    }

    /// The same for one message: every copy of it, if it went to a group.
    pub fn delete_message(&self, row: &MessageRow) -> Result<()> {
        self.change(
            "UPDATE messages SET sealed = x'', deleted = 1, unread = 0
             WHERE hidden = 0 AND outgoing = ?2 AND group_id IS ?4
             AND CASE WHEN ?2 = 1 AND ?4 IS NOT NULL THEN group_message = ?5
                 ELSE contact = ?1 AND message_id = ?3 END",
            params![
                row.contact,
                row.outgoing,
                row.message_id,
                row.group_id,
                row.group_message
            ],
        )?;
        Ok(())
    }

    /// Messages from before this time that were read, or sent and finished.
    pub fn messages_before(&self, before_ms: i64) -> Result<Vec<MessageRow>> {
        self.list(
            &format!(
                "SELECT {MESSAGE_COLUMNS} FROM messages
                 WHERE created_at_ms < ?1 AND hidden = 0 AND deleted = 0 AND unread = 0
                 AND (outgoing = 0 OR state IN ('delivered', 'expired', 'cancelled',
                    'failed_permanent'))
                 ORDER BY id LIMIT 1000"
            ),
            [before_ms],
            message,
        )
    }

    /// The newest messages that offer files, newest first.
    pub fn file_messages(&self, limit: u32) -> Result<Vec<MessageRow>> {
        self.list(
            &format!(
                "SELECT {MESSAGE_COLUMNS} FROM messages WHERE file = 1 AND deleted = 0
                 ORDER BY id DESC LIMIT ?1"
            ),
            [limit],
            message,
        )
    }

    pub fn unread_count(&self, contact: &[u8]) -> Result<u32> {
        self.count(
            "SELECT count(*) FROM messages
             WHERE contact = ?1 AND unread = 1 AND group_id IS NULL",
            [contact],
        )
    }

    /// The ID of the newest message received from a contact outside groups.
    pub fn latest_received(&self, contact: &[u8]) -> Result<Option<Vec<u8>>> {
        Ok(self
            .connection
            .query_row(
                "SELECT message_id FROM messages
                 WHERE contact = ?1 AND outgoing = 0 AND group_id IS NULL AND hidden = 0
                 ORDER BY id DESC LIMIT 1",
                [contact],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Notes when the contact saw our messages, up to and including `up_to`.
    /// Earlier notes are kept. Returns whether anything changed.
    pub fn mark_seen(&self, contact: &[u8], up_to: &[u8], at_ms: i64) -> Result<bool> {
        Ok(self.change(
            "UPDATE messages SET seen_at_ms = ?3
             WHERE contact = ?1 AND outgoing = 1 AND group_id IS NULL AND seen_at_ms IS NULL
               AND id <= (SELECT id FROM messages
                          WHERE contact = ?1 AND outgoing = 1 AND message_id = ?2)",
            params![contact, up_to, at_ms],
        )? > 0)
    }

    /// Returns whether there was anything unread.
    pub fn mark_read(&self, contact: &[u8]) -> Result<bool> {
        Ok(self.change(
            "UPDATE messages SET unread = 0
             WHERE contact = ?1 AND unread = 1 AND group_id IS NULL",
            [contact],
        )? > 0)
    }
}
