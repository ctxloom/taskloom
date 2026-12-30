//! A project's task store: angzarr-store-sqlite's [`SqliteStore`] at the
//! path the project names (`~/.taskloom/projects/<project-id>/state.db`),
//! opened on first use and held after, behind the [`TaskStores`] port.
//!
//! - The path is the caller's, on the [`Fs`] the stores are given: its
//!   directory is made through the seam, and SQLite opens the file where
//!   the seam says it is on disk ([`Fs::real_path`]), so a re-rooted
//!   filesystem holds the database (and its write-ahead log) too.
//! - [`SqliteStores::open`] opens it to write, creating its directory and
//!   the file (`connect::to_write`); `open_existing` opens it read-only
//!   (`connect::to_read`) and never creates it, finding no
//!   store where there is no file. Each holds the store it opened, for its
//!   project, until another is asked for; a store held to write serves a
//!   read. A store given up for another is closed first, and
//!   [`SqliteStores::close`] closes the one held, each waited for
//!   ([`SqliteStore::close`], ruling 131): when it returns its file holds
//!   every commit, with no log beside it. A store dropped instead is closed
//!   on the driver's thread whenever that runs, which a process that exits
//!   first never lets it do.
//! - Both migrate a store older than the build: angzarr-store-sqlite's
//!   every open does (the owner's ruling, 2026-10-31: both read and write
//!   migrate on startup), through angzarr-ports' `Migrations`, backing the
//!   store up beside itself first through its `Backup`
//!   (`state.db.pre-<applied level>-<UTC time>`), and refusing, untouched,
//!   a store newer than the build or one a migration failed or changed in
//!   (`angzarr-ports-store-newer-than-build`, `-migration-failed`,
//!   `-migration-changed`). ctxloom writes no SQL, and takes no backup of
//!   its own.
//! - A store an older build wrote is in a format this build cannot open
//!   (angzarr spec 2715504 changed a stored page's `sequence`, and angzarr
//!   rewrote migrations 0008 and 0010): its ledger lacks this format's
//!   first migration (0011). Its ledger is read before any open (`stand`)
//!   and it is refused, untouched, naming where the older build writes its
//!   export and fold digest beside it ([`StoreOpenError::NeedsExport`]),
//!   or, once both are there, the import ([`StoreOpenError::NeedsImport`]).
//!   It crosses through [`StoreCrossing`](ports::StoreCrossing) (the
//!   `crossing` module): the export landed in a fresh store beside it,
//!   then swapped in, the old store moved aside whole.
//! - A store written before angzarr-embedded (annals-store-sql's, its
//!   ledger only its first migration) is refused by both, keyed
//!   [`StoreOpenError::PredatesEmbedded`] with its `path` and the
//!   `backup` to move it to (`state.db.pre-embedded`), and left exactly
//!   as it was: never migrated in place (the owner's ruling D2). Its
//!   ledger is read before either open (`probe`), which
//!   migrates nothing.
//! - Every open to write holds the store's lock, `state.db.lock` beside it,
//!   SHARED while the store is open, waiting up to 10 s
//!   ([`SqliteStores::with_lock_wait`]) for an exclusive holder (a
//!   migration, [`ExclusiveLock`], which never waits) to let go, else
//!   refused [`StoreOpenError::Held`] naming the holder if it recorded one
//!   (`state.db.holder`). It is taken after the archive refusals, so an
//!   archive gets no lock file; a read-only open (`open_existing`, the
//!   check, the export) takes none and makes none. A process holding the
//!   exclusive lock opens through it ([`SqliteStores::open_through`]): the
//!   lock conflicts between open file descriptions even in one process.
//! - A store is its owner's alone (the owner's ruling, 2026-11-12): its
//!   directory 0700 (each one the open makes, and the store's own made so
//!   if it was not) and the file, with the `-wal` and `-shm` SQLite keeps
//!   beside it, 0600, set on every open, to write or to read, whatever the
//!   umask, so an existing store open to others is made its owner's on its
//!   next open. SQLite makes a later log and shared memory with the file's
//!   own mode. The modes are set through the seam, which sets none on
//!   Windows: there the profile's ACL holds the store. One that cannot be
//!   set fails the open ([`StoreOpenError::Restrict`]), the store closed.
//! - The stores take `&self` (angzarr-ports'), so the opener lends the
//!   store shared: a purge is the store's own [`Purge`](angzarr_ports::Purge),
//!   and a watch is its own [`Watch`] token, paired with which opening of
//!   the store answered it ([`WatchedStores`]), since tokens compare only
//!   from one connection.
//! - [`StoreCheck`] checks a database whole
//!   ([`SqliteStore::integrity_check`]), opened afresh and read-only.
//!   Damage is a key and its args, never English: the store's
//!   `angzarr-store-sqlite-damaged` (its `first` problem and how many
//!   `more`), or `angzarr-store-sqlite-damaged-file` for a file too damaged
//!   to open (SQLite's `errno`, and its own text as `ext_err_txt`). A
//!   failure to run the check is the store's error, a third party's text
//!   as `ext_err_txt` there too. No database is no damage.
//! - [`StoreExport`] writes a database whole as angzarr-store-transfer's
//!   JSONL (store-export-import.plan.md). A store the opens refuse (an
//!   older build's, one from before angzarr-embedded) is refused the
//!   same way; then its ledger is read without opening it and refused
//!   unless it is exactly the build's migration set, so nothing is
//!   migrated or backed up; then opened read-only.
//!   Nothing is written to its output unless every row passes.
//! - Errors are angzarr-ports' [`StoreError`]; this crate's own refusals
//!   travel in it as a cause, its code and args.

