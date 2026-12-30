//! Moving the task lists and the registry from the older directory
//! (`~/.ctxloom`, where taskloom's data was kept among ctxloom's own files)
//! into taskloom's own (`~/.taskloom`): what `taskloom manage migrate home`
//! does, and the only thing that does it: no command runs it by itself.
//!
//! **All or nothing**, and only one place is ever valid: `~/.taskloom/projects`
//! (the new place) is made by one rename, last; until it is there the
//! registry crate's guard refuses every command that would start a list or
//! name a project (`project-registry-not-moved`).
//!
//! 1. **Look at everything.** The older registry's lock is taken, and the
//!    lock of every list (`state.db.lock`, exclusively), and all are held to
//!    the end. Every obstacle is found and named, all together, and if there
//!    is one nothing is changed: a list in use, one that is a link, a project
//!    directory that is a link, has a name that is no name or cannot be read,
//!    a directory registered for two projects, a registry this build cannot
//!    read, something already in the new place, a list and a list set aside
//!    both. (Enough room is not asked up front: the file system seam has no
//!    way; a full disk fails step 2, before any old list is touched.)
//! 2. **Prepare.** Beside the new place, in `~/.taskloom/.projects.preparing`
//!    (the same file system), every list is copied whole as committed
//!    ([`SqliteStores::copy_store`]: never opened through the library, so an
//!    older format, or a ledger behind this build's, is copied as it is and
//!    never migrated or backed up on the old side) and checked: read back
//!    equal, SQLite's own integrity check, and the export of old and copy
//!    equal where this build can export the old list. The side files that are
//!    taskloom's (`state.db.pre-*`, the export and digest of a crossing) are
//!    copied, and the registry with its old names is written, all new. A
//!    prepared directory a killed run left is removed and made afresh, whole:
//!    it holds nothing that is not made again from the old files.
//! 3. **Set aside.** Each old list is renamed `state.db.moved-<UTC time>`
//!    (and its log and shared memory), and a DIRECTORY `state.db` with a note
//!    naming the new place is put there (made whole beforehand, renamed into
//!    place), so an older taskloom, or a session of one, fails with an error
//!    instead of starting an empty list.
//! 4. **One rename** makes the prepared directory the new place.
//!
//! A run after a kill takes as the source of each list its `state.db` where
//! that is a file, else the file set aside, and goes on from the top. How
//! each case between a kill and the next run ends:
//! - the prepared directory is partial or stale: removed and rebuilt;
//! - an old taskloom wrote to a list not yet set aside: the next run copies
//!   the file as it is then, so the write is in the new list;
//! - an old taskloom opened `state.db` in the gap between the file's setting
//!   aside and its note (a kill exactly there) and made a list of its own:
//!   the project has a list and a list set aside, which is named, nothing
//!   decided, nothing changed (the two are never merged);
//! - a connection that ignores the lock (a build before the lock) can write
//!   into a list while it is copied, and into `state.db.moved-*` after: such
//!   a write after the copy is in the file set aside and not in the new list.
//!
//! Nothing old is deleted; ctxloom's own directories are neither entered nor
//! listed, and a finished move run again looks at no note directory.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use coded_diagnostic::Report;
use file_system::{Fs, Kind, Open, Perms};
use os::Mode;
use ports::StoreExport;
use project_registry::files::{self, Index};
use project_registry::LOCK_WAIT;
use task_store_sqlite::SqliteStores;
use task_store_sqlite::{held_by, ExclusiveLock, StoreOpenError, MOVED_NOTE};

use crate::error::MigrateError;
use crate::{Taskloom, DESCRIPTOR_SETS};

/// What a list is called in its project's directory.
const STORE: &str = "state.db";

/// What a list's old file is called when it is set aside: this, then the UTC
/// time.
const MOVED: &str = "state.db.moved-";

/// The note directory, whole, until it is renamed to `state.db`.
const NOTE: &str = ".state.db.note";

/// What a file being copied is called until it is whole.
const COPYING: &str = ".copying";

/// The new place, made beside where it goes.
const PREPARING: &str = ".projects.preparing";

