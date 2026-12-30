//! The registry of a projects directory as files, for what moves one
//! registry into another (`taskloom manage migrate home`): its entries and
//! old names, the project directories beside it, its lock, and what is
//! merged into it. A projects directory is any `<data dir>/projects`,
//! taskloom's own or the older one under `~/.ctxloom`: its `index.yaml` is
//! the same document, and its lock the same file.

use std::path::{Path, PathBuf};
use std::time::Duration;

use file_system::Fs;

pub use crate::index::{Entry, Index, Locked};
use crate::{admin, index, RegistryError};

/// The registry's file in `projects`.
fn index_path(projects: &Path) -> PathBuf {
    projects.join("index.yaml")
}

/// The registry of `projects`, migrated in memory and never written; empty
/// if it has none.
pub fn read(fs: &dyn Fs, projects: &Path) -> Result<Index, RegistryError> {
    index::load(fs, &index_path(projects))
}

/// The registry file at `path`, migrated in memory and never written; empty
/// if there is none.
pub fn read_file(fs: &dyn Fs, path: &Path) -> Result<Index, RegistryError> {
    index::load(fs, path)
}

/// The ids of the project directories in `projects`, sorted: a directory
/// whose name is a valid id.
pub fn databases(fs: &dyn Fs, projects: &Path) -> Result<Vec<String>, RegistryError> {
    admin::databases(fs, projects)
}

/// The registry of `projects` locked, waiting up to `wait`, until the lock
/// is dropped: the lock every writer of that registry takes.
pub fn lock(fs: &dyn Fs, projects: &Path, wait: Duration) -> Result<Locked, RegistryError> {
    index::lock_within(fs, &index_path(projects), wait)
}

/// Whether `name` is a valid project id: one clean path segment.
pub fn is_id(name: &str) -> bool {
    crate::id::valid(name, "").is_ok()
}

/// What a [`merge`] did.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Merged {
    /// How many entries were added.
    pub entries: usize,
    /// How many old names were added.
    pub aliases: usize,
    /// The old names left out because the registry holds them already for
    /// another project, or holds a project of that id: which is right is
    /// not for a merge to decide. Sorted.
    pub refused_aliases: Vec<String>,
}

/// `entries` and `aliases` merged into the registry of `projects`: each
/// entry it does not hold already (the same id and path) as it was written
/// (its times kept), each old name it does not hold and may (see
/// [`Merged::refused_aliases`]). The registry is saved only if something is
/// added, created if there is none. The caller holds the lock ([`lock`]).
pub fn merge(
    fs: &dyn Fs,
    projects: &Path,
    entries: &[Entry],
    aliases: &std::collections::BTreeMap<String, String>,
) -> Result<Merged, RegistryError> {
    let path = index_path(projects);
    let mut registry = index::load(fs, &path)?;
    let mut merged = Merged::default();
    for entry in entries {
        let held = registry
            .projects
            .iter()
            .any(|e| e.project_id == entry.project_id && e.path == entry.path);
        if !held {
            registry.projects.push(entry.clone());
            merged.entries += 1;
        }
    }
    for (old, current) in aliases {
        if registry.aliases.get(old) == Some(current) {
            continue;
        }
        if registry.holds(old) {
            merged.refused_aliases.push(old.clone());
        } else {
            registry.aliases.insert(old.clone(), current.clone());
            merged.aliases += 1;
        }
    }
    if merged.entries + merged.aliases > 0 {
        index::save(fs, &path, &registry)?;
    }
    Ok(merged)
}

/// The registry of `projects` written, empty, where it has none: a
/// registry that exists and holds nothing, so what asks whether one is
/// there is answered. The caller holds the lock ([`lock`]).
pub fn ensure(fs: &dyn Fs, projects: &Path) -> Result<(), RegistryError> {
    let path = index_path(projects);
    if fs.symlink_metadata(&path).is_ok() {
        return Ok(());
    }
    index::save(fs, &path, &Index::default())
}

#[cfg(test)]
#[path = "files.test.rs"]
mod tests;