mod copy;
mod crossing;
mod error;
mod lock;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use angzarr_embedded::angzarr_store_sqlite::connect::{self, Settings};
use angzarr_embedded::angzarr_store_sqlite::{Integrity, SqlError, SqliteStore};
use angzarr_ports::{StoreError, Watch};
use angzarr_store_transfer::{check_ledger, descriptor_pool};
use coded_diagnostic::Report;
use file_system::Fs;
use os::Mode;
use ports::{
    Checked, Exported, HeldToken, Project, Standing, StoreCheck, StoreExport, TaskStores,
    WatchedStores,
};
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions, Connection};

#[cfg(any(test, feature = "test-support"))]
pub use error::diagnostic_samples;
pub use error::{StoreOpenError, EN_US};
pub use lock::{held_by, ExclusiveLock};
use lock::{take_shared, within, SharedLock, SHARED_WAIT};

/// A directory only its owner may enter: a store's, and each one its open
/// makes.
const PRIVATE_DIR: Mode = Mode::from_bits(0o700);

/// The files SQLite keeps beside a store in WAL mode, by the suffix on its
/// file name: its log and its shared memory.
const COMPANIONS: [&str; 2] = ["-wal", "-shm"];

/// The SQLite store of the project last asked for, held until another is.
pub struct SqliteStores {
    fs: Arc<dyn Fs>,
    held: Option<Held>,
    /// How many stores have been opened: the last one's handle.
    opened: u64,
    /// How long an ordinary open waits for the store's lock.
    lock_wait: Duration,
}

/// A store held open, and for what.
struct Held {
    path: PathBuf,
    /// Opened to write (created and migrated if need be), not read-only.
    writable: bool,
    /// Which opening this is, for its tokens ([`HeldToken::handle`]).
    handle: u64,
    store: SqliteStore,
    /// The store's shared lock, held as long as the store is open and let
    /// go after it closes. None for a read-only open (which takes none) and
    /// for a store opened through the caller's exclusive lock.
    _lock: Option<SharedLock>,
}

impl SqliteStores {
    /// The stores on `fs`, none opened yet.
    pub fn new(fs: Arc<dyn Fs>) -> SqliteStores {
        SqliteStores {
            fs,
            held: None,
            opened: 0,
            lock_wait: SHARED_WAIT,
        }
    }