/// The directory only its owner may enter.
const PRIVATE_DIR: Mode = Mode::from_bits(0o700);

/// What a move did, or with `dry_run` would.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct HomeMigration {
    /// Every project the older directory holds a list of taskloom's for,
    /// by id.
    pub projects: Vec<ProjectMove>,
    /// Everything that stops the move, all together: when there is any,
    /// nothing was changed.
    pub obstacles: Vec<Obstacle>,
    /// How many registry entries were moved.
    pub entries: usize,
    /// How many old names were moved.
    pub aliases: usize,
    /// Whether nothing was changed because it was only asked what would be.
    pub dry_run: bool,
}

/// One thing that stops the move, and the project it is of, if one.
#[derive(Clone, PartialEq, Debug)]
pub struct Obstacle {
    pub project: Option<String>,
    pub cause: Report,
}

/// One project's list.
#[derive(Clone, PartialEq, Debug)]
pub struct ProjectMove {
    pub id: String,
    /// Where the list is now, or would be.
    pub to: PathBuf,
    pub outcome: Outcome,
    /// How the list was checked, where it was copied; none where it was not.
    pub checked: Option<Check>,
    /// How many files beside the list were copied over.
    pub copied: usize,
}

/// How a copied list was checked: said in the report, so nobody believes
/// more than was done.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Check {
    /// The copy read back equal, byte for byte, and intact by SQLite's own
    /// check. The list could not be exported by this build (an older
    /// format, or a ledger behind this build's migrations, which is every
    /// list the build before wrote), so the export of old and copy was not
    /// compared.
    BytesAndIntegrity,
    /// The same, and the export of the old list and of the copy equal.
    BytesIntegrityAndExport,
}

/// What happened to a project's list.
#[derive(Clone, PartialEq, Debug)]
pub enum Outcome {
    /// Copied, checked, set aside, and in the new place.
    Moved,
    /// A preview: it would be moved.
    WouldMove,
    /// It was moved before: a directory is at the old path.
    AlreadyMoved,
    /// Not moved, nothing changed, because of an obstacle elsewhere.
    Waiting,
    /// Its own obstacle.
    Blocked(Report),
}

impl Taskloom {
    /// Move the lists and the registry of the older directory `from` (else
    /// [`Taskloom::older_dir`]) into the data directory, as the module's
    /// documentation says; with `dry_run`, only say what it would do,
    /// changing nothing and taking no lock. A source named with `from` that
    /// is not there is an error; the default one is "nothing to move".
    /// Failing is not being stopped by an obstacle (named in the report,
    /// nothing changed): it is having no home, the older directory being the
    /// data directory, or a step that failed.
    pub fn migrate_home(
        &self,
        from: Option<&Path>,
        dry_run: bool,
    ) -> Result<HomeMigration, Report> {
        let fail = |e: MigrateError| Report::of(&e);
        let new = self.data_dir().ok_or(MigrateError::NoHome).map_err(fail)?;
        let old = match from {
            Some(from) if from.is_absolute() => from.to_path_buf(),
            Some(from) => self
                .fs
                .cwd()
                .map_err(|e| {
                    fail(MigrateError::Failed {
                        path: from.display().to_string(),
                        detail: e.to_string(),
                    })
                })?
                .join(from),
            None => self
                .older_dir()
                .ok_or(MigrateError::NoHome)
                .map_err(fail)?
                .to_path_buf(),
        };
        if same_place(&*self.fs, &old, new) {
            return Err(fail(MigrateError::SamePlace {
                path: old.display().to_string(),
            }));
        }
        let old = old.join("projects");
        if !self.fs.metadata(&old).is_ok_and(|m| m.kind == Kind::Dir) {
            if from.is_some() {
                return Err(fail(MigrateError::NoSource {
                    path: old.display().to_string(),
                }));
            }
            return Ok(HomeMigration {
                dry_run,
                ..HomeMigration::default()
            });
        }
        let mut run = Run {
            fs: Arc::clone(&self.fs),
            stores: SqliteStores::new(Arc::clone(&self.fs)),
            old,
            own: new.to_path_buf(),
            dry_run,
            stamp: utc_stamp(),
            registry_lock: None,
            locks: Vec::new(),
        };
        run.run()
    }
}

