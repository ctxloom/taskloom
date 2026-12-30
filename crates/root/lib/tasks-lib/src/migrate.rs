//! Moving the task lists and the registry from the older directory
//! (`~/.ctxloom`, where taskloom's data was kept among ctxloom's own files)
//! into taskloom's own (`~/.taskloom`): what `taskloom manage migrate home`
//! does, and the only thing that does it: no command runs it by itself.
//!
//! Each project's list (`<projects>/<id>/state.db`) is moved in steps, each
//! of which leaves a state the next run finishes:
//!
//! 1. its lock (`state.db.lock`) is taken exclusively, and held to the end:
//!    a list in use is refused and named, the others go on;
//! 2. it is copied whole as committed to `state.db.moving` in the new
//!    directory, never opened through the library, so a list of an older
//!    format or behind in its migrations is copied as it is and never
//!    migrated or backed up on the old side ([`SqliteStores::copy_store`]);
//! 3. the copy is checked: read back equal, SQLite's own integrity check,
//!    and, where this build can export the list, its export equal to the
//!    old list's;
//! 4. the copy is renamed to `state.db`, never over anything;
//! 5. the old file and its log and shared memory are renamed to
//!    `state.db.moved-<UTC time>` (and likewise), and a DIRECTORY with a
//!    note naming the new place is left at the old `state.db`, so an older
//!    taskloom, or one whose TASKLOOM_HOME is still at the old place, fails
//!    with an error (`task-store-sqlite-moved`) instead of starting an empty
//!    list.
//!
//! What sits beside a list that is taskloom's (`state.db.pre-*`, the
//! export and digest of a crossing) is copied over too, never moved and
//! never replacing what is there: the new directory is all a container is
//! given of a project, and the copies are the list's. The lock, its holder's
//! record and a list's own log and shared memory are not. Nothing is
//! deleted. ctxloom's directories (`sessions`, `locks`, `worktrees`, and
//! `keys` and `seal.key` of the older directory) are neither entered nor
//! listed: only the names of a project's directory are read, for the
//! files above.
//!
//! The older registry goes over last, under both registries' locks: its
//! entries (times kept) and old names are merged into the new one. A path
//! registered under two ids, in the registries together, is named and not
//! decided: none of its entries goes over. An entry of a project whose list
//! was refused does not go over either.
//!
//! A run cut short after any step is finished by the next: every step is
//! judged by the files it left. A list at both places that differs is
//! refused and named, neither changed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use coded_diagnostic::Report;
use file_system::{Fs, Kind, Open, Perms};
use os::Mode;
use ports::StoreExport;
use project_registry::files::{self, Entry, Index};
use project_registry::LOCK_WAIT;
use task_store_sqlite::SqliteStores;
use task_store_sqlite::{held_by, ExclusiveLock, StoreOpenError, MOVED_NOTE};

use crate::error::MigrateError;
use crate::{Taskloom, DESCRIPTOR_SETS};

/// What a list is called in its project's directory.
const STORE: &str = "state.db";

/// The copy of a list, until it is put in place.
const MOVING: &str = "state.db.moving";

/// What a file being copied beside a list is called until it is whole.
const COPYING: &str = ".copying";

/// What a list's old file is called when it is set aside: this, then the UTC
/// time.
const MOVED: &str = "state.db.moved-";

/// The directory only its owner may enter.
const PRIVATE_DIR: Mode = Mode::from_bits(0o700);

/// What a move did, or with `dry_run` would.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct HomeMigration {
    /// Every project the older directory holds a list of taskloom's for,
    /// by id.
    pub projects: Vec<ProjectMove>,
    /// The paths registered under more than one id.
    pub conflicts: Vec<Conflict>,
    /// How many registry entries were added to the new registry.
    pub entries: usize,
    /// How many old names were added to it.
    pub aliases: usize,
    /// The old names left out because the new registry holds them for
    /// another project (or holds a project of that id).
    pub refused_aliases: Vec<String>,
    /// Whether nothing was changed because it was only asked what would be.
    pub dry_run: bool,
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
    /// How many files beside the list were copied over (with a preview, how
    /// many would be).
    pub copied: usize,
}

