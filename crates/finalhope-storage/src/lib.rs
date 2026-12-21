//! Local SQLite database and its migrations (ADR-0011). No secrets are kept here.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

/// One entry per schema version. Never edit an entry that has shipped.
const MIGRATIONS: &[&str] = &[
    "
    CREATE TABLE profile (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        username TEXT NOT NULL,
        public_key BLOB NOT NULL CHECK (length(public_key) = 32),
        created_at_ms INTEGER NOT NULL
    ) STRICT;
    CREATE TABLE settings (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL
    ) STRICT;
    ",
    // Columns named `sealed` hold values encrypted by the caller.
    "
    CREATE TABLE account (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        sealed BLOB NOT NULL,
        rotated_at_ms INTEGER NOT NULL
    ) STRICT;
    CREATE TABLE contacts (
        public_key BLOB PRIMARY KEY CHECK (length(public_key) = 32),
        username TEXT NOT NULL,
        relationship TEXT NOT NULL CHECK (relationship IN ('added', 'request', 'blocked')),
        verified INTEGER NOT NULL DEFAULT 0,
        bundle BLOB NOT NULL,
        created_at_ms INTEGER NOT NULL
    ) STRICT;
    CREATE TABLE sessions (
        contact BLOB NOT NULL REFERENCES contacts (public_key) ON DELETE CASCADE,
        session_id TEXT NOT NULL,
        sealed BLOB NOT NULL,
        last_received INTEGER NOT NULL,
        PRIMARY KEY (contact, session_id)
    ) STRICT;
    CREATE TABLE messages (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        contact BLOB NOT NULL REFERENCES contacts (public_key) ON DELETE CASCADE,
        outgoing INTEGER NOT NULL,
        message_id BLOB NOT NULL CHECK (length(message_id) = 16),
        sealed BLOB NOT NULL,
        created_at_ms INTEGER NOT NULL,
        expires_at_ms INTEGER NOT NULL,
        state TEXT NOT NULL,
        envelope BLOB,
        attempts INTEGER NOT NULL DEFAULT 0,
        ack_pending INTEGER NOT NULL DEFAULT 0,
        ack_id BLOB,
        unread INTEGER NOT NULL DEFAULT 0,
        UNIQUE (contact, outgoing, message_id)
    ) STRICT;
    CREATE INDEX messages_by_state ON messages (outgoing, state);
    ",
    // `ack_pending`: 0 not needed or confirmed, 1 to send, 2 on its way,
    // 3 carried by another device.
    "
    CREATE INDEX messages_by_contact ON messages (contact, id);
    CREATE INDEX messages_to_acknowledge ON messages (contact, ack_pending) WHERE ack_pending > 0;
    CREATE INDEX messages_unread ON messages (contact) WHERE unread = 1;
    ",
    // Messages between other people. `envelope` becomes NULL when it was handed
    // over; the row stays until it expires, so it is not accepted again.
    "
    CREATE TABLE carried (
        sender BLOB NOT NULL,
        message_id BLOB NOT NULL CHECK (length(message_id) = 16),
        recipient BLOB NOT NULL,
        envelope BLOB,
        expires_at_ms INTEGER NOT NULL,
        PRIMARY KEY (sender, message_id)
    ) STRICT;
    CREATE INDEX carried_waiting ON carried (recipient) WHERE envelope IS NOT NULL;
    CREATE INDEX messages_by_id ON messages (message_id);
    ",
    // `alert`: 0 for an ordinary message, otherwise the kind of alert.
    // `sent_at_ms`: when it was written, by the sender's clock.
    "
    ALTER TABLE messages ADD COLUMN alert INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE messages ADD COLUMN sent_at_ms INTEGER NOT NULL DEFAULT 0;
    UPDATE messages SET sent_at_ms = created_at_ms;
    CREATE INDEX messages_alerts ON messages (id) WHERE alert > 0;
    ",
    // A message to a group is one row for each member, all with the same
    // `group_message`. `hidden` rows carry invitations, answers and changes.
    "
    CREATE TABLE groups (
        id BLOB PRIMARY KEY CHECK (length(id) = 16),
        owner BLOB NOT NULL CHECK (length(owner) = 32),
        epoch INTEGER NOT NULL,
        status TEXT NOT NULL
            CHECK (status IN ('invited', 'joining', 'member', 'left', 'removed')),
        since INTEGER NOT NULL,
        sealed BLOB NOT NULL,
        created_at_ms INTEGER NOT NULL
    ) STRICT;
    ALTER TABLE messages ADD COLUMN group_id BLOB;
    ALTER TABLE messages ADD COLUMN group_message BLOB;
    ALTER TABLE messages ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0;
    CREATE INDEX messages_by_group ON messages (group_id, id) WHERE group_id IS NOT NULL;
    ",
    "
    ALTER TABLE messages ADD COLUMN place INTEGER NOT NULL DEFAULT 0;
    ",
    // The content of a deleted message is gone. Its row stays, so that a copy
    // that arrives late is not shown again.
    "
    ALTER TABLE messages ADD COLUMN deleted INTEGER NOT NULL DEFAULT 0;
    ",
    // `file`: the message offers a file, described in `files`.
    "
    ALTER TABLE messages ADD COLUMN file INTEGER NOT NULL DEFAULT 0;
    CREATE TABLE files (
        contact BLOB NOT NULL REFERENCES contacts (public_key) ON DELETE CASCADE,
        outgoing INTEGER NOT NULL,
        message_id BLOB NOT NULL CHECK (length(message_id) = 16),
        size INTEGER NOT NULL CHECK (size > 0),
        state TEXT NOT NULL,
        warning TEXT NOT NULL,
        created_at_ms INTEGER NOT NULL,
        UNIQUE (contact, outgoing, message_id)
    ) STRICT;
    ",
    // `shared`: the same for every copy of an offer to a group.
    "
    ALTER TABLE files ADD COLUMN shared BLOB;
    ",
    // `reply_to`: the shared ID of the message this one answers.
    "
    ALTER TABLE messages ADD COLUMN reply_to BLOB;
    ",
    // `seen_at_ms`: for our own messages, when the recipient says they saw them, by its clock.
    "
    ALTER TABLE messages ADD COLUMN seen_at_ms INTEGER;
    ",
];