/// Whether `a` and `b` are one directory, as the host resolves them.
fn same_place(fs: &dyn Fs, a: &Path, b: &Path) -> bool {
    let resolved = |p: &Path| fs.canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    resolved(a) == resolved(b)
}

/// Now, in UTC, as a file name's suffix: `20261230T093000Z`.
fn utc_stamp() -> String {
    let now = time::OffsetDateTime::now_utc();
    format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    )
}

/// Where a list's source is.
#[derive(Clone, Debug)]
enum Source {
    /// `state.db`, a file: to be set aside.
    File,
    /// The file set aside by a run cut short.
    Aside(PathBuf),
}

/// A project with a list to move.
struct List {
    id: String,
    dir: PathBuf,
    source: Source,
    /// The names in its directory.
    names: Vec<String>,
}

impl List {
    fn store(&self) -> PathBuf {
        match &self.source {
            Source::File => self.dir.join(STORE),
            Source::Aside(path) => path.clone(),
        }
    }
}

/// One move, over the filesystem and the stores.
struct Run {
    fs: Arc<dyn Fs>,
    stores: SqliteStores,
    /// The older projects directory.
    old: PathBuf,
    /// taskloom's data directory.
    own: PathBuf,
    dry_run: bool,
    stamp: String,
    /// Held to the end.
    registry_lock: Option<files::Locked>,
    locks: Vec<ExclusiveLock>,
}

/// A step that failed, as a report.
fn step(path: &Path, error: &std::io::Error) -> Report {
    Report::of(&MigrateError::Failed {
        path: path.display().to_string(),
        detail: error.to_string(),
    })
}

fn unreadable(path: &Path, error: &std::io::Error) -> Report {
    Report::of(&MigrateError::Unreadable {
        path: path.display().to_string(),
        detail: error.to_string(),
    })
}

/// What the look at everything found.
#[derive(Default)]
struct Survey {
    lists: Vec<List>,
    obstacles: Vec<Obstacle>,
    registry: Index,
}

impl Run {
    fn new_place(&self) -> PathBuf {
        self.own.join("projects")
    }

    fn prepared(&self) -> PathBuf {
        self.own.join(PREPARING)
    }

    fn kind(&self, path: &Path) -> Option<Kind> {
        self.fs.symlink_metadata(path).ok().map(|m| m.kind)
    }

    fn run(&mut self) -> Result<HomeMigration, Report> {
        if self.kind(&self.new_place()).is_some() {
            return Ok(self.already());
        }
        let survey = self.look();
        if !survey.obstacles.is_empty() {
            return Ok(self.stopped(survey));
        }
        if self.dry_run {
            let projects = survey
                .lists
                .iter()
                .map(|l| self.project(l, Outcome::WouldMove, None, 0))
                .collect();
            return Ok(HomeMigration {
                projects,
                dry_run: true,
                ..HomeMigration::default()
            });
        }
        let (prepared, merged) = self.prepare(&survey)?;
        self.set_aside(&survey.lists)?;
        let (new, own) = (self.new_place(), self.own.clone());
        self.fs
            .rename_noreplace(&self.prepared(), &new)
            .and_then(|()| self.fs.sync_dir(&own))
            .map_err(|e| step(&new, &e))?;
        Ok(HomeMigration {
            projects: prepared,
            entries: merged.entries,
            aliases: merged.aliases,
            ..HomeMigration::default()
        })
    }

    fn project(
        &self,
        list: &List,
        outcome: Outcome,
        checked: Option<Check>,
        copied: usize,
    ) -> ProjectMove {
        ProjectMove {
            id: list.id.clone(),
            to: self.new_place().join(&list.id).join(STORE),
            outcome,
            checked,
            copied,
        }
    }