    /// These stores with `wait` as how long an ordinary open waits for the
    /// store's lock (10 s by default), so a test need not.
    pub fn with_lock_wait(mut self, wait: Duration) -> SqliteStores {
        self.lock_wait = wait;
        self
    }

    /// The store `lock` holds exclusive, opened to write through it: taking
    /// the store's lock again here would conflict with `lock` itself, even
    /// in this process. `lock` must outlive the store.
    pub async fn open_through(&mut self, lock: &ExclusiveLock) -> Result<&SqliteStore, StoreError> {
        self.open_store(lock.store(), false).await
    }

    /// The store at `path` opened to write, under the shared lock unless
    /// the caller holds the exclusive one (`shared` false). Held after.
    async fn open_store(&mut self, path: &Path, shared: bool) -> Result<&SqliteStore, StoreError> {
        if let Some(held) = self.held.take() {
            if held.path == path && held.writable {
                return Ok(&self.held.insert(held).store);
            }
            release(held).await?;
        }
        create_parent(&*self.fs, path).map_err(unavailable)?;
        let real = real(&*self.fs, path).map_err(unavailable)?;
        refuse_if_unusable(&*self.fs, &real, path)
            .await
            .map_err(unavailable)?;
        // After the refusals: an archive is left byte for byte, no lock
        // file made beside it.
        let lock = if shared {
            let pause = &mut within(path, self.lock_wait);
            Some(take_shared(Arc::clone(&self.fs), path, pause).map_err(unavailable)?)
        } else {
            None
        };
        let store = SqliteStore::over(connect::to_write(&real, &Settings::default()).await?);
        let store = private(&*self.fs, path, store).await?;
        Ok(&self.hold(path, true, store, lock).store)
    }

    /// `store`, just opened, held for `path` under a handle of its own.
    fn hold(
        &mut self,
        path: &Path,
        writable: bool,
        store: SqliteStore,
        lock: Option<SharedLock>,
    ) -> &mut Held {
        self.opened += 1;
        self.held.insert(Held {
            path: path.to_path_buf(),
            writable,
            handle: self.opened,
            store,
            _lock: lock,
        })
    }

    /// The store held for `project`, or the one at its path opened
    /// read-only (and migrated if need be) and held; `None` if there is
    /// none.
    async fn hold_existing(&mut self, project: &Project) -> Result<Option<&mut Held>, StoreError> {
        let path = &project.store;
        if let Some(held) = self.held.take() {
            if &held.path == path {
                return Ok(Some(self.held.insert(held)));
            }
            release(held).await?;
        }
        let real = real(&*self.fs, path).map_err(unavailable)?;
        refuse_if_unusable(&*self.fs, &real, path)
            .await
            .map_err(unavailable)?;
        match open_existing(&real).await? {
            Some(store) => {
                let store = private(&*self.fs, path, store).await?;
                Ok(Some(self.hold(path, false, store, None)))
            }
            None => Ok(None),
        }
    }

    /// Close the store held, if any, and wait for it to close
    /// ([`SqliteStore::close`]): once this returns, its file holds every
    /// commit and no log is left beside it (unless another connection still
    /// holds the file). Dropping the stores instead leaves that close to the
    /// driver's thread, which a process that exits first never lets run.
    pub async fn close(self) -> Result<(), StoreError> {
        match self.held {
            Some(held) => release(held).await,
            None => Ok(()),
        }
    }
}