/// How a copied list was checked: said in the report, so nobody believes
/// more than was done.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Check {
    /// The copy read back equal, byte for byte, and intact by SQLite's own
    /// check. The list could not be exported by this build (an older
    /// format, or a ledger behind this build's migrations), so its export
    /// was not compared.
    BytesAndIntegrity,
    /// The same, and the export of the old list and of the copy equal.
    BytesIntegrityAndExport,
}

/// What happened to a project's list.
#[derive(Clone, PartialEq, Debug)]
pub enum Outcome {
    /// Copied, checked and put in place, the old one set aside.
    Moved,
    /// A preview: it would be moved.
    WouldMove,
    /// It was moved before: a directory with a note is at the old path.
    AlreadyMoved,
    /// A move cut short is finished: the old one was set aside already, and
    /// its directory or note is made now.
    Completed,
    /// A preview: a cut-short move would be finished.
    WouldComplete,
    /// The new list was there and equal: the old one is set aside.
    Tombstoned,
    /// A preview: the old one would be set aside.
    WouldTombstone,
    /// Left as it was, and why.
    Refused(Report),
}

/// A path registered under more than one id, in the registries together:
/// which is the project's is not for a move to pick, so none of its entries
/// goes over (the lists of its ids move all the same).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Conflict {
    pub path: String,
    /// The ids, sorted.
    pub ids: Vec<String>,
}