    /// The report of a run that found obstacles: all of them, and nothing
    /// changed.
    fn stopped(&self, survey: Survey) -> HomeMigration {
        let projects = survey
            .lists
            .iter()
            .map(|list| {
                let own = survey
                    .obstacles
                    .iter()
                    .find(|o| o.project.as_deref() == Some(&list.id));
                let outcome = match own {
                    Some(o) => Outcome::Blocked(o.cause.clone()),
                    None => Outcome::Waiting,
                };
                self.project(list, outcome, None, 0)
            })
            .collect();
        HomeMigration {
            projects,
            obstacles: survey.obstacles,
            dry_run: self.dry_run,
            ..HomeMigration::default()
        }
    }

    /// The new place is there. A finished move run again: every old list is
    /// a note directory, none is opened. Else lists are still unmoved at the
    /// old place while the new is valid, which is for a person to look at.
    fn already(&self) -> HomeMigration {
        let new = self.new_place();
        let mut report = HomeMigration {
            dry_run: self.dry_run,
            ..HomeMigration::default()
        };
        let mut unmoved = false;
        match self.fs.read_dir(&self.old) {
            Err(e) => report.obstacles.push(Obstacle {
                project: None,
                cause: unreadable(&self.old, &e),
            }),
            Ok(entries) => {
                for entry in entries {
                    let name = entry.name.to_string_lossy().to_string();
                    let state = self.old.join(&name).join(STORE);
                    let kind = if entry.kind == Kind::Dir || entry.kind == Kind::Symlink {
                        self.kind(&state)
                    } else {
                        None
                    };
                    let outcome = match kind {
                        Some(Kind::Dir) => Outcome::AlreadyMoved,
                        Some(_) => {
                            unmoved = true;
                            Outcome::Waiting
                        }
                        None => continue,
                    };
                    report.projects.push(ProjectMove {
                        to: new.join(&name).join(STORE),
                        id: name,
                        outcome,
                        checked: None,
                        copied: 0,
                    });
                }
            }
        }
        if unmoved || self.kind(&new) == Some(Kind::Symlink) {
            report.obstacles.push(Obstacle {
                project: None,
                cause: Report::of(&MigrateError::NewPlaceExists {
                    path: new.display().to_string(),
                }),
            });
        }
        report
    }

    /// Look at everything, and lock it.
    fn look(&mut self) -> Survey {
        let mut survey = Survey::default();
        let obstacle = |survey: &mut Survey, project: Option<&str>, cause: Report| {
            survey.obstacles.push(Obstacle {
                project: project.map(str::to_string),
                cause,
            });
        };
        if !self.dry_run {
            match files::lock(&*self.fs, &self.old, LOCK_WAIT) {
                Ok(lock) => self.registry_lock = Some(lock),
                Err(e) => obstacle(&mut survey, None, Report::of(&e)),
            }
        }
        match files::read(&*self.fs, &self.old) {
            Ok(registry) => {
                for conflict in conflicts(&registry) {
                    obstacle(
                        &mut survey,
                        None,
                        Report::of(&MigrateError::Conflict {
                            path: conflict.0,
                            ids: conflict.1.join(", "),
                        }),
                    );
                }
                survey.registry = registry;
            }
            Err(e) => obstacle(&mut survey, None, Report::of(&e)),
        }
        let entries = match self.fs.read_dir(&self.old) {
            Ok(entries) => entries,
            Err(e) => {
                obstacle(&mut survey, None, unreadable(&self.old, &e));
                Vec::new()
            }
        };
        for entry in entries {
            let name = entry.name.to_string_lossy().to_string();
            if name == "index.yaml" || name.starts_with("index.yaml.") {
                continue;
            }
            let dir = self.old.join(&name);
            if !matches!(entry.kind, Kind::Dir | Kind::Symlink) {
                continue;
            }
            let names = match self.fs.read_dir(&dir) {
                Ok(entries) => entries
                    .into_iter()
                    .map(|e| e.name.to_string_lossy().to_string())
                    .collect::<Vec<_>>(),
                Err(e) => {
                    // A directory that cannot be read may hold a list:
                    // never read as empty.
                    obstacle(&mut survey, Some(&name), unreadable(&dir, &e));
                    continue;
                }
            };
            if !names.iter().any(|n| n.starts_with(STORE)) {
                continue;
            }
            if entry.kind == Kind::Symlink {
                let cause = Report::of(&MigrateError::Link {
                    path: dir.display().to_string(),
                });
                obstacle(&mut survey, Some(&name), cause);
                continue;
            }
            if !files::is_id(&name) {
                let cause = Report::of(&MigrateError::BadName {
                    path: dir.display().to_string(),
                });
                obstacle(&mut survey, Some(&name), cause);
                continue;
            }
            self.look_at(&mut survey, name, dir, names);
        }
        survey
    }

