//! Renaming a project's id: its directory under the projects directory and
//! its registry entries move to the new id, and the old id stays an alias
//! that resolves to the new one. The store holds no project id, so nothing
//! inside it changes.
//!
//! Made under the registry's lock, in an order a crash cannot strand: the
//! directory moves first (one atomic rename), the registry is written
//! second, and a write that fails puts the directory back. A crash between
//! the two leaves the directory at the new id and the registry at the old
//! one, which running the rename again finishes.
//!
//! The old id is recorded in the registry's alias table, not on an entry:
//! a project may have a directory and no entry (its marker alone binds it).
//!
//! A project in use is refused: a store held open (`state.db.lock`), or a
//! session's lock under `locks/`, whose session home is under the
//! directory.

use std::path::Path;

use file_system::{Kind, Open};
use os::LockKind;
use ports::{RenameError, Renamed};

use crate::{id, index, ProjectRegistry, RegistryError};

/// The holder named for a session's lock, which records none: its file is
/// named for the session.
const SESSION: &str = "a session";

/// The holder named for a store's lock when its record names none.
const UNKNOWN: &str = "unknown";

impl<N> ProjectRegistry<N> {
    /// Rename the project `from` to `to`, made only when `apply`. A rename
    /// that already happened, or to its own id, changes nothing. Refused:
    /// an unknown project, a taken `to`, a project in use.
    pub fn rename_project(
        &self,
        from: &str,
        to: &str,
        apply: bool,
    ) -> Result<Renamed, RegistryError> {
        let (from, to) = (id::valid(from, "the old id")?, id::valid(to, "the new id")?);
        if from == to {
            return Ok(Renamed::Nothing);
        }
        let projects = self.data_dir()?.join("projects");
        let file = index::path(self.data_dir()?);
        let _locked = index::lock_within(&*self.fs, &file, self.lock_wait)?;
        let mut registry = index::load(&*self.fs, &file)?;
        let (from_dir, to_dir) = (projects.join(&from), projects.join(&to));
        let registered = registry.projects.iter().any(|e| e.project_id == from);
        let (has_from, has_to) = (self.is_dir(&from_dir), self.is_dir(&to_dir));
        if !registered && !has_from {
            if registry.canonical_id(&from) == to && has_to {
                return Ok(Renamed::Nothing);
            }
            if !has_to {
                return Err(RegistryError::RenameUnknown { id: from });
            }
        }
        let moved_already = has_to && !has_from;
        if (has_from && has_to) || self.taken(&registry, &from, &to) {
            return Err(RegistryError::RenameTargetTaken { id: to });
        }
        if has_from {
            self.refuse_if_in_use(&from, &from_dir)?;
        }
        if !apply {
            return Ok(Renamed::Planned);
        }
        if has_from {
            self.move_dir(&from_dir, &to_dir)?;
        }
        for entry in registry
            .projects
            .iter_mut()
            .filter(|e| e.project_id == from)
        {
            entry.project_id.clone_from(&to);
        }
        for target in registry.aliases.values_mut().filter(|t| **t == from) {
            target.clone_from(&to);
        }
        registry.aliases.remove(&to);
        registry.aliases.insert(from.clone(), to.clone());
        if let Err(error) = index::save(&*self.fs, &file, &registry) {
            if has_from || moved_already {
                return Err(self.put_back(&from_dir, &to_dir, error));
            }
            return Err(error);
        }
        Ok(Renamed::Made)
    }

    fn is_dir(&self, path: &Path) -> bool {
        self.fs
            .symlink_metadata(path)
            .is_ok_and(|m| m.kind == Kind::Dir)
    }

    /// Whether `to` is taken by anything but `from` itself: a registered
    /// id, or an alias of another project (an alias of `from`'s own is its
    /// to take back).
    fn taken(&self, registry: &index::Index, from: &str, to: &str) -> bool {
        registry.projects.iter().any(|e| e.project_id == to)
            || registry
                .aliases
                .get(to)
                .is_some_and(|target| target != from)
    }

