//! Groups, and the messages that belong to them.

use rusqlite::{OptionalExtension, Row, params};

use crate::{
    Storage, StorageError,
    messages::{MESSAGE_COLUMNS, MessageRow, message},
};

type Result<T> = std::result::Result<T, StorageError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupRow {
    pub id: Vec<u8>,
    /// Public key of the only person who can change the group.
    pub owner: Vec<u8>,
    /// Grows with every change.
    pub epoch: i64,
    /// `invited`, `joining`, `member`, `left` or `removed`.
    pub status: String,
    /// The epoch of our newest invitation.
    pub since: i64,
    /// Name and members.
    pub sealed: Vec<u8>,
    pub created_at_ms: i64,
}

fn group(row: &Row) -> rusqlite::Result<GroupRow> {
    Ok(GroupRow {
        id: row.get(0)?,
        owner: row.get(1)?,
        epoch: row.get(2)?,
        status: row.get(3)?,
        since: row.get(4)?,
        sealed: row.get(5)?,
        created_at_ms: row.get(6)?,
    })
}

impl Storage {
    pub fn groups(&self) -> Result<Vec<GroupRow>> {
        self.list(
            "SELECT id, owner, epoch, status, since, sealed, created_at_ms FROM groups
             ORDER BY created_at_ms, id",
            [],
            group,
        )
    }

    pub fn group(&self, id: &[u8]) -> Result<Option<GroupRow>> {
        Ok(self
            .list(
                "SELECT id, owner, epoch, status, since, sealed, created_at_ms FROM groups
                 WHERE id = ?1",
                [id],
                group,
            )?
            .pop())
    }

    /// Adds a group or changes it. Its owner never changes.
    pub fn save_group(&self, group: &GroupRow) -> Result<()> {
        self.change(
            "INSERT INTO groups (id, owner, epoch, status, since, sealed, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (id) DO UPDATE SET epoch = ?3, status = ?4, since = ?5, sealed = ?6",
            params![
                group.id,
                group.owner,
                group.epoch,
                group.status,
                group.since,
                group.sealed,
                group.created_at_ms
            ],
        )?;
        Ok(())
    }

    pub fn delete_group(&self, id: &[u8]) -> Result<()> {
        self.change("DELETE FROM groups WHERE id = ?1", [id])?;
        Ok(())
    }

    /// The rows of the newest messages in a group, oldest first. A message we
    /// sent has one row for each person it went to.
    pub fn group_messages(&self, id: &[u8], limit: u32) -> Result<Vec<MessageRow>> {
        self.list(
            &format!(
                "SELECT {MESSAGE_COLUMNS} FROM messages
                 WHERE group_id = ?1 AND hidden = 0 AND deleted = 0 AND id >= (
                    SELECT coalesce(min(first), 0) FROM (
                        SELECT min(id) AS first FROM messages
                        WHERE group_id = ?1 AND hidden = 0 AND deleted = 0
                        GROUP BY outgoing, CASE outgoing WHEN 1 THEN x'' ELSE contact END,
                            group_message
                        ORDER BY first DESC LIMIT ?2))
                 ORDER BY id"
            ),
            params![id, limit],
            message,
        )
    }

    pub fn group_unread(&self, id: &[u8]) -> Result<u32> {
        self.count(
            "SELECT count(*) FROM messages WHERE group_id = ?1 AND unread = 1",
            [id],
        )
    }

    /// Returns whether there was anything unread.
    pub fn mark_group_read(&self, id: &[u8]) -> Result<bool> {
        Ok(self.change(
            "UPDATE messages SET unread = 0 WHERE group_id = ?1 AND unread = 1",
            [id],
        )? > 0)
    }

    /// How far the newest hidden message about a group to one person has come.
    pub fn group_notice_state(&self, id: &[u8], contact: &[u8]) -> Result<Option<String>> {
        Ok(self
            .connection
            .query_row(
                "SELECT state FROM messages
                 WHERE group_id = ?1 AND contact = ?2 AND outgoing = 1 AND hidden = 1
                 ORDER BY id DESC LIMIT 1",
                [id, contact],
                |row| row.get(0),
            )
            .optional()?)
    }
}