    /// One project's directory: its list, set aside or not, and its lock.
    fn look_at(&mut self, survey: &mut Survey, id: String, dir: PathBuf, names: Vec<String>) {
        let state = dir.join(STORE);
        let aside = names
            .iter()
            .filter(|n| n.starts_with(MOVED))
            .max()
            .map(|n| dir.join(n));
        let source = match (self.kind(&state), aside) {
            (Some(Kind::File), None) => Source::File,
            (Some(Kind::File), Some(aside)) => {
                let cause = Report::of(&MigrateError::BothLists {
                    id: id.clone(),
                    list: state.display().to_string(),
                    aside: aside.display().to_string(),
                });
                survey.obstacles.push(Obstacle {
                    project: Some(id.clone()),
                    cause,
                });
                survey.lists.push(List {
                    id,
                    dir,
                    source: Source::File,
                    names,
                });
                return;
            }
            (Some(Kind::Symlink | Kind::Other), _) => {
                let cause = Report::of(&MigrateError::Link {
                    path: state.display().to_string(),
                });
                survey.obstacles.push(Obstacle {
                    project: Some(id),
                    cause,
                });
                return;
            }
            (Some(Kind::Dir) | None, Some(aside)) if self.kind(&aside) == Some(Kind::File) => {
                Source::Aside(aside)
            }
            // A list moved without a trace of its source, or none at all.
            _ => return,
        };
        let list = List {
            id: id.clone(),
            dir,
            source,
            names,
        };
        if matches!(list.source, Source::File) {
            let store = list.store();
            let held = if self.dry_run {
                held_by(&*self.fs, &store).map(|h| h.map(|holder| (holder, None)))
            } else {
                match ExclusiveLock::take(Arc::clone(&self.fs), &store) {
                    Ok(lock) => {
                        self.locks.push(lock);
                        Ok(None)
                    }
                    Err(StoreOpenError::Held { lock, holder }) => {
                        Ok(Some((holder.unwrap_or_default(), Some(lock))))
                    }
                    Err(other) => Err(other),
                }
            };
            match held {
                Ok(None) => {}
                Ok(Some((holder, lock))) => {
                    let lock = lock
                        .unwrap_or_else(|| list.dir.join("state.db.lock").display().to_string());
                    survey.obstacles.push(Obstacle {
                        project: Some(id.clone()),
                        cause: Report::of(&StoreOpenError::Held {
                            lock,
                            holder: Some(holder).filter(|h| !h.is_empty()),
                        }),
                    });
                }
                Err(other) => survey.obstacles.push(Obstacle {
                    project: Some(id.clone()),
                    cause: Report::of(&other),
                }),
            }
        }
        survey.lists.push(list);
    }

