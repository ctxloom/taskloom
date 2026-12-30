//! A store copied whole and verified, over raw SQLite connections the
//! library's open never sees: the store copied from is never migrated,
//! backed up or refused for its format, whatever it is.

use std::fmt;
use std::io;
use std::path::Path;
use std::time::Duration;

use file_system::{Fs, Open};
use os::Mode;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions, Connection};

use crate::StoreOpenError;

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
) -> Result<(), StoreOpenError> {
    let failed = |e: &dyn fmt::Display| StoreOpenError::Copy {
        path: from.display().to_string(),
        detail: e.to_string(),
    };
    let held = read_held(fs, from, source).await?;
    // Never over anything: a file that is there is somebody's.
    let mut file = fs
        .open(to, Open::CreateNew(Mode::PRIVATE_FILE))
        .map_err(|e| failed(&e))?;
    let written = io::Write::write_all(&mut file, &held).and_then(|()| file.sync_all());
    drop(file);
    let verified = match written {
        Ok(()) => verify(fs, to, target, &held).await.map_err(|e| failed(&e)),
        Err(e) => Err(failed(&e)),
    };
    if verified.is_err() {
        let _ = fs.remove_file(to);
    }
    verified
}

/// The bytes of the database at `source` (`logical` to the caller), read
/// while its log is empty and the write lock is held.
async fn read_held(fs: &dyn Fs, logical: &Path, source: &Path) -> Result<Vec<u8>, StoreOpenError> {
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
/// `conn`: the file's bytes. The lock is let go (rolled back) after.
async fn lock_and_read(
    conn: &mut sqlx::SqliteConnection,
    fs: &dyn Fs,
    logical: &Path,
) -> Result<Vec<u8>, Held> {
    let (busy, _, _): (i64, i64, i64) = sqlx::query_as("PRAGMA wal_checkpoint(TRUNCATE)")
        .fetch_one(&mut *conn)
        .await?;
    if busy != 0 {
        return Err(Held::Busy);
    }
    sqlx::query("BEGIN IMMEDIATE").execute(&mut *conn).await?;
    let bytes = fs.read(logical).map_err(|e| Held::Failed(e.to_string()));
    sqlx::query("ROLLBACK").execute(&mut *conn).await?;
    bytes
}

/// The file at `to` (`target` on disk) holds exactly `held` and is intact
/// by SQLite's own check, read without changing anything beside it.
async fn verify(fs: &dyn Fs, to: &Path, target: &Path, held: &[u8]) -> Result<(), String> {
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
        [only] if only == "ok" => Ok(()),
        damage => Err(format!("SQLite's integrity check: {}", damage.join("; "))),
    }
}