mod carried;
mod files;
mod groups;
mod messages;
pub use carried::CarriedRow;
pub use files::FileRow;
pub use groups::GroupRow;
pub use messages::{ContactRow, MessageRow, SessionRow};

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("the database was made by a newer version of FINAL-HOPE")]
    NewerSchema,
    #[error("the database is damaged")]
    Damaged,
    #[error("a profile already exists")]
    ProfileExists,
    #[error("no profile exists")]
    NoProfile,
    #[error("the database could not be used")]
    Unavailable(#[source] rusqlite::Error),
}

impl From<rusqlite::Error> for StorageError {
    fn from(error: rusqlite::Error) -> Self {
        use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
        match error.sqlite_error_code() {
            Some(DatabaseCorrupt | NotADatabase) => Self::Damaged,
            _ => Self::Unavailable(error),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileRow {
    pub username: String,
    pub public_key: Vec<u8>,
    pub created_at_ms: i64,
}

pub struct Storage {
    connection: Connection,
}

impl Storage {
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        let mut connection = Connection::open(path)?;
        connection.busy_timeout(std::time::Duration::from_secs(5))?;
        let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        let version = usize::try_from(version).map_err(|_| StorageError::Damaged)?;
        if version > MIGRATIONS.len() {
            return Err(StorageError::NewerSchema);
        }
        let health: String = connection.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
        if health != "ok" {
            return Err(StorageError::Damaged);
        }
        connection.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        connection.execute_batch(
            "PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON; PRAGMA secure_delete = ON;",
        )?;
        for (index, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            let transaction = connection.transaction()?;
            transaction.execute_batch(sql)?;
            transaction.pragma_update(None, "user_version", (index + 1) as i64)?;
            transaction.commit()?;
        }
        Ok(Self { connection })
    }

    /// Writes a complete, consistent copy of the database to a new file.
    pub fn export_to(&self, path: &Path) -> Result<(), StorageError> {
        let path = path.to_str().ok_or(StorageError::Damaged)?;
        self.connection.execute("VACUUM INTO ?1", [path])?;
        Ok(())
    }

    /// Replaces this database with the one in `path`, which is checked and
    /// brought to the current version first. Only for an empty device.
    pub fn restore_from(&mut self, path: &Path) -> Result<(), StorageError> {
        if self.profile()?.is_some() {
            return Err(StorageError::ProfileExists);
        }
        let copy = Self::open(path)?;
        if copy.profile()?.is_none() {
            return Err(StorageError::NoProfile);
        }
        drop(copy);
        self.connection
            .restore(rusqlite::MAIN_DB, path, None::<fn(rusqlite::backup::Progress)>)?;
        Ok(())
    }

    /// Runs `work` so that either all of its changes are saved or none are.
    /// Inside another call it joins that one, whose `work` must then pass any
    /// error on. Each outer call waits for the disk, which is slow on phones.
    pub fn atomically<T, E: From<StorageError>>(
        &self,
        work: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        if !self.connection.is_autocommit() {
            return work();
        }
        let transaction = self
            .connection
            .unchecked_transaction()
            .map_err(StorageError::from)?;
        let result = work()?;
        transaction.commit().map_err(StorageError::from)?;
        Ok(result)
    }

    pub fn profile(&self) -> Result<Option<ProfileRow>, StorageError> {
        Ok(self
            .connection
            .query_row(
                "SELECT username, public_key, created_at_ms FROM profile WHERE id = 1",
                [],
                |row| {
                    Ok(ProfileRow {
                        username: row.get(0)?,
                        public_key: row.get(1)?,
                        created_at_ms: row.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn create_profile(&self, profile: &ProfileRow) -> Result<(), StorageError> {
        let added = self.connection.execute(
            "INSERT INTO profile (id, username, public_key, created_at_ms) VALUES (1, ?1, ?2, ?3)
             ON CONFLICT (id) DO NOTHING",
            params![profile.username, profile.public_key, profile.created_at_ms],
        )?;
        if added == 1 {
            Ok(())
        } else {
            Err(StorageError::ProfileExists)
        }
    }

    pub fn rename(&self, username: &str) -> Result<(), StorageError> {
        match self
            .connection
            .execute("UPDATE profile SET username = ?1 WHERE id = 1", [username])?
        {
            1 => Ok(()),
            _ => Err(StorageError::NoProfile),
        }
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>, StorageError> {
        Ok(self
            .connection
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), StorageError> {
        self.connection.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> ProfileRow {
        ProfileRow {
            username: "pibu".into(),
            public_key: vec![7; 32],
            created_at_ms: 1,
        }
    }

    #[test]
    fn data_survives_reopening() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("test.db");
        let storage = Storage::open(&path).unwrap();
        assert_eq!(storage.profile().unwrap(), None);
        assert!(matches!(storage.rename("x"), Err(StorageError::NoProfile)));
        storage.create_profile(&row()).unwrap();
        storage.set_setting("a", "1").unwrap();
        storage.set_setting("a", "2").unwrap();
        drop(storage);
        let storage = Storage::open(&path).unwrap();
        assert_eq!(storage.profile().unwrap(), Some(row()));
        assert_eq!(storage.setting("a").unwrap().as_deref(), Some("2"));
    }

    #[test]
    fn a_version_1_database_is_upgraded_without_losing_data() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("old.db");
        let old = Connection::open(&path).unwrap();
        old.execute_batch(MIGRATIONS[0]).unwrap();
        old.pragma_update(None, "user_version", 1).unwrap();
        let storage = Storage { connection: old };
        storage.create_profile(&row()).unwrap();
        storage.set_setting("a", "1").unwrap();
        drop(storage);
        let storage = Storage::open(&path).unwrap();
        assert_eq!(storage.profile().unwrap(), Some(row()));
        assert_eq!(storage.setting("a").unwrap().as_deref(), Some("1"));
        assert!(storage.contacts().unwrap().is_empty());
    }

    #[test]
    fn older_databases_keep_their_contacts_and_messages() {
        for version in 2..MIGRATIONS.len() {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("old.db");
            let old = Connection::open(&path).unwrap();
            for sql in &MIGRATIONS[..version] {
                old.execute_batch(sql).unwrap();
            }
            old.execute_batch(
                "INSERT INTO contacts VALUES (zeroblob(32), 'bobby', 'added', 1, x'01', 5);
                 INSERT INTO messages (contact, outgoing, message_id, sealed, created_at_ms,
                    expires_at_ms, state, unread)
                 VALUES (zeroblob(32), 0, zeroblob(16), x'0203', 7, 8, 'delivered', 1);",
            )
            .unwrap();
            old.pragma_update(None, "user_version", version as i64)
                .unwrap();
            drop(old);
            let storage = Storage::open(&path).unwrap();
            assert_eq!(storage.contacts().unwrap()[0].username, "bobby");
            let messages = storage.messages(&[0; 32], 10).unwrap();
            assert_eq!(messages.len(), 1, "from version {version}");
            assert_eq!(messages[0].sealed, [2, 3]);
            assert_eq!(messages[0].group_id, None);
            assert_eq!(messages[0].reply_to, None);
            assert_eq!(messages[0].seen_at_ms, None);
            assert_eq!(storage.unread_count(&[0; 32]).unwrap(), 1);
        }
    }

    #[test]
    fn a_failed_group_of_changes_leaves_nothing_behind() {
        let directory = tempfile::tempdir().unwrap();
        let storage = Storage::open(&directory.path().join("test.db")).unwrap();
        let result: Result<(), StorageError> = storage.atomically(|| {
            storage.create_profile(&row())?;
            Err(StorageError::Damaged)
        });
        assert!(result.is_err());
        assert_eq!(storage.profile().unwrap(), None);
    }

    #[test]
    fn an_existing_profile_is_never_replaced() {
        let directory = tempfile::tempdir().unwrap();
        let storage = Storage::open(&directory.path().join("test.db")).unwrap();
        storage.create_profile(&row()).unwrap();
        let mut other = row();
        other.username = "other".into();
        assert!(matches!(
            storage.create_profile(&other),
            Err(StorageError::ProfileExists)
        ));
        assert_eq!(storage.profile().unwrap(), Some(row()));
    }

    #[test]
    fn newer_and_damaged_databases_are_left_untouched() {
        let directory = tempfile::tempdir().unwrap();
        let newer = directory.path().join("newer.db");
        Connection::open(&newer)
            .unwrap()
            .pragma_update(None, "user_version", 999)
            .unwrap();
        let before = std::fs::read(&newer).unwrap();
        assert!(matches!(
            Storage::open(&newer),
            Err(StorageError::NewerSchema)
        ));
        assert_eq!(std::fs::read(&newer).unwrap(), before);

        let damaged = directory.path().join("damaged.db");
        std::fs::write(&damaged, vec![b'x'; 4096]).unwrap();
        assert!(matches!(
            Storage::open(&damaged),
            Err(StorageError::Damaged)
        ));
        assert_eq!(std::fs::read(&damaged).unwrap(), vec![b'x'; 4096]);
    }

    #[test]
    fn carried_messages_are_kept_once_and_end() {
        let directory = tempfile::tempdir().unwrap();
        let storage = Storage::open(&directory.path().join("test.db")).unwrap();
        let carry = |number: u8, sender: u8, expires_at_ms| CarriedRow {
            sender: vec![sender; 32],
            message_id: vec![number; 16],
            recipient: vec![9; 32],
            envelope: vec![0; 100],
            expires_at_ms,
        };
        for row in [carry(1, 1, 20), carry(2, 1, 10), carry(3, 2, 30)] {
            storage.carry(&row).unwrap();
        }
        assert!(storage.carry(&carry(1, 1, 20)).is_err());
        assert_eq!(storage.carried_load(None).unwrap(), (3, 300));
        assert_eq!(storage.carried_load(Some(&[1; 32])).unwrap(), (2, 200));
        let waiting = || -> Vec<u8> {
            let rows = storage.carried_for(&[9; 32]).unwrap();
            rows.iter().map(|(_, id)| id[0]).collect()
        };
        assert_eq!(waiting(), [2, 1, 3]);

        // Only the recipient can confirm. What was handed over still counts.
        storage.handed_over(&[8; 32], &[1; 16]).unwrap();
        assert_eq!(waiting(), [2, 1, 3]);
        storage.handed_over(&[9; 32], &[1; 16]).unwrap();
        assert_eq!(waiting(), [2, 3]);
        assert!(storage.has_carried(&[1; 32], &[1; 16]).unwrap());
        assert_eq!(storage.carried_load(None).unwrap(), (3, 200));

        storage.drop_carried(20, false).unwrap();
        assert!(!storage.has_carried(&[1; 32], &[1; 16]).unwrap());
        assert_eq!(waiting(), [3]);
        storage.drop_carried(20, true).unwrap();
        assert_eq!(storage.carried_waiting().unwrap(), 0);
    }
}