    /// Step 2: the lists, their side files and the registry, copied and
    /// checked, in the prepared directory, new; the notes made whole.
    fn prepare(&mut self, survey: &Survey) -> Result<(Vec<ProjectMove>, files::Merged), Report> {
        let prepared = self.prepared();
        match self.kind(&prepared) {
            Some(Kind::Dir) => self.fs.remove_dir_all(&prepared),
            Some(_) => self.fs.remove_file(&prepared),
            None => Ok(()),
        }
        .map_err(|e| step(&prepared, &e))?;
        self.fs
            .create_dir_all(&prepared, PRIVATE_DIR)
            .map_err(|e| step(&prepared, &e))?;
        let mut projects = Vec::new();
        for list in &survey.lists {
            let into = prepared.join(&list.id);
            self.fs
                .create_dir_all(&into, PRIVATE_DIR)
                .map_err(|e| step(&into, &e))?;
            let copy = into.join(STORE);
            let source = list.store();
            self.stores.copy_store(&source, &copy)?;
            let checked = self.exports_equal(&source, &copy);
            self.remove_log_of(&copy);
            if matches!(list.source, Source::Aside(_)) {
                // What the raw opens of the file set aside left beside it:
                // its own log and shared memory are named otherwise, so
                // these are this run's.
                self.remove_log_of(&source);
            }
            let checked = checked?;
            let mut beside = 0;
            for name in list.names.iter().filter(|n| is_beside(n)) {
                let from = list.dir.join(name);
                if self.kind(&from) == Some(Kind::File) {
                    self.copy_file(&from, &into.join(name), &into)
                        .map_err(|e| step(&from, &e))?;
                    beside += 1;
                }
            }
            self.fs.sync_dir(&into).map_err(|e| step(&into, &e))?;
            self.make_note(list)?;
            projects.push(self.project(list, Outcome::Moved, Some(checked), beside));
        }
        let entries = &survey.registry.projects;
        let merged = files::merge(&*self.fs, &prepared, entries, &survey.registry.aliases)
            .map_err(|e| Report::of(&e))?;
        files::ensure(&*self.fs, &prepared).map_err(|e| Report::of(&e))?;
        self.fs
            .sync_dir(&prepared)
            .map_err(|e| step(&prepared, &e))?;
        Ok((projects, merged))
    }

    /// The note directory of a list, whole beside its place (the stamp of
    /// the file set aside, if one is).
    fn make_note(&self, list: &List) -> Result<(), Report> {
        let note = list.dir.join(NOTE);
        if self.kind(&note).is_some() {
            self.fs.remove_dir_all(&note).map_err(|e| step(&note, &e))?;
        }
        let stamp = match &list.source {
            Source::File => self.stamp.clone(),
            Source::Aside(path) => path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_prefix(MOVED))
                .unwrap_or(&self.stamp)
                .to_string(),
        };
        let new_store = self.new_place().join(&list.id).join(STORE);
        self.fs
            .create_dir_all(&note, PRIVATE_DIR)
            .map_err(|e| step(&note, &e))?;
        let readme = note.join(MOVED_NOTE);
        self.fs
            .write_atomic(
                &readme,
                note_text(&new_store, &stamp).as_bytes(),
                Perms::Exact(Mode::PRIVATE_FILE),
            )
            .and_then(|()| self.fs.sync_dir(&note))
            .map_err(|e| step(&readme, &e))
    }

    /// Step 3: each old list set aside, its note put in its place at once.
    fn set_aside(&self, lists: &[List]) -> Result<(), Report> {
        for list in lists {
            let state = list.dir.join(STORE);
            let stamp = match &list.source {
                Source::File => self.stamp.clone(),
                Source::Aside(path) => path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .and_then(|n| n.strip_prefix(MOVED))
                    .unwrap_or(&self.stamp)
                    .to_string(),
            };
            if matches!(list.source, Source::File) {
                let aside = list.dir.join(format!("{MOVED}{stamp}"));
                self.fs
                    .rename(&state, &aside)
                    .map_err(|e| step(&state, &e))?;
            }
            // The gap an old build could make a list of its own in: the
            // note goes there at once.
            if self.kind(&state).is_none() {
                let note = list.dir.join(NOTE);
                self.fs
                    .rename_noreplace(&note, &state)
                    .and_then(|()| self.fs.sync_dir(&list.dir))
                    .map_err(|e| step(&state, &e))?;
            } else {
                let _ = self.fs.remove_dir_all(&list.dir.join(NOTE));
            }
            for suffix in ["-wal", "-shm"] {
                let beside = list.dir.join(format!("{STORE}{suffix}"));
                if self.kind(&beside).is_some() {
                    let aside = list.dir.join(format!("{STORE}{suffix}.moved-{stamp}"));
                    self.fs
                        .rename(&beside, &aside)
                        .map_err(|e| step(&beside, &e))?;
                }
            }
        }
        Ok(())
    }

    /// The log and shared memory a read of the copy left, removed.
    fn remove_log_of(&self, copy: &Path) {
        for suffix in ["-wal", "-shm"] {
            let mut name = copy.as_os_str().to_owned();
            name.push(suffix);
            let _ = self.fs.remove_file(Path::new(&name));
        }
    }

    /// The old list's export and the copy's equal: where this build can
    /// export the old list. A list written by an older build, or one whose
    /// ledger is behind this build's migrations (every list the installed
    /// build wrote), it cannot, and the copy was compared byte for byte
    /// and by SQLite's own check alone: the report says so.
    fn exports_equal(&mut self, store: &Path, copy: &Path) -> Result<Check, Report> {
        let mut older = Vec::new();
        if !matches!(
            self.stores.export(store, DESCRIPTOR_SETS, &mut older),
            Ok(Some(_))
        ) {
            return Ok(Check::BytesAndIntegrity);
        }
        let mut made = Vec::new();
        let exported = self.stores.export(copy, DESCRIPTOR_SETS, &mut made);
        if exported.is_ok() && made == older {
            return Ok(Check::BytesIntegrityAndExport);
        }
        Err(Report::of(&MigrateError::ExportsDiffer {
            old: store.display().to_string(),
            copy: copy.display().to_string(),
        }))
    }

    /// `from` copied to the new file `to`, whole, by a name of its own
    /// until it is, never over anything, and read back equal.
    fn copy_file(&self, from: &Path, to: &Path, new: &Path) -> std::io::Result<()> {
        let mut copying = to.as_os_str().to_owned();
        copying.push(COPYING);
        let copying = PathBuf::from(copying);
        let _ = self.fs.remove_file(&copying);
        let bytes = self.fs.read(from)?;
        let mut file = self
            .fs
            .open(&copying, Open::CreateNew(Mode::PRIVATE_FILE))?;
        std::io::Write::write_all(&mut file, &bytes)?;
        file.sync_all()?;
        drop(file);
        if self.fs.read(&copying)? != bytes {
            return Err(std::io::Error::other("the copy read back differs"));
        }
        self.fs.rename_noreplace(&copying, to)?;
        self.fs.sync_dir(new)
    }
}