    /// The directory renamed, atomically, and never over anything.
    fn move_dir(&self, from: &Path, to: &Path) -> Result<(), RegistryError> {
        self.fs.rename_noreplace(from, to).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                RegistryError::RenameTargetTaken { id: leaf(to) }
            } else {
                RegistryError::io(from, e)
            }
        })
    }

    /// The registry write `error` failed after the directory moved: move
    /// it back, and give `error`; if it cannot be moved back, the rename
    /// is stranded, finished by running it again.
    fn put_back(&self, from: &Path, to: &Path, error: RegistryError) -> RegistryError {
        match self.fs.rename_noreplace(to, from) {
            Ok(()) => error,
            Err(back) => RegistryError::RenameStranded {
                from: from.display().to_string(),
                to: to.display().to_string(),
                detail: back.to_string(),
            },
        }
    }

    /// Refuse the project `id`, its directory `dir`, when its store is
    /// held open or a session's lock is held. Neither lock is taken for
    /// good, and a session's is only ever taken shared, so a session
    /// taking it at once is not refused by the look.
    fn refuse_if_in_use(&self, id: &str, dir: &Path) -> Result<(), RegistryError> {
        let store = dir.join("state.db.lock");
        // A store's lock is held shared by every open, so only an
        // exclusive try tells: a store opening waits for it (it waits for
        // a migration's the same way).
        if self.locked(&store, LockKind::Exclusive)? {
            return Err(RegistryError::RenameHeld {
                id: id.to_string(),
                lock: store.display().to_string(),
                holder: self.store_holder(&dir.join("state.db.holder")),
            });
        }
        let locks = dir.join("locks");
        let listing = match self.fs.read_dir(&locks) {
            Ok(listing) => listing,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(RegistryError::io(&locks, e)),
        };
        for entry in listing.into_iter().filter(|e| e.kind == Kind::File) {
            let lock = locks.join(&entry.name);
            // A session holds its lock exclusively, so a shared try tells.
            if self.locked(&lock, LockKind::Shared)? {
                return Err(RegistryError::RenameHeld {
                    id: id.to_string(),
                    lock: lock.display().to_string(),
                    holder: SESSION.to_string(),
                });
            }
        }
        Ok(())
    }

    /// Whether the lock file at `path` is held against a `kind` taker,
    /// asked by taking it and letting go. A lock that is not there is not
    /// held (and is not made).
    fn locked(&self, path: &Path, kind: LockKind) -> Result<bool, RegistryError> {
        let file = match self.fs.open(path, Open::Read) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(RegistryError::io(path, e)),
        };
        self.fs
            .os()
            .try_lock(&file, kind)
            .map(|taken| !taken)
            .map_err(|e| RegistryError::io(path, e))
    }

    /// The holder a store's record at `path` names, `<pid> <command>`.
    fn store_holder(&self, path: &Path) -> String {
        let Ok(text) = self.fs.read_to_string(path) else {
            return UNKNOWN.to_string();
        };
        let mut fields = text.trim_end().splitn(3, '\t');
        match (fields.next(), fields.next(), fields.next()) {
            (Some(pid), Some(_started), Some(command)) => format!("{pid} {command}"),
            _ => UNKNOWN.to_string(),
        }
    }
}

/// The refusals are the request's or the state's; the rest is a failure.
impl<N> ports::ProjectRename for ProjectRegistry<N> {
    fn rename(&mut self, from: &str, to: &str, apply: bool) -> Result<Renamed, RenameError> {
        self.rename_project(from, to, apply).map_err(|e| {
            let refused = matches!(
                e,
                RegistryError::InvalidId { .. }
                    | RegistryError::RenameUnknown { .. }
                    | RegistryError::RenameTargetTaken { .. }
                    | RegistryError::RenameHeld { .. }
            );
            let report = coded_diagnostic::Report::of(&e);
            if refused {
                RenameError::Refused(report)
            } else {
                RenameError::Failed(report)
            }
        })
    }
}

/// The last component of `path`, as an id.
fn leaf(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "rename.test.rs"]
mod tests;