impl SqliteStores {
    /// The records of every table of the database at `path`, read-only and
    /// never migrated; `immutable` when nothing is using it (its log is
    /// then not read). The file of no bytes has none, and no ledger.
    pub fn records(&mut self, path: &Path, immutable: bool) -> Result<Records, Report> {
        let fs = &*self.fs;
        let real = real(fs, path).map_err(|e| Report::of(&e))?;
        let failed = |detail: String| {
            Report::of(&StoreOpenError::Copy {
                path: path.display().to_string(),
                detail,
            })
        };
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_time()
                        .build()
                        .map_err(|e| failed(e.to_string()))?;
                    runtime
                        .block_on(copy::records(&real, immutable))
                        .map_err(failed)
                })
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        })
    }

    /// The database at `from` copied whole to the new file `to` (made
    /// 0600; one that is there is never overwritten), as it is committed:
    /// its log checkpointed and truncated into the file, then, with the
    /// write lock held so no writer changes it meanwhile, its bytes read,
    /// written and made durable. The copy is verified before this returns:
    /// read back equal to the bytes read, and intact by SQLite's own check.
    /// The library never opens `from`: a store of an older format, or one
    /// behind this build's migrations, is copied as it is, never migrated or
    /// backed up. A store another connection is writing is refused
    /// ([`StoreOpenError::InUse`]), and no copy is left behind on any
    /// failure. Synchronous, on a runtime of its own on a thread of its own,
    /// as the check is.
    pub fn copy_store(&mut self, from: &Path, to: &Path) -> Result<Records, Report> {
        let fs = &*self.fs;
        let source = real(fs, from).map_err(|e| Report::of(&e))?;
        let target = real(fs, to).map_err(|e| Report::of(&e))?;
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_time()
                        .build()
                        .map_err(|e| StoreOpenError::NoRuntime {
                            detail: e.to_string(),
                        })?;
                    runtime.block_on(copy::copy(fs, from, &source, to, &target))
                })
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        })
        .map_err(|e| Report::of(&e))
    }
}

pub use copy::Records;

/// `held`, closed and waited for: a store given up (for another, or by
/// [`SqliteStores::close`]) is done with its file before anything else is.
async fn release(held: Held) -> Result<(), StoreError> {
    held.store.close().await
}

impl TaskStores for SqliteStores {
    type Store = SqliteStore;

    /// The store at `project`'s path, opened to write under the store's
    /// shared lock: its directory and file created and migrated if need
    /// be. Held after.
    async fn open(&mut self, project: &Project) -> Result<&SqliteStore, StoreError> {
        self.open_store(&project.store, true).await
    }

    /// The store at `project`'s path, held or opened read-only; `None` if
    /// there is no file there, and nothing is made. One with migrations
    /// pending is backed up and migrated by the open.
    async fn open_existing(
        &mut self,
        project: &Project,
    ) -> Result<Option<&SqliteStore>, StoreError> {
        Ok(self.hold_existing(project).await?.map(|held| &held.store))
    }
}

impl WatchedStores for SqliteStores {
    /// The change token of `project`'s store, read through the store held
    /// for it (or one opened read-only and held); `None` where there is no
    /// database.
    async fn change_token(&mut self, project: &Project) -> Result<Option<HeldToken>, StoreError> {
        let Some(held) = self.hold_existing(project).await? else {
            return Ok(None);
        };
        Ok(Some(HeldToken {
            handle: held.handle,
            change: held.store.change_token().await?,
        }))
    }
}

impl StoreCheck for SqliteStores {
    /// The database at `store`, opened afresh and read-only, checked whole.
    /// Synchronous, as the project commands are, on a runtime of its own
    /// on a thread of its own, since its caller may be on one already.
    fn check(&mut self, logical: &Path) -> Result<Checked, Report> {
        let fs = &*self.fs;
        let store = &real(fs, logical).map_err(|e| ported(&e.cause()))?;
        std::thread::scope(|scope| {
            let checking = scope.spawn(|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_time()
                    .build()
                    .map_err(|e| {
                        ported(
                            &StoreOpenError::NoRuntime {
                                detail: e.to_string(),
                            }
                            .cause(),
                        )
                    })?;
                runtime.block_on(async {
                    // A store this build must refuse is refused before any open.
                    refuse_if_unusable(fs, store, logical)
                        .await
                        .map_err(|e| ported(&e.cause()))?;
                    check(store).await.map_err(|e| report(&e))
                })
            });
            checking
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        })
    }
}