/// The paths the registry holds under more than one id, each once, by path,
/// with the ids sorted.
fn conflicts(registry: &Index) -> Vec<(String, Vec<String>)> {
    let mut by_path: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for entry in &registry.projects {
        let ids = by_path.entry(entry.path.as_str()).or_default();
        if !ids.contains(&entry.project_id.as_str()) {
            ids.push(&entry.project_id);
        }
    }
    by_path
        .into_iter()
        .filter(|(_, ids)| ids.len() > 1)
        .map(|(path, mut ids)| {
            ids.sort_unstable();
            (
                path.to_string(),
                ids.into_iter().map(str::to_string).collect(),
            )
        })
        .collect()
}

/// Whether a file beside a list is taskloom's to carry over: a backup of
/// it (with the log and shared memory of one), and the export and digest of
/// a crossing. Not the list itself, its log, its lock or its holder's
/// record, nor what this move makes.
fn is_beside(name: &str) -> bool {
    name.starts_with("state.db.pre-")
        || name == "state.db.export.jsonl"
        || name == "state.db.digest.jsonl"
}

/// What the note at a moved list's old path says.
fn note_text(new_store: &Path, stamp: &str) -> String {
    format!(
        "This project's task list has moved.\n\n\
         It is now {}\n\
         (taskloom keeps its data in its own directory, {}).\n\n\
         The old file is kept beside this directory as {MOVED}{stamp}.\n\
         A taskloom that opens this path is an older build, or its TASKLOOM_HOME\n\
         still names the older directory: use the one that keeps its data there,\n\
         and unset TASKLOOM_HOME or point it at that directory.\n",
        new_store.display(),
        new_store
            .parent()
            .and_then(Path::parent)
            .and_then(Path::parent)
            .unwrap_or(new_store)
            .display(),
    )
}

#[cfg(test)]
#[path = "migrate.test.rs"]
mod tests;
