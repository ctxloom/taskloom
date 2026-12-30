//! A store copied whole and verified, over raw SQLite connections the
//! library's open never sees: the store copied from is never migrated,
//! backed up or refused for its format, whatever it is.

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::Path;
use std::time::Duration;

use file_system::{Fs, Open};
use os::Mode;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions, Connection};

use crate::StoreOpenError;

/// The ledger table of angzarr-store-sqlite's migrations, in every format
/// since the first.
const LEDGER: &str = "_sqlx_migrations";

/// How many records each table of a database holds, the ledger's among
/// them: what a copy is compared with, whatever the store's format.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Records {
    pub tables: BTreeMap<String, u64>,
    /// How many tasks the list holds, where this build can read them (the
    /// streams of the tasks domain in its events), else none.
    pub tasks: Option<u64>,
}

impl Records {
    /// A whole database has its migrations ledger, and it records at least
    /// one: a file of no bytes, or with no ledger, is none.
    pub fn whole(&self) -> bool {
        self.tables.get(LEDGER).is_some_and(|n| *n > 0)
    }

    /// The records of every table but the ledger's.
    pub fn total(&self) -> u64 {
        self.tables
            .iter()
            .filter(|(name, _)| name.as_str() != LEDGER)
            .map(|(_, n)| *n)
            .sum()
    }
}

/// The records of every table, on `conn`, as it stands.
async fn count(conn: &mut sqlx::SqliteConnection) -> Result<Records, sqlx::Error> {
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut records = Records::default();
    for name in names {
        let sql = format!("SELECT count(*) FROM \"{}\"", name.replace('"', "\"\""));
        let n: i64 = sqlx::query_scalar(&sql).fetch_one(&mut *conn).await?;
        records
            .tables
            .insert(name, u64::try_from(n).unwrap_or_default());
    }
    // The tasks, where the build can read them: the streams of the tasks
    // domain. A format with no such events table has none to count.
    if records.tables.contains_key("events") {
        let n: Result<i64, _> =
            sqlx::query_scalar("SELECT count(DISTINCT root) FROM events WHERE domain = 'tasks'")
                .fetch_one(&mut *conn)
                .await;
        records.tasks = n.ok().map(|n| u64::try_from(n).unwrap_or_default());
    }
    Ok(records)
}

/// The records of the database at `path` (on disk), read-only, and
/// `immutable` when nothing else is using it (its log is then not read:
/// the file as it stands).
pub async fn records(path: &Path, immutable: bool) -> Result<Records, String> {
    let mut conn = SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .immutable(immutable)
        .connect()
        .await
        .map_err(|e| e.to_string())?;
    let counted = count(&mut conn).await.map_err(|e| e.to_string());
    let _ = conn.close().await;
    counted
}

/// How long the copy waits for a writer that is mid-transaction before it
/// calls the store in use.
const BUSY: Duration = Duration::from_millis(250);

/// `from` (`source` on disk) copied to the new file `to` (`target` on
/// disk), verified; the copy removed again if it cannot be.
pub async fn copy(
    fs: &dyn Fs,
    from: &Path,
    source: &Path,
    to: &Path,
    target: &Path,
) -> Result<Records, StoreOpenError> {
    let failed = |e: &dyn fmt::Display| StoreOpenError::Copy {
        path: from.display().to_string(),
        detail: e.to_string(),
    };
    let (held, counted) = read_held(fs, from, source).await?;
    if !counted.whole() {
        return Err(failed(
            &"the store is no whole database: no migrations ledger, or none recorded",
        ));
    }
    // Never over anything: a file that is there is somebody's.
    let mut file = fs
        .open(to, Open::CreateNew(Mode::PRIVATE_FILE))
        .map_err(|e| failed(&e))?;
    let written = io::Write::write_all(&mut file, &held).and_then(|()| file.sync_all());
    drop(file);
    let verified = match written {
        Ok(()) => verify(fs, to, target, &held, &counted)
            .await
            .map_err(|e| failed(&e)),
        Err(e) => Err(failed(&e)),
    };
    if verified.is_err() {
        let _ = fs.remove_file(to);
    }
    verified.map(|()| counted)
}