impl StoreExport for SqliteStores {
    /// The database at `store`, its ledger judged first without opening
    /// it, then opened read-only and exported whole. Synchronous, on a
    /// runtime of its own on a thread of its own, as the check is.
    fn export(
        &mut self,
        logical: &Path,
        descriptors: &[&[u8]],
        out: &mut dyn std::io::Write,
    ) -> Result<Option<Exported>, Report> {
        let fs = &*self.fs;
        let store = &real(fs, logical).map_err(|e| ported(&e.cause()))?;
        // Written on the export's own thread into memory (the caller's
        // writer need not be `Send`), then handed over whole.
        let mut file = Vec::new();
        let exported = std::thread::scope(|scope| {
            let exporting = scope.spawn(|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_time()
                    .build()
                    .map_err(|e| {
                        ported(
                            &StoreOpenError::NoRuntime {
                                detail: e.to_string(),
                            }
                            .cause(),
                        )
                    })?;
                runtime.block_on(async {
                    // An older build's store is the older build's to
                    // export, and one from before angzarr-embedded is an
                    // archive: each refused with its own remedy, before
                    // the ledger check, and before any open.
                    refuse_if_unusable(fs, store, logical)
                        .await
                        .map_err(|e| ported(&e.cause()))?;
                    export(store, descriptors, &mut file).await
                })
            });
            exporting
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        })?;
        out.write_all(&file)
            .and_then(|()| out.flush())
            .map_err(|e| {
                ported(
                    &StoreOpenError::NoOutput {
                        detail: e.to_string(),
                    }
                    .cause(),
                )
            })?;
        Ok(exported)
    }
}

/// The database at `path` exported to `out`, and closed; none if there is
/// none. Its
/// ledger is read first, without opening it (`connect::ledger_at`),
/// and must be exactly the build's set ([`check_ledger`]), so the open
/// that follows migrates nothing.
async fn export(
    path: &Path,
    descriptors: &[&[u8]],
    out: &mut Vec<u8>,
) -> Result<Option<Exported>, Report> {
    let ledger = connect::ledger_at(path, &Settings::default()).await;
    let Some(ledger) = ledger.map_err(|e| report(&e))? else {
        return Ok(None);
    };
    check_ledger(&SqliteStore::build_migrations(), &ledger).map_err(|e| Report::of(&e))?;
    let pool = descriptor_pool(descriptors).map_err(|e| Report::of(&e))?;
    let Some(store) = open_existing(path).await.map_err(|e| report(&e))? else {
        return Ok(None);
    };
    let end = angzarr_store_transfer::export(&store, &pool, out)
        .await
        .map_err(|e| Report::of(&e))?;
    store.close().await.map_err(|e| report(&e))?;
    Ok(Some(Exported {
        records: end.records.0,
        streams: end.streams.len() as u64,
    }))
}

/// The store at `real`, opened read-only (and migrated if need be, as
/// every open is); `None` if there is no file there.
async fn open_existing(real: &Path) -> Result<Option<SqliteStore>, StoreError> {
    Ok(connect::to_read(real, &Settings::default())
        .await?
        .map(SqliteStore::over))
}

/// The database at `path`, checked read-only, and closed; absent if there
/// is none. A file too damaged to open is damage, not a failure to check.
async fn check(path: &Path) -> Result<Checked, StoreError> {
    let damaged_file = SqlError::DamagedFile {
        errno: 0,
        detail: String::new(),
    }
    .code();
    let mut store = match open_existing(path).await {
        Ok(Some(store)) => store,
        Ok(None) => return Ok(Checked::Absent),
        Err(StoreError::Unavailable(cause)) if cause.code == damaged_file => {
            return Ok(Checked::Damaged(ported(&cause)));
        }
        Err(error) => return Err(error),
    };
    let integrity = store.integrity_check().await?;
    store.close().await?;
    Ok(match integrity {
        Integrity::Intact => Checked::Intact,
        Integrity::Damaged(damage) => Checked::Damaged(ported(&angzarr_ports::Cause::new(
            damage.code(),
            damage.args(),
        ))),
    })
}

