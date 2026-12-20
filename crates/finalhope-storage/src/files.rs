//! What is known about files, apart from their name, hash and key: those are in
//! the sealed message. The files themselves are in a folder.

use rusqlite::{Row, params};

use crate::{Storage, StorageError};

type Result<T> = std::result::Result<T, StorageError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRow {
    pub contact: Vec<u8>,
    pub outgoing: bool,
    /// The message that offered it.
    pub message_id: Vec<u8>,
    /// The same for every copy of an offer to a group.
    pub shared: Option<Vec<u8>>,
    pub size: u64,
    pub state: String,
    pub warning: String,
    pub created_at_ms: i64,
}

const COLUMNS: &str = "contact, outgoing, message_id, size, state, warning, created_at_ms,
    shared";

fn file(row: &Row) -> rusqlite::Result<FileRow> {
    Ok(FileRow {
        contact: row.get(0)?,
        outgoing: row.get(1)?,
        message_id: row.get(2)?,
        size: row.get::<_, i64>(3)?.unsigned_abs(),
        state: row.get(4)?,
        warning: row.get(5)?,
        created_at_ms: row.get(6)?,
        shared: row.get(7)?,
    })
}

impl Storage {
    pub fn add_file(&self, row: &FileRow) -> Result<()> {
        self.change(
            "INSERT INTO files
             (contact, outgoing, message_id, size, state, warning, created_at_ms, shared)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                row.contact,
                row.outgoing,
                row.message_id,
                i64::try_from(row.size).unwrap_or(i64::MAX),
                row.state,
                row.warning,
                row.created_at_ms,
                row.shared
            ],
        )?;
        Ok(())
    }

    pub fn file(
        &self,
        contact: &[u8],
        outgoing: bool,
        message_id: &[u8],
    ) -> Result<Option<FileRow>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM files
             WHERE contact = ?1 AND outgoing = ?2 AND message_id = ?3"
        );
        Ok(self
            .list(&sql, params![contact, outgoing, message_id], file)?
            .pop())
    }

    /// Oldest first.
    pub fn files_with(&self, contact: &[u8]) -> Result<Vec<FileRow>> {
        let sql = format!("SELECT {COLUMNS} FROM files WHERE contact = ?1 ORDER BY rowid");
        self.list(&sql, [contact], file)
    }

    /// Those that take up space, or will when they arrive.
    pub fn kept_files(&self) -> Result<Vec<FileRow>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM files WHERE (outgoing = 1 AND state = 'offered')
             OR (outgoing = 0 AND state IN ('getting', 'paused', 'no_space', 'received'))"
        );
        self.list(&sql, [], file)
    }

    pub fn open_offers(&self, contact: &[u8]) -> Result<u32> {
        self.count(
            "SELECT count(*) FROM files
             WHERE contact = ?1 AND outgoing = 0 AND state = 'offered'",
            [contact],
        )
    }

    pub fn set_file(&self, row: &FileRow, state: &str) -> Result<()> {
        self.change(
            "UPDATE files SET state = ?4
             WHERE contact = ?1 AND outgoing = ?2 AND message_id = ?3",
            params![row.contact, row.outgoing, row.message_id, state],
        )?;
        Ok(())
    }

    pub fn set_file_warning(&self, row: &FileRow, warning: &str) -> Result<()> {
        self.change(
            "UPDATE files SET warning = ?4
             WHERE contact = ?1 AND outgoing = ?2 AND message_id = ?3",
            params![row.contact, row.outgoing, row.message_id, warning],
        )?;
        Ok(())
    }

    /// Our offers that nobody took in all that time.
    pub fn end_old_files(&self, before_ms: i64) -> Result<()> {
        self.change(
            "UPDATE files SET state = 'cancelled'
             WHERE outgoing = 1 AND state = 'offered' AND created_at_ms < ?1",
            [before_ms],
        )?;
        Ok(())
    }

    pub fn forget_file(&self, row: &FileRow) -> Result<()> {
        self.change(
            "DELETE FROM files WHERE contact = ?1 AND outgoing = ?2 AND message_id = ?3",
            params![row.contact, row.outgoing, row.message_id],
        )?;
        Ok(())
    }

    /// Our offers of one file to the people in a group.
    pub fn shared_files(&self, shared: &[u8]) -> Result<Vec<FileRow>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM files WHERE outgoing = 1 AND shared = ?1 ORDER BY rowid"
        );
        self.list(&sql, [shared], file)
    }

    /// Every file that was offered in a group, in either direction.
    pub fn group_files(&self, group: &[u8]) -> Result<Vec<FileRow>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM files WHERE shared IS NOT NULL AND EXISTS (
                SELECT 1 FROM messages WHERE messages.contact = files.contact
                AND messages.outgoing = files.outgoing
                AND messages.message_id = files.message_id AND messages.group_id = ?1)
             ORDER BY rowid"
        );
        self.list(&sql, [group], file)
    }
}
