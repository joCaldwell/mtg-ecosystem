//! Private match-directory locking, SQLite schema setup, and bootstrap initialization.
use super::{MAX_BOOTSTRAP_BYTES, MatchStore, error, hash_valid};
use crate::file_lock::FileLock;
use mtg_contracts::canonical;
use mtg_core::Seating;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::Value;
use std::{
    fs::{self, File, OpenOptions},
    path::Path,
    time::Duration,
};

impl MatchStore {
    pub fn open(
        directory: &Path,
        seating: Seating,
        bootstrap: &Value,
        initial_boundary: u64,
        initial_sha256: &str,
    ) -> Result<Self, String> {
        if !hash_valid(initial_sha256) {
            return Err("invalid initial digest".into());
        }
        // This service's initial reference platform is Linux. A persistent file
        // lock is released by the OS after crash; the file is never unlinked.
        // https://doc.rust-lang.org/std/fs/struct.File.html#method.try_lock
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
            let mut builder = fs::DirBuilder::new();
            builder.mode(0o700);
            if let Err(e) = builder.create(directory)
                && e.kind() != std::io::ErrorKind::AlreadyExists
            {
                return Err(format!(
                    "pre-existing durable parent directory required: {e}"
                ));
            }
            if fs::metadata(directory).map_err(error)?.permissions().mode() & 0o077 != 0 {
                return Err("match storage directory must be private".into());
            }
        }
        #[cfg(not(unix))]
        {
            return Err("initial durable storage requires Unix private directory semantics".into());
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let owner_lock = options.open(directory.join("owner.lock")).map_err(error)?;
        let owner_lock = FileLock::try_lock(owner_lock).map_err(|_| "match store already owned")?;
        // Precreate the main database privately before SQLite can create WAL/
        // SHM sidecars. Unix VFS robust_open/findCreateFileMode inherit the main
        // database mode; changing process-wide umask would race other threads.
        // https://sqlite.org/src/doc/trunk/src/os_unix.c
        let database_path = directory.join("match.sqlite3");
        let mut database_options = options.clone();
        database_options.create_new(true);
        // The directory sync after the bootstrap transaction persists its entry.
        match database_options.open(&database_path) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(error(e)),
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            let owner = fs::metadata(directory).map_err(error)?.uid();
            for name in [
                "match.sqlite3",
                "match.sqlite3-wal",
                "match.sqlite3-shm",
                "match.sqlite3-journal",
            ] {
                match fs::symlink_metadata(directory.join(name)) {
                    Ok(metadata)
                        if metadata.is_file()
                            && metadata.uid() == owner
                            && metadata.nlink() == 1
                            && metadata.permissions().mode() & 0o777 == 0o600 => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    _ => {
                        return Err(
                            "durable database files must be private, regular and host-owned".into(),
                        );
                    }
                }
            }
        }
        let mut connection = Connection::open(database_path).map_err(error)?;
        connection.set_prepared_statement_cache_capacity(64);
        connection
            .busy_timeout(Duration::from_millis(100))
            .map_err(error)?;
        // WAL with NORMAL: a commit is atomic and survives a process crash with
        // no fsync; `commit` syncs fully whenever the commit is observable.
        // https://www.sqlite.org/wal.html; https://www.sqlite.org/pragma.html#pragma_synchronous
        let last = seating.len() - 1;
        connection.execute_batch(&format!("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA max_page_count=262144; PRAGMA wal_autocheckpoint=1000;
CREATE TABLE IF NOT EXISTS metadata(key TEXT PRIMARY KEY,value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS head(singleton INTEGER PRIMARY KEY CHECK(singleton=1),sequence INTEGER NOT NULL,boundary TEXT NOT NULL,state_sha TEXT);
CREATE TABLE IF NOT EXISTS records(sequence INTEGER PRIMARY KEY,body TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS snapshot(singleton INTEGER PRIMARY KEY CHECK(singleton=1),sequence INTEGER NOT NULL,commands TEXT NOT NULL,body TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS commands(seat INTEGER NOT NULL CHECK(seat BETWEEN 0 AND {last}),command_id TEXT NOT NULL,request TEXT NOT NULL,result TEXT NOT NULL,PRIMARY KEY(seat,command_id));
CREATE TABLE IF NOT EXISTS execution(seat INTEGER NOT NULL CHECK(seat BETWEEN 0 AND {last}),command_id TEXT NOT NULL,status TEXT NOT NULL,PRIMARY KEY(seat,command_id),FOREIGN KEY(seat,command_id) REFERENCES commands(seat,command_id));
CREATE TABLE IF NOT EXISTS viewer_heads(seat INTEGER PRIMARY KEY CHECK(seat BETWEEN 0 AND {last}),cursor INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS latest(seat INTEGER NOT NULL CHECK(seat BETWEEN 0 AND {last}),kind TEXT NOT NULL CHECK(kind IN ('view_replaced','lifecycle','outcome')),cursor INTEGER NOT NULL,body TEXT NOT NULL,PRIMARY KEY(seat,kind));")).map_err(error)?;
        // Existing stores may precede CHECK constraints or have been modified
        // externally. Validate the finite seat domain before generation changes.
        for table in ["commands", "execution", "viewer_heads", "latest"] {
            let invalid: bool = connection.query_row(
                &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE typeof(seat) != 'integer' OR seat NOT BETWEEN 0 AND {last})"),
                [], |row| row.get(0),
            ).map_err(error)?;
            if invalid {
                return Err("durable row has invalid seat domain".into());
            }
        }
        let mode: String = connection
            .pragma_query_value(None, "journal_mode", |r| r.get(0))
            .map_err(error)?;
        let sync: u32 = connection
            .pragma_query_value(None, "synchronous", |r| r.get(0))
            .map_err(error)?;
        if mode != "wal" || sync != 1 {
            return Err("durability pragmas did not take effect".into());
        }
        let bootstrap = canonical(&(1_u32, bootstrap, initial_sha256))?;
        if bootstrap.len() > MAX_BOOTSTRAP_BYTES {
            return Err("bootstrap exceeds bound".into());
        }
        let tx = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let previous: Option<String> = tx
            .query_row(
                "SELECT value FROM metadata WHERE key='bootstrap'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(error)?;
        if previous.as_ref().is_some_and(|p| p != &bootstrap) {
            return Err("pinned private bootstrap mismatch".into());
        }
        tx.execute(
            "INSERT OR IGNORE INTO metadata(key,value) VALUES('bootstrap',?1)",
            [bootstrap],
        )
        .map_err(error)?;
        let prior: Option<String> = tx
            .query_row(
                "SELECT value FROM metadata WHERE key='generation'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(error)?;
        let generation = prior
            .map(|s| s.parse::<u64>().map_err(error))
            .transpose()?
            .unwrap_or(0)
            .checked_add(1)
            .ok_or("generation exhausted")?;
        tx.execute("INSERT INTO metadata(key,value) VALUES('generation',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",[generation.to_string()]).map_err(error)?;
        tx.execute(
            "INSERT OR IGNORE INTO head VALUES(1,0,?1,?2)",
            params![initial_boundary.to_string(), initial_sha256],
        )
        .map_err(error)?;
        for seat in seating.all() {
            tx.execute("INSERT OR IGNORE INTO viewer_heads VALUES(?1,0)", [seat.0])
                .map_err(error)?;
        }
        tx.commit().map_err(error)?;
        // Persist directory entries; reopening restores any unsynced bootstrap rows.
        File::open(directory)
            .and_then(|f| f.sync_all())
            .map_err(error)?;
        // fsync(directory) persists its contents, not its name in the parent.
        // Parent must already exist; this API never creates unsynced ancestors.
        // https://man7.org/linux/man-pages/man2/fsync.2.html
        let parent = directory
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        File::open(parent)
            .and_then(|f| f.sync_all())
            .map_err(error)?;
        Ok(Self {
            connection,
            seating,
            wal: directory.join("match.sqlite3-wal"),
            sync_full: false,
            batch: false,
            unsynced: false,
            batch_head: None,
            batch_cursors: seating.seats(|_| 0),
            batch_cursors_dirty: seating.seats(|_| false),
            batch_pending_commands: Vec::new(),
            deferred: None,
            latest: Default::default(),
            _owner_lock: owner_lock,
            generation,
        })
    }
}