/// The note in the directory a moved list leaves at its `state.db`
/// (`manage migrate home`), naming where the list is now.
pub const MOVED_NOTE: &str = "README.txt";

/// The first migration of the store format this build reads
/// (angzarr-store-sqlite's 0011, `import`): a ledger without it is a store
/// an older build wrote, in a format this build cannot open (spec 2715504
/// changed a stored page's `sequence`, and angzarr rewrote migrations 0008
/// and 0010), however old.
const FORMAT_FROM: i64 = 11;

/// Where the store at `real` (`path` as the caller names it) stands,
/// judged before any open, which would migrate it, back it up or make
/// files beside it:
///
/// - moved: a directory there holding the note a move of the list to
///   taskloom's own directory leaves, refused so no build starts an empty
///   list in its place (a directory without the note is no database either,
///   and is the store's own to refuse when it is opened);
/// - absent: no file there;
/// - annals-store-sql's, a store from before angzarr-embedded (ruling D2),
///   refused naming its backup: its ledger holds only the first migration,
///   which annals-store-sql's first is blob-identical to;
/// - an older build's ([`FORMAT_FROM`] not in its ledger): older, its
///   export and digest beside it, else refused naming where the older
///   build writes them;
/// - else current: the open migrates or refuses it as angzarr-store-sqlite
///   does.
///
/// The ledger is read on a connection that changes nothing, without the
/// library's open: `immutable` where no log holds commits, so SQLite makes
/// no `-wal` or `-shm` beside a store in WAL mode and takes no lock. What
/// cannot be read at all (no database, damage) is the store's own to
/// refuse when it is opened.
async fn stand(fs: &dyn Fs, real: &Path, path: &Path) -> Result<Standing, StoreOpenError> {
    let note = path.join(MOVED_NOTE);
    let moved = fs
        .symlink_metadata(path)
        .is_ok_and(|m| m.kind == file_system::Kind::Dir)
        && fs.exists(&note).unwrap_or(false);
    if moved {
        return Err(StoreOpenError::Moved {
            path: path.display().to_string(),
            note: note.display().to_string(),
        });
    }
    if !fs.exists(path).unwrap_or(true) {
        return Ok(Standing::Absent);
    }
    let logged = fs
        .metadata(&sibling(path, "-wal"))
        .is_ok_and(|log| log.len > 0);
    let Some(versions) = probe(real, !logged).await else {
        return Ok(Standing::Current);
    };
    if versions == [1] {
        return Err(StoreOpenError::PredatesEmbedded {
            path: path.display().to_string(),
            backup: sibling(path, ".pre-embedded").display().to_string(),
        });
    }
    if versions.is_empty() || versions.contains(&FORMAT_FROM) {
        return Ok(Standing::Current);
    }
    let export = sibling(path, crossing::EXPORT);
    let digest = sibling(path, crossing::DIGEST);
    let beside = |file: &Path| fs.exists(file).unwrap_or(false);
    if beside(&export) && beside(&digest) {
        return Ok(Standing::Older { export, digest });
    }
    Err(StoreOpenError::NeedsExport {
        path: path.display().to_string(),
        export: export.display().to_string(),
        digest: digest.display().to_string(),
    })
}

/// The store at `real` (`path` as the caller names it) refused, untouched,
/// if this build cannot open it ([`stand`]): one from before
/// angzarr-embedded, or an older build's, its import named once its
/// export and digest are beside it.
async fn refuse_if_unusable(fs: &dyn Fs, real: &Path, path: &Path) -> Result<(), StoreOpenError> {
    match stand(fs, real, path).await? {
        Standing::Absent | Standing::Current => Ok(()),
        Standing::Older { .. } => Err(StoreOpenError::NeedsImport {
            path: path.display().to_string(),
        }),
    }
}