/// The bytes of the database at `source` (`logical` to the caller), read
/// while its log is empty and the write lock is held.
async fn read_held(
    fs: &dyn Fs,
    logical: &Path,
    source: &Path,
) -> Result<(Vec<u8>, Records), StoreOpenError> {
    let failed = |e: &dyn fmt::Display| StoreOpenError::Copy {
        path: logical.display().to_string(),
        detail: e.to_string(),
    };
    // Not created: a store that is not there is no copy of nothing.
    let mut conn = SqliteConnectOptions::new()
        .filename(source)
        .busy_timeout(BUSY)
        .connect()
        .await
        .map_err(|e| failed(&e))?;
    let held = lock_and_read(&mut conn, fs, logical).await;
    let _ = conn.close().await;
    held.map_err(|e| match e {
        Held::Busy => StoreOpenError::InUse {
            path: logical.display().to_string(),
        },
        Held::Failed(detail) => failed(&detail),
    })
}

/// Why the held read did not give the bytes.
enum Held {
    Busy,
    Failed(String),
}

impl From<sqlx::Error> for Held {
    fn from(error: sqlx::Error) -> Held {
        // SQLite's result code, extended or not: its low byte is the
        // primary code, 5 for busy and 6 for locked.
        let locked = error
            .as_database_error()
            .and_then(|e| e.code()?.parse::<i64>().ok())
            .is_some_and(|code| matches!(code & 0xff, 5 | 6));
        if locked {
            Held::Busy
        } else {
            Held::Failed(error.to_string())
        }
    }
}

/// With the log checkpointed and truncated and the write lock taken on
/// `conn`: the file's bytes and the records of every table. The lock is let
/// go (rolled back) after.
async fn lock_and_read(
    conn: &mut sqlx::SqliteConnection,
    fs: &dyn Fs,
    logical: &Path,
) -> Result<(Vec<u8>, Records), Held> {
    let (busy, _, _): (i64, i64, i64) = sqlx::query_as("PRAGMA wal_checkpoint(TRUNCATE)")
        .fetch_one(&mut *conn)
        .await?;
    if busy != 0 {
        return Err(Held::Busy);
    }
    sqlx::query("BEGIN IMMEDIATE").execute(&mut *conn).await?;
    let bytes = fs.read(logical).map_err(|e| Held::Failed(e.to_string()));
    let counted = count(&mut *conn).await;
    sqlx::query("ROLLBACK").execute(&mut *conn).await?;
    Ok((bytes?, counted?))
}

/// The file at `to` (`target` on disk) holds exactly `held` and is intact
/// by SQLite's own check, read without changing anything beside it.
async fn verify(
    fs: &dyn Fs,
    to: &Path,
    target: &Path,
    held: &[u8],
    counted: &Records,
) -> Result<(), String> {
    let back = fs.read(to).map_err(|e| e.to_string())?;
    if back != held {
        return Err("the copy read back differs from the store as committed".to_string());
    }
    let mut conn = SqliteConnectOptions::new()
        .filename(target)
        .read_only(true)
        .immutable(true)
        .connect()
        .await
        .map_err(|e| e.to_string())?;
    let rows: Result<Vec<String>, _> = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_all(&mut conn)
        .await;
    let _ = conn.close().await;
    let rows = rows.map_err(|e| e.to_string())?;
    match rows.as_slice() {
        [only] if only == "ok" => {}
        damage => return Err(format!("SQLite's integrity check: {}", damage.join("; "))),
    }
    // The records of every table, the store's and the copy's, equal.
    let copy = records(target, true).await?;
    if &copy != counted {
        return Err(format!(
            "the records of the copy differ from the store's: {copy:?} against {counted:?}"
        ));
    }
    Ok(())
}
