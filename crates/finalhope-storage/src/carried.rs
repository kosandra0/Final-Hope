//! Encrypted messages between other people that this device carries.

use rusqlite::{OptionalExtension, params};

use crate::{Storage, StorageError};

type Result<T> = std::result::Result<T, StorageError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarriedRow {
    pub sender: Vec<u8>,
    pub message_id: Vec<u8>,
    pub recipient: Vec<u8>,
    pub envelope: Vec<u8>,
    pub expires_at_ms: i64,
}

impl Storage {
    /// Whether this message was ever accepted, even if it is gone by now.
    pub fn has_carried(&self, sender: &[u8], message_id: &[u8]) -> Result<bool> {
        Ok(self
            .connection
            .prepare_cached("SELECT 1 FROM carried WHERE sender = ?1 AND message_id = ?2")?
            .query_row([sender, message_id], |_| Ok(()))
            .optional()?
            .is_some())
    }

    pub fn carry(&self, row: &CarriedRow) -> Result<()> {
        self.connection
            .prepare_cached(
                "INSERT INTO carried
                 (sender, message_id, recipient, envelope, expires_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?
            .execute(params![
                row.sender,
                row.message_id,
                row.recipient,
                row.envelope,
                row.expires_at_ms
            ])?;
        Ok(())
    }

    /// The sender and ID of everything waiting for one recipient, oldest expiry first.
    pub fn carried_for(&self, recipient: &[u8]) -> Result<Vec<(Vec<u8>, Vec<u8>)>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT sender, message_id FROM carried
             WHERE recipient = ?1 AND envelope IS NOT NULL ORDER BY expires_at_ms, rowid",
        )?;
        let rows = statement.query_map([recipient], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The sender and ID of everything that waits, oldest expiry first.
    pub fn all_carried(&self) -> Result<Vec<(Vec<u8>, Vec<u8>)>> {
        self.list(
            "SELECT sender, message_id FROM carried
             WHERE envelope IS NOT NULL ORDER BY expires_at_ms, rowid",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
    }

    pub fn carried_envelope(&self, sender: &[u8], message_id: &[u8]) -> Result<Option<Vec<u8>>> {
        Ok(self
            .connection
            .prepare_cached("SELECT envelope FROM carried WHERE sender = ?1 AND message_id = ?2")?
            .query_row([sender, message_id], |row| row.get(0))
            .optional()?
            .flatten())
    }

    /// How many messages, and bytes, are stored: for everyone, or from one sender.
    /// Handed over messages count too, so nobody can send without end.
    pub fn carried_load(&self, sender: Option<&[u8]>) -> Result<(u32, u64)> {
        let (count, bytes): (u32, i64) = self.connection.query_row(
            "SELECT count(*), coalesce(sum(length(envelope)), 0) FROM carried
             WHERE ?1 IS NULL OR sender = ?1",
            [sender],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok((count, bytes.unsigned_abs()))
    }

    pub fn carried_waiting(&self) -> Result<u32> {
        Ok(self.connection.query_row(
            "SELECT count(*) FROM carried WHERE envelope IS NOT NULL",
            [],
            |row| row.get(0),
        )?)
    }

    /// The recipient has answered, so the message itself is no longer needed.
    pub fn handed_over(&self, recipient: &[u8], message_id: &[u8]) -> Result<()> {
        self.connection
            .prepare_cached(
                "UPDATE carried SET envelope = NULL WHERE recipient = ?1 AND message_id = ?2",
            )?
            .execute([recipient, message_id])?;
        Ok(())
    }

    /// Deletes what is too old, and everything still waiting if `all` is set.
    pub fn drop_carried(&self, now_ms: i64, all: bool) -> Result<()> {
        self.connection
            .prepare_cached("DELETE FROM carried WHERE expires_at_ms <= ?1")?
            .execute([now_ms])?;
        if all {
            self.connection
                .execute("UPDATE carried SET envelope = NULL", [])?;
        }
        Ok(())
    }
}