impl Taskloom {
    /// Move the lists and the registry of the older directory `from` (else
    /// [`Taskloom::older_dir`]) into the data directory, as the module's
    /// documentation says; with `dry_run`, only say what it would do,
    /// changing nothing and taking no lock. Failing is not being unable to
    /// move a project (that project is refused in the report): it is having
    /// no home, the older directory being the data directory, or a registry
    /// that cannot be read or locked.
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
        let nothing = HomeMigration {
            dry_run,
            ..HomeMigration::default()
        };
        if !self.fs.metadata(&old).is_ok_and(|m| m.kind == Kind::Dir) {
            return Ok(nothing);
        }
        let mut run = Run {
            fs: Arc::clone(&self.fs),
            stores: SqliteStores::new(Arc::clone(&self.fs)),
            old,
            new: new.join("projects"),
            dry_run,
            stamp: utc_stamp(),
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

/// One move, over the filesystem and the stores.
struct Run {
    fs: Arc<dyn Fs>,
    stores: SqliteStores,
    /// The older projects directory.
    old: PathBuf,
    /// taskloom's own.
    new: PathBuf,
    dry_run: bool,
    stamp: String,
}

/// A step that failed, as a report.
fn step(path: &Path, error: &std::io::Error) -> Report {
    Report::of(&MigrateError::Failed {
        path: path.display().to_string(),
        detail: error.to_string(),
    })
}

impl Run {
    fn run(&mut self) -> Result<HomeMigration, Report> {
        let _locks = self.lock_both_registries()?;
        let older = files::read(&*self.fs, &self.old).map_err(|e| Report::of(&e))?;
        let newer = files::read(&*self.fs, &self.new).map_err(|e| Report::of(&e))?;
        let conflicts = conflicts(&older, &newer);
        let ids = files::databases(&*self.fs, &self.old).map_err(|e| Report::of(&e))?;
        let mut projects = Vec::new();
        for id in ids {
            if let Some(moved) = self.settle(&id) {
                projects.push(moved);
            }
        }
        let merged = self.register(&older, &projects, &conflicts)?;
        Ok(HomeMigration {
            projects,
            conflicts,
            entries: merged.entries,
            aliases: merged.aliases,
            refused_aliases: merged.refused_aliases,
            dry_run: self.dry_run,
        })
    }

    /// Both registries' locks, in path order, so two runs never wait for
    /// each other in two orders: none for a preview.
    fn lock_both_registries(&self) -> Result<Vec<files::Locked>, Report> {
        if self.dry_run {
            return Ok(Vec::new());
        }
        let mut dirs = [&self.old, &self.new];
        dirs.sort();
        dirs.into_iter()
            .map(|dir| files::lock(&*self.fs, dir, LOCK_WAIT).map_err(|e| Report::of(&e)))
            .collect()
    }

    fn kind(&self, path: &Path) -> Option<Kind> {
        self.fs.symlink_metadata(path).ok().map(|m| m.kind)
    }

    /// The names in `dir`, and nothing of what is in them.
    fn names(&self, dir: &Path) -> Vec<String> {
        self.fs
            .read_dir(dir)
            .map(|entries| {
                entries
                    .into_iter()
                    .map(|e| e.name.to_string_lossy().to_string())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// What is done with the project `id`'s list; none where the older
    /// directory holds none of taskloom's for it (a project of ctxloom's
    /// alone).
    fn settle(&mut self, id: &str) -> Option<ProjectMove> {
        let dir = self.old.join(id);
        let names = self.names(&dir);
        let kind = self.kind(&dir.join(STORE));
        let aside = latest_aside(&names);
        if kind.is_none() && aside.is_none() {
            return None;
        }
        let new = self.new.join(id);
        let mut checked = None;
        let outcome = match kind {
            Some(Kind::File) => self.move_list(id, &dir, &new, &mut checked),
            Some(Kind::Dir) => self.finish_note(&dir, &new, aside.as_deref()),
            _ => self.finish_aside(&dir, &new, aside.as_deref()),
        };
        let copied = match &outcome {
            Outcome::Refused(_) => 0,
            _ => self.copy_beside(&dir, &new, &names),
        };
        Some(ProjectMove {
            id: id.to_string(),
            to: new.join(STORE),
            outcome,
            checked,
            copied,
        })
    }

    /// The list at `dir/state.db`, a file: moved, or, where the new one is
    /// there and equal, only set aside.
    fn move_list(
        &mut self,
        id: &str,
        dir: &Path,
        new: &Path,
        checked: &mut Option<Check>,
    ) -> Outcome {
        match self.try_move(id, dir, new, checked) {
            Ok(outcome) => outcome,
            Err(refusal) => Outcome::Refused(refusal),
        }
    }

    fn try_move(
        &mut self,
        id: &str,
        dir: &Path,
        new: &Path,
        checked: &mut Option<Check>,
    ) -> Result<Outcome, Report> {
        let (store, there) = (dir.join(STORE), new.join(STORE));
        let new_there = self.kind(&there) == Some(Kind::File);
        if self.dry_run {
            if let Some(holder) = held_by(&*self.fs, &store).map_err(|e| Report::of(&e))? {
                return Err(Report::of(&StoreOpenError::Held {
                    lock: dir.join("state.db.lock").display().to_string(),
                    holder: Some(holder),
                }));
            }
            return Ok(if new_there {
                Outcome::WouldTombstone
            } else {
                Outcome::WouldMove
            });
        }
        // Held to the end, the tombstone too: a build with the lock cannot
        // open the list between its copy and its setting aside.
        let _lock =
            ExclusiveLock::take(Arc::clone(&self.fs), &store).map_err(|e| Report::of(&e))?;
        let (moving, how) = self.copy_checked(&store, new)?;
        *checked = Some(how);
        if new_there {
            let same = self.fs.read(&there).map_err(|e| step(&there, &e))?
                == self.fs.read(&moving).map_err(|e| step(&moving, &e))?;
            let _ = self.fs.remove_file(&moving);
            if !same {
                return Err(Report::of(&MigrateError::StoresDiffer {
                    id: id.to_string(),
                    old: store.display().to_string(),
                    new: there.display().to_string(),
                }));
            }
            self.set_aside(dir, &there)?;
            return Ok(Outcome::Tombstoned);
        }
        self.fs
            .rename_noreplace(&moving, &there)
            .and_then(|()| self.fs.sync_dir(new))
            .map_err(|e| step(&there, &e))?;
        self.set_aside(dir, &there)?;
        Ok(Outcome::Moved)
    }

    /// `store` copied to `<new>/state.db.moving` and checked; its path. A
    /// copy a killed run left is not trusted: it is replaced.
    fn copy_checked(&mut self, store: &Path, new: &Path) -> Result<(PathBuf, Check), Report> {
        self.fs
            .create_dir_all(new, PRIVATE_DIR)
            .map_err(|e| step(new, &e))?;
        let moving = new.join(MOVING);
        self.remove_copy(&moving);
        self.stores.copy_store(store, &moving)?;
        let checked = self.exports_equal(store, &moving);
        self.remove_log_of(&moving);
        let checked = match checked {
            Ok(checked) => checked,
            Err(refusal) => {
                self.remove_copy(&moving);
                return Err(refusal);
            }
        };
        Ok((moving, checked))
    }

    /// The copy at `moving`, and the log and shared memory a read of it
    /// left, removed.
    fn remove_copy(&self, moving: &Path) {
        let _ = self.fs.remove_file(moving);
        self.remove_log_of(moving);
    }

    fn remove_log_of(&self, moving: &Path) {
        for suffix in ["-wal", "-shm"] {
            let mut name = moving.as_os_str().to_owned();
            name.push(suffix);
            let _ = self.fs.remove_file(Path::new(&name));
        }
    }

    /// The old list's export and the copy's equal: where this build can
    /// export the old list (an older format, or one behind this build's
    /// migrations, it cannot, and the copy was compared byte for byte).
    fn exports_equal(&mut self, store: &Path, moving: &Path) -> Result<Check, Report> {
        let mut older = Vec::new();
        if !matches!(
            self.stores.export(store, DESCRIPTOR_SETS, &mut older),
            Ok(Some(_))
        ) {
            return Ok(Check::BytesAndIntegrity);
        }
        let mut copy = Vec::new();
        let exported = self.stores.export(moving, DESCRIPTOR_SETS, &mut copy);
        if exported.is_ok() && copy == older {
            return Ok(Check::BytesIntegrityAndExport);
        }
        Err(Report::of(&MigrateError::ExportsDiffer {
            old: store.display().to_string(),
            copy: moving.display().to_string(),
        }))
    }

    /// The old file, its log and its shared memory renamed aside to
    /// `…moved-<stamp>`, then the directory with its note made.
    fn set_aside(&self, dir: &Path, new_store: &Path) -> Result<(), Report> {
        let store = dir.join(STORE);
        let aside = |suffix: &str| dir.join(format!("{STORE}{suffix}.moved-{}", self.stamp));
        self.fs
            .rename(&store, &aside(""))
            .map_err(|e| step(&store, &e))?;
        self.set_aside_companions(dir, &self.stamp)?;
        self.make_note(dir, new_store, &self.stamp)
    }

    /// The log and shared memory of the list set aside, renamed after it.
    fn set_aside_companions(&self, dir: &Path, stamp: &str) -> Result<(), Report> {
        for suffix in ["-wal", "-shm"] {
            let beside = dir.join(format!("{STORE}{suffix}"));
            if self.kind(&beside).is_some() {
                let aside = dir.join(format!("{STORE}{suffix}.moved-{stamp}"));
                self.fs
                    .rename(&beside, &aside)
                    .map_err(|e| step(&beside, &e))?;
            }
        }
        Ok(())
    }

    /// The directory at the old `state.db`, with its note.
    fn make_note(&self, dir: &Path, new_store: &Path, stamp: &str) -> Result<(), Report> {
        let store = dir.join(STORE);
        self.fs
            .create_dir_all(&store, PRIVATE_DIR)
            .map_err(|e| step(&store, &e))?;
        let note = store.join(MOVED_NOTE);
        self.fs
            .write_atomic(
                &note,
                note_text(new_store, stamp).as_bytes(),
                Perms::Exact(Mode::PRIVATE_FILE),
            )
            .and_then(|()| self.fs.sync_dir(&store))
            .and_then(|()| self.fs.sync_dir(dir))
            .map_err(|e| step(&note, &e))
    }

    /// The old file was set aside and nothing is at its path: a run was cut
    /// short between the two. Finished once the new list is there.
    fn finish_aside(&self, dir: &Path, new: &Path, aside: Option<&str>) -> Outcome {
        let there = new.join(STORE);
        if self.kind(&there) != Some(Kind::File) {
            return Outcome::Refused(Report::of(&MigrateError::Failed {
                path: there.display().to_string(),
                detail: "the old list was set aside, and the new place has none".to_string(),
            }));
        }
        if self.dry_run {
            return Outcome::WouldComplete;
        }
        let stamp = aside.unwrap_or(&self.stamp);
        match self
            .set_aside_companions(dir, stamp)
            .and_then(|()| self.make_note(dir, &there, stamp))
        {
            Ok(()) => Outcome::Completed,
            Err(refusal) => Outcome::Refused(refusal),
        }
    }

    /// A directory is at the old path: moved before, unless its note was
    /// not yet written.
    fn finish_note(&self, dir: &Path, new: &Path, aside: Option<&str>) -> Outcome {
        let note = dir.join(STORE).join(MOVED_NOTE);
        if self.kind(&note).is_some() {
            return Outcome::AlreadyMoved;
        }
        if self.dry_run {
            return Outcome::WouldComplete;
        }
        let stamp = aside.unwrap_or(&self.stamp);
        match self.make_note(dir, &new.join(STORE), stamp) {
            Ok(()) => Outcome::Completed,
            Err(refusal) => Outcome::Refused(refusal),
        }
    }

    /// The files beside the old list that are taskloom's, copied to `new`
    /// where nothing is of that name: how many (with a preview, how many
    /// would be). A file that fails to copy is left, and said by the next
    /// run copying it again.
    fn copy_beside(&self, dir: &Path, new: &Path, names: &[String]) -> usize {
        let mut copied = 0;
        for name in names.iter().filter(|n| is_beside(n)) {
            let (from, to) = (dir.join(name), new.join(name));
            if self.kind(&from) != Some(Kind::File) || self.kind(&to).is_some() {
                continue;
            }
            if self.dry_run || self.copy_file(&from, &to, new).is_ok() {
                copied += 1;
            }
        }
        copied
    }

    /// `from` copied to the new file `to`, whole, by a name of its own
    /// until it is, never over anything.
    fn copy_file(&self, from: &Path, to: &Path, new: &Path) -> std::io::Result<()> {
        self.fs.create_dir_all(new, PRIVATE_DIR)?;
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
        self.fs.rename_noreplace(&copying, to)?;
        self.fs.sync_dir(new)
    }

    /// The new registry given the older entries of the projects not
    /// refused, and not of a contested path, and the older names.
    fn register(
        &self,
        older: &Index,
        projects: &[ProjectMove],
        conflicts: &[Conflict],
    ) -> Result<files::Merged, Report> {
        if self.dry_run {
            return Ok(files::Merged::default());
        }
        let refused = |id: &str| {
            projects
                .iter()
                .any(|p| p.id == id && matches!(p.outcome, Outcome::Refused(_)))
        };
        let contested = |e: &Entry| {
            conflicts
                .iter()
                .any(|c| c.path == e.path && c.ids.contains(&e.project_id))
        };
        let wanted: Vec<Entry> = older
            .projects
            .iter()
            .filter(|e| !contested(e) && !refused(&e.project_id))
            .cloned()
            .collect();
        let merged = files::merge(&*self.fs, &self.new, &wanted, &older.aliases)
            .map_err(|e| Report::of(&e))?;
        // An older registry moved is a registry the new place has, though
        // nothing was added: with none there, a taskloom of today refuses
        // every project as not yet moved.
        if self.kind(&self.old.join("index.yaml")) == Some(Kind::File) {
            files::ensure(&*self.fs, &self.new).map_err(|e| Report::of(&e))?;
        }
        Ok(merged)
    }
}

/// The paths the older registry and the new together register under more
/// than one id, each once, by path.
fn conflicts(older: &Index, newer: &Index) -> Vec<Conflict> {
    let mut by_path: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for entry in older.projects.iter().chain(&newer.projects) {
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
            Conflict {
                path: path.to_string(),
                ids: ids.into_iter().map(str::to_string).collect(),
            }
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

/// The UTC stamp of the file set aside latest, among `names`.
fn latest_aside(names: &[String]) -> Option<String> {
    names
        .iter()
        .filter_map(|n| n.strip_prefix(MOVED))
        .max()
        .map(str::to_string)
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