/// `path` with `suffix` appended to its file name.
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// The ledger's versions of the database at `real`, in order, read-only;
/// with `immutable` it is read as the file stands, touching nothing beside
/// it. `None` if it cannot be opened; none (empty) if it has no ledger: a
/// table that is not there, or a file that is no database, is the store's
/// own to refuse when it is opened.
async fn probe(real: &Path, immutable: bool) -> Option<Vec<i64>> {
    let mut conn = SqliteConnectOptions::new()
        .filename(real)
        .read_only(true)
        .immutable(immutable)
        .connect()
        .await
        .ok()?;
    let versions = sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
        .fetch_all(&mut conn)
        .await
        .unwrap_or_default();
    let _ = conn.close().await;
    Some(versions)
}

/// `error` as angzarr-embedded's diagnostics report it: its code, and its
/// args with each cause nested.
fn report(error: &StoreError) -> Report {
    ported(&angzarr_ports::Cause::new(error.code(), error.args()))
}

/// angzarr-ports' cause as coded-diagnostic's report.
fn ported(cause: &angzarr_ports::Cause) -> Report {
    cause
        .args
        .iter()
        .fold(Report::new(cause.code), |report, (name, arg)| match arg {
            angzarr_ports::Arg::Uint(n) => report.arg(*name, *n),
            angzarr_ports::Arg::Str(s) => report.arg(*name, s.as_str()),
            angzarr_ports::Arg::Cause(c) => {
                report.arg(*name, coded_diagnostic::Arg::Nested(Box::new(ported(c))))
            }
        })
}

/// Where the database at `path` is on disk, for SQLite to open.
fn real(fs: &dyn Fs, path: &Path) -> Result<PathBuf, StoreOpenError> {
    fs.real_path(path).map_err(|e| StoreOpenError::Unplaced {
        path: path.display().to_string(),
        detail: e.to_string(),
    })
}

/// `store`, opened at `path`, once its directory is 0700 and its file, log
/// and shared memory 0600; closed, and the failure, if a mode cannot be
/// set.
async fn private(fs: &dyn Fs, path: &Path, store: SqliteStore) -> Result<SqliteStore, StoreError> {
    match restrict(fs, path) {
        Ok(()) => Ok(store),
        Err(error) => {
            // The failure to make it private is the one said; the store is
            // closed, never dropped, either way.
            let _closed = store.close().await;
            Err(unavailable(error))
        }
    }
}

/// The store at `path` made its owner's: its directory 0700, the file, its
/// log and its shared memory 0600. A log or shared memory that is not there
/// is none to set.
fn restrict(fs: &dyn Fs, path: &Path) -> Result<(), StoreOpenError> {
    if let Some(dir) = path.parent() {
        set_mode(fs, dir, PRIVATE_DIR)?;
    }
    set_mode(fs, path, Mode::PRIVATE_FILE)?;
    for suffix in COMPANIONS {
        let companion = sibling(path, suffix);
        match fs.set_permissions(&companion, Mode::PRIVATE_FILE) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            set => set.map_err(|e| restrict_failed(&companion, &e))?,
        }
    }
    Ok(())
}

/// `path`'s mode set to `mode`, on `fs`.
fn set_mode(fs: &dyn Fs, path: &Path, mode: Mode) -> Result<(), StoreOpenError> {
    fs.set_permissions(path, mode)
        .map_err(|e| restrict_failed(path, &e))
}

/// The failure to set `path`'s mode.
fn restrict_failed(path: &Path, error: &io::Error) -> StoreOpenError {
    StoreOpenError::Restrict {
        path: path.display().to_string(),
        detail: error.to_string(),
    }
}

/// Make the directory the database at `path` goes in, on `fs`, and each one
/// above it that is missing, its owner's alone.
fn create_parent(fs: &dyn Fs, path: &Path) -> Result<(), StoreOpenError> {
    let Some(dir) = path.parent() else {
        return Ok(());
    };
    fs.create_dir_all(dir, PRIVATE_DIR)
        .map_err(|e| StoreOpenError::CreateDir {
            path: dir.display().to_string(),
            detail: e.to_string(),
        })
}

fn unavailable(error: StoreOpenError) -> StoreError {
    StoreError::Unavailable(error.cause())
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
