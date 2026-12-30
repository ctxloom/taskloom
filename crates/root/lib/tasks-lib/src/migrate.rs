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

/// What the registry is called, and what it is set aside as.
const REGISTRY: &str = "index.yaml";
const REGISTRY_MOVED: &str = "index.yaml.moved-";

/// The registry's note directory, whole, until it is renamed to `index.yaml`.
const REGISTRY_NOTE: &str = ".index.yaml.note";

/// Whether `stamp` is exactly what a move writes after `moved-`: 16
/// characters, `20261230T093000Z`. SQLite's own `-wal` and `-shm` beside a
/// file set aside are not.
fn stamp_ok(stamp: &str) -> bool {
    let b = stamp.as_bytes();
    b.len() == 16
        && b[..8].iter().all(u8::is_ascii_digit)
        && b[8] == b'T'
        && b[9..15].iter().all(u8::is_ascii_digit)
        && b[15] == b'Z'
}

/// The names among `names` that are exactly `prefix` and a stamp.
fn asides(names: &[String], prefix: &str) -> Vec<String> {
    let mut found: Vec<String> = names
        .iter()
        .filter(|n| n.strip_prefix(prefix).is_some_and(stamp_ok))
        .cloned()
        .collect();
    found.sort();
    found
}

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
    /// The older projects directory looked in, there or not.
    pub source: PathBuf,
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
    /// How many records the list held, in every table but the ledger's
    /// (counted in the source and in the copy, which are equal).
    pub records: Option<u64>,
    /// How many tasks the list held, where this build can read them.
    pub tasks: Option<u64>,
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
                source: old,
                ..HomeMigration::default()
            });
        }
        let source = old.clone();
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
        run.run().map(|report| HomeMigration { source, ..report })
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
    /// Where the registry was read: the file, or the one set aside.
    registry_from: Option<PathBuf>,
    /// A registry an old build made in the gap, which adds nothing: set
    /// apart as `index.yaml.stray-<time>`.
    stray_registry: Option<PathBuf>,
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
                .map(|l| self.project(l, Outcome::WouldMove, None, 0, None))
                .collect();
            return Ok(HomeMigration {
                projects,
                entries: survey.registry.projects.len(),
                aliases: survey.registry.aliases.len(),
                dry_run: true,
                ..HomeMigration::default()
            });
        }
        let (prepared, merged) = self.prepare(&survey)?;
        self.set_aside(&survey)?;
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
        records: Option<(u64, Option<u64>)>,
    ) -> ProjectMove {
        ProjectMove {
            id: list.id.clone(),
            to: self.new_place().join(&list.id).join(STORE),
            outcome,
            checked,
            copied,
            records: records.map(|(rows, _)| rows),
            tasks: records.and_then(|(_, tasks)| tasks),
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
                self.project(list, outcome, None, 0, None)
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
    /// a note directory, none is opened. Else something was made in the older
    /// place after the move (a list, a registry): named, with the way to
    /// carry it over.
    fn already(&self) -> HomeMigration {
        let new = self.new_place();
        let mut report = HomeMigration {
            dry_run: self.dry_run,
            ..HomeMigration::default()
        };
        let mut obstacle = |project: Option<String>, cause: MigrateError| {
            report.obstacles.push(Obstacle {
                project,
                cause: Report::of(&cause),
            });
        };
        let mut projects = Vec::new();
        match self.fs.read_dir(&self.old) {
            Err(e) => {
                let cause = MigrateError::Unreadable {
                    path: self.old.display().to_string(),
                    detail: e.to_string(),
                };
                obstacle(None, cause);
            }
            Ok(entries) => {
                for entry in entries {
                    let name = entry.name.to_string_lossy().to_string();
                    if name == REGISTRY && entry.kind == Kind::File {
                        let path = self.old.join(REGISTRY).display().to_string();
                        obstacle(None, MigrateError::StrayList { path });
                        continue;
                    }
                    let state = self.old.join(&name).join(STORE);
                    let kind = if entry.kind == Kind::Dir || entry.kind == Kind::Symlink {
                        self.kind(&state)
                    } else {
                        None
                    };
                    let outcome = match kind {
                        Some(Kind::Dir) => Outcome::AlreadyMoved,
                        Some(_) => {
                            let path = state.display().to_string();
                            obstacle(Some(name.clone()), MigrateError::StrayList { path });
                            Outcome::Waiting
                        }
                        None => continue,
                    };
                    projects.push(ProjectMove {
                        to: new.join(&name).join(STORE),
                        id: name,
                        outcome,
                        checked: None,
                        copied: 0,
                        records: None,
                        tasks: None,
                    });
                }
            }
        }
        if self.kind(&new) == Some(Kind::Symlink) {
            obstacle(
                None,
                MigrateError::NewPlaceExists {
                    path: new.display().to_string(),
                },
            );
        }
        report.projects = projects;
        report
    }

    fn push(survey: &mut Survey, project: Option<&str>, cause: Report) {
        survey.obstacles.push(Obstacle {
            project: project.map(str::to_string),
            cause,
        });
    }

    /// Look at everything, and lock it.
    fn look(&mut self) -> Survey {
        let mut survey = Survey::default();
        if !self.dry_run {
            match files::lock(&*self.fs, &self.old, LOCK_WAIT) {
                Ok(lock) => self.registry_lock = Some(lock),
                Err(e) => Self::push(&mut survey, None, Report::of(&e)),
            }
        }
        let entries = match self.fs.read_dir(&self.old) {
            Ok(entries) => entries,
            Err(e) => {
                Self::push(&mut survey, None, unreadable(&self.old, &e));
                Vec::new()
            }
        };
        let top: Vec<String> = entries
            .iter()
            .map(|e| e.name.to_string_lossy().to_string())
            .collect();
        self.look_at_registry(&mut survey, &top);
        for entry in entries {
            let name = entry.name.to_string_lossy().to_string();
            if name == REGISTRY
                || name.starts_with("index.yaml.")
                || name.starts_with(".index.yaml.")
            {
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
                    Self::push(&mut survey, Some(&name), unreadable(&dir, &e));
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
                Self::push(&mut survey, Some(&name), cause);
                continue;
            }
            if !files::is_id(&name) {
                let cause = Report::of(&MigrateError::BadName {
                    path: dir.display().to_string(),
                });
                Self::push(&mut survey, Some(&name), cause);
                continue;
            }
            self.look_at(&mut survey, name, dir, names);
        }
        if !survey.lists.is_empty()
            && survey.registry_from.is_none()
            && !survey.obstacles.iter().any(|o| o.project.is_none())
        {
            let cause = MigrateError::NoRegistry {
                path: self.old.display().to_string(),
            };
            Self::push(&mut survey, None, Report::of(&cause));
        }
        survey
    }

    /// The registry: the file, or the one set aside by a run cut short.
    fn look_at_registry(&mut self, survey: &mut Survey, top: &[String]) {
        let file = self.old.join(REGISTRY);
        let moved = asides(top, REGISTRY_MOVED);
        let source = match (self.kind(&file), moved.as_slice()) {
            (Some(Kind::File), []) => Some(file),
            (Some(Kind::File), [aside]) => self.two_registries(survey, &file, aside),
            (Some(Kind::Symlink | Kind::Other), _) => {
                let cause = Report::of(&MigrateError::Link {
                    path: file.display().to_string(),
                });
                Self::push(survey, None, cause);
                None
            }
            (_, [aside]) if self.kind(&self.old.join(aside)) == Some(Kind::File) => {
                Some(self.old.join(aside))
            }
            (_, []) => None,
            (_, several) => {
                let cause = Report::of(&MigrateError::SeveralLists {
                    id: "the registry".to_string(),
                    files: several.join(", "),
                });
                Self::push(survey, None, cause);
                None
            }
        };
        let Some(source) = source else { return };
        match files::read_file(&*self.fs, &source) {
            Ok(registry) => {
                for conflict in conflicts(&registry) {
                    let cause = Report::of(&MigrateError::Conflict {
                        path: conflict.0,
                        ids: conflict.1.join(", "),
                    });
                    Self::push(survey, None, cause);
                }
                survey.registry = registry;
                survey.registry_from = Some(source);
            }
            Err(e) => Self::push(survey, None, Report::of(&e)),
        }
    }

    /// `index.yaml` and a registry set aside, both: where the new one holds
    /// only what the set-aside one has too, the set-aside one is the source
    /// and the new is kept apart; else the entries only it has are named and
    /// nothing is decided.
    fn two_registries(&self, survey: &mut Survey, file: &Path, aside: &str) -> Option<PathBuf> {
        let aside = self.old.join(aside);
        let read = |path: &Path| files::read_file(&*self.fs, path);
        let (stray, real) = match (read(file), read(&aside)) {
            (Ok(stray), Ok(real)) => (stray, real),
            (Err(e), _) | (_, Err(e)) => {
                Self::push(survey, None, Report::of(&e));
                return None;
            }
        };
        let mut differing: Vec<String> = stray
            .projects
            .iter()
            .filter(|e| {
                !real
                    .projects
                    .iter()
                    .any(|r| r.project_id == e.project_id && r.path == e.path)
            })
            .map(|e| format!("{} at {}", e.project_id, e.path))
            .collect();
        differing.extend(
            stray
                .aliases
                .iter()
                .filter(|(old, current)| real.aliases.get(*old) != Some(*current))
                .map(|(old, current)| format!("the old name {old} for {current}")),
        );
        if differing.is_empty() {
            survey.stray_registry = Some(file.to_path_buf());
            return Some(aside);
        }
        let cause = MigrateError::BothRegistries {
            file: file.display().to_string(),
            aside: aside.display().to_string(),
            differing: differing.join("; "),
            move_to: self
                .old
                .join(format!("stray-registry-{}", self.stamp))
                .display()
                .to_string(),
        };
        Self::push(survey, None, Report::of(&cause));
        None
    }

    /// Every file of the sets `names` (in `dir`, each with its log and shared
    /// memory where `with_logs`) that is there, with its size and, for a
    /// database, its records (read as the file stands, its log not applied).
    fn describe(&self, dir: &Path, names: &[&str], with_logs: bool) -> String {
        let mut all: Vec<String> = Vec::new();
        for name in names {
            all.push((*name).to_string());
            if with_logs {
                for suffix in ["-wal", "-shm"] {
                    let log = match name.strip_prefix("state.db.moved-") {
                        Some(stamp) => format!("state.db{suffix}.moved-{stamp}"),
                        None => format!("{name}{suffix}"),
                    };
                    all.push(log);
                    if name.starts_with("state.db.moved-") {
                        all.push(format!("{name}{suffix}"));
                    }
                }
            }
        }
        let mut said = Vec::new();
        for name in all {
            let path = dir.join(&name);
            let Ok(meta) = self.fs.symlink_metadata(&path) else {
                continue;
            };
            let database =
                name == STORE || name.starts_with(MOVED) && stamp_ok(&name[MOVED.len()..]);
            let records = if database && meta.kind == Kind::File {
                match SqliteStores::new(Arc::clone(&self.fs)).records(&path, true) {
                    Ok(r) => format!(", {} records", r.total()),
                    Err(_) => ", no records readable".to_string(),
                }
            } else {
                String::new()
            };
            said.push(format!("{} ({} bytes{records})", path.display(), meta.len));
        }
        said.join("; ")
    }

    /// One project's directory: its list, set aside or not, and its lock.
    fn look_at(&mut self, survey: &mut Survey, id: String, dir: PathBuf, names: Vec<String>) {
        let state = dir.join(STORE);
        let kind = self.kind(&state);
        let moved = asides(&names, MOVED);
        let blocked = |survey: &mut Survey, cause: MigrateError| {
            Self::push(survey, Some(&id), Report::of(&cause));
        };
        let list = |source: Source| List {
            id: id.clone(),
            dir: dir.clone(),
            source,
            names: names.clone(),
        };
        if matches!(kind, Some(Kind::Symlink | Kind::Other)) {
            blocked(
                survey,
                MigrateError::Link {
                    path: state.display().to_string(),
                },
            );
            return;
        }
        if moved.len() > 1 {
            blocked(
                survey,
                MigrateError::SeveralLists {
                    id: id.clone(),
                    files: moved.join(", "),
                },
            );
            survey.lists.push(list(Source::File));
            return;
        }
        let aside = moved.first().map(|n| dir.join(n));
        if let Some(path) = &aside {
            if self.kind(path) != Some(Kind::File) {
                blocked(
                    survey,
                    MigrateError::Link {
                        path: path.display().to_string(),
                    },
                );
                return;
            }
        }
        let source = match (kind, aside) {
            (Some(Kind::File), None) => Source::File,
            (Some(Kind::File), Some(aside)) => {
                let aside_name = moved[0].clone();
                let files = self.describe(&dir, &[STORE, &aside_name], true);
                blocked(
                    survey,
                    MigrateError::BothLists {
                        id: id.clone(),
                        list: state.display().to_string(),
                        aside: aside.display().to_string(),
                        files,
                        move_to: dir
                            .join(format!("stray-{}", self.stamp))
                            .display()
                            .to_string(),
                    },
                );
                survey.lists.push(list(Source::File));
                return;
            }
            (_, Some(aside)) => Source::Aside(aside),
            (kind, None) => {
                let data = names.iter().any(|n| is_beside(n));
                let what = match kind {
                    Some(Kind::Dir) => "a note directory and no file set aside",
                    _ if data => "side files and no list",
                    _ => return,
                };
                blocked(
                    survey,
                    MigrateError::NoList {
                        id: id.clone(),
                        path: dir.display().to_string(),
                        what: what.to_string(),
                    },
                );
                return;
            }
        };
        let list = list(source);
        self.lock_list(survey, &id, &list);
        self.check_whole(survey, &id, &list);
        survey.lists.push(list);
    }

    /// The list's lock, exclusively, held to the end (a preview only looks):
    /// a list in use is an obstacle.
    fn lock_list(&mut self, survey: &mut Survey, id: &str, list: &List) {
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
                    Self::push(
                        survey,
                        Some(id),
                        Report::of(&StoreOpenError::Held {
                            lock,
                            holder: Some(holder).filter(|h| !h.is_empty()),
                        }),
                    );
                }
                Err(other) => Self::push(survey, Some(id), Report::of(&other)),
            }
        }
    }

    /// The list is a whole database: not of no bytes, with its ledger, SQLite's.
    fn check_whole(&mut self, survey: &mut Survey, id: &str, list: &List) {
        let dir = &list.dir;
        let state_held = survey
            .obstacles
            .iter()
            .any(|o| o.project.as_deref() == Some(id));
        if !state_held {
            // As the file stands, unless a log holds commits that are not in
            // it yet (then the log is read, the lock being ours; a preview
            // leaves such a list unjudged rather than touch it).
            let path = list.store();
            let logged = self
                .fs
                .symlink_metadata(&dir.join("state.db-wal"))
                .is_ok_and(|m| m.len > 0)
                && matches!(list.source, Source::File);
            if !(self.dry_run && logged) {
                let immutable = matches!(list.source, Source::Aside(_)) || !logged;
                let whole = match self.stores.records(&path, immutable) {
                    Ok(records) if records.whole() => Ok(()),
                    Ok(_) => Err("of no bytes, or with no migrations ledger".to_string()),
                    Err(e) => Err(format!("SQLite cannot read it: {e}")),
                };
                if let Err(why) = whole {
                    let cause = MigrateError::NotWhole {
                        path: path.display().to_string(),
                        why,
                    };
                    Self::push(survey, Some(id), Report::of(&cause));
                }
            }
        }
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
        self.fs
            .sync_dir(&self.own)
            .map_err(|e| step(&self.own, &e))?;
        if let Some(home) = self.own.parent() {
            self.fs.sync_dir(home).map_err(|e| step(home, &e))?;
        }
        let mut projects = Vec::new();
        for list in &survey.lists {
            let into = prepared.join(&list.id);
            self.fs
                .create_dir_all(&into, PRIVATE_DIR)
                .map_err(|e| step(&into, &e))?;
            let copy = into.join(STORE);
            let source = list.store();
            let counted = self.stores.copy_store(&source, &copy)?;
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
            self.make_note(
                &list.dir,
                STORE,
                &self.stamp_of(list),
                &self.new_place().join(&list.id).join(STORE),
                NOTE,
            )?;
            projects.push(self.project(
                list,
                Outcome::Moved,
                Some(checked),
                beside,
                Some((counted.total(), counted.tasks)),
            ));
        }
        let entries = &survey.registry.projects;
        let merged = files::merge(&*self.fs, &prepared, entries, &survey.registry.aliases)
            .map_err(|e| Report::of(&e))?;
        files::ensure(&*self.fs, &prepared).map_err(|e| Report::of(&e))?;
        self.fs
            .sync_dir(&prepared)
            .map_err(|e| step(&prepared, &e))?;
        if survey.registry_from.is_some() {
            let stamp = survey
                .registry_from
                .as_deref()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_prefix(REGISTRY_MOVED))
                .unwrap_or(&self.stamp)
                .to_string();
            self.make_note(
                &self.old,
                REGISTRY,
                &stamp,
                &self.new_place().join(REGISTRY),
                REGISTRY_NOTE,
            )?;
        }
        Ok((projects, merged))
    }

    /// The stamp of the file set aside for `list`, or this run's.
    fn stamp_of(&self, list: &List) -> String {
        match &list.source {
            Source::File => self.stamp.clone(),
            Source::Aside(path) => path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_prefix(MOVED))
                .unwrap_or(&self.stamp)
                .to_string(),
        }
    }

    /// The note directory called `temp` in `dir`, whole beside its place
    /// (`dir/name`), saying where `new` is.
    fn make_note(
        &self,
        dir: &Path,
        name: &str,
        stamp: &str,
        new: &Path,
        temp: &str,
    ) -> Result<(), Report> {
        let note = dir.join(temp);
        if self.kind(&note).is_some() {
            self.fs.remove_dir_all(&note).map_err(|e| step(&note, &e))?;
        }
        self.fs
            .create_dir_all(&note, PRIVATE_DIR)
            .map_err(|e| step(&note, &e))?;
        let readme = note.join(MOVED_NOTE);
        self.fs
            .write_atomic(
                &readme,
                note_text(new, name, stamp).as_bytes(),
                Perms::Exact(Mode::PRIVATE_FILE),
            )
            .and_then(|()| self.fs.sync_dir(&note))
            .map_err(|e| step(&readme, &e))
    }

    /// Step 3: the registry first, so an old build fails at every project,
    /// then each old list set aside, its note put in its place at once.
    fn set_aside(&self, survey: &Survey) -> Result<(), Report> {
        if let Some(from) = &survey.registry_from {
            let file = self.old.join(REGISTRY);
            if let Some(stray) = &survey.stray_registry {
                let apart = self.old.join(format!("index.yaml.stray-{}", self.stamp));
                self.fs
                    .rename_noreplace(stray, &apart)
                    .map_err(|e| step(stray, &e))?;
            }
            let aside = self.old.join(format!("{REGISTRY_MOVED}{}", self.stamp));
            let renamed = from == &file;
            if renamed {
                self.fs.rename(&file, &aside).map_err(|e| step(&file, &e))?;
            }
            if self.kind(&file).is_none() {
                if let Err(e) = self
                    .fs
                    .rename_noreplace(&self.old.join(REGISTRY_NOTE), &file)
                {
                    // The gap is not left open: the registry goes back.
                    if renamed {
                        let _ = self.fs.rename(&aside, &file);
                    }
                    return Err(step(&file, &e));
                }
            }
            self.fs
                .sync_dir(&self.old)
                .map_err(|e| step(&self.old, &e))?;
        }
        for list in &survey.lists {
            let state = list.dir.join(STORE);
            let stamp = self.stamp_of(list);
            if matches!(list.source, Source::File) {
                let aside = list.dir.join(format!("{MOVED}{stamp}"));
                self.fs
                    .rename(&state, &aside)
                    .map_err(|e| step(&state, &e))?;
            }
            // The gap an old build could make a list of its own in, were it
            // able to resolve the project at all: the note goes there at
            // once.
            if self.kind(&state).is_none() {
                let note = list.dir.join(NOTE);
                self.fs
                    .rename_noreplace(&note, &state)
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
            self.fs
                .sync_dir(&list.dir)
                .map_err(|e| step(&list.dir, &e))?;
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

/// What the note at a moved list's (or the registry's) old path says.
fn note_text(new: &Path, name: &str, stamp: &str) -> String {
    let aside = if name == REGISTRY {
        format!("{REGISTRY_MOVED}{stamp}")
    } else {
        format!("{MOVED}{stamp}")
    };
    format!(
        "taskloom's {what} has moved.\n\n\
         It is now {}\n\
         (taskloom keeps its data in its own directory, {}).\n\n\
         The old file is kept beside this directory as {aside}.\n\
         A taskloom that opens this path is an older build, or its TASKLOOM_HOME\n\
         still names the older directory: use the one that keeps its data there,\n\
         and unset TASKLOOM_HOME or point it at that directory.\n\n\
         Going back, by hand, with every taskloom stopped: for each project delete\n\
         this directory, rename {aside} to {name}, and make sure no {name}-wal or\n\
         {name}-shm is beside it; move the new place away. Tasks added in the new\n\
         place stay behind: the older build cannot open a list the new one has.\n",
        new.display(),
        new.parent().and_then(Path::parent).unwrap_or(new).display(),
        what = if name == REGISTRY {
            "registry"
        } else {
            "task list"
        },
    )
}

#[cfg(test)]
#[path = "migrate.test.rs"]
mod tests;
