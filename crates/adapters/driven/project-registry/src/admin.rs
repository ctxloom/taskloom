//! The registry, the markers and the projects directory behind the
//! [`ProjectAdmin`] port: surveyed as resolution reads them, and changed
//! under the registry's lock only while a fresh survey still matches the
//! one the changes were planned from.

use std::path::{Path, PathBuf};

use coded_diagnostic::Report;
use file_system::{Fs, Kind};
use ports::{Change, Project, ProjectAdmin, Registered, Survey};

use crate::worktree::is;
use crate::{id, index, read_marker, write_marker, ProjectRegistry, RegistryError};

impl<N> ProjectRegistry<N> {
    /// The directory projects' databases are kept in.
    fn projects_dir(&self) -> Result<PathBuf, RegistryError> {
        Ok(self.data_dir()?.join("projects"))
    }

    /// What the working directory's identity rests on.
    pub(crate) fn survey_of(&self, pinned: Option<&str>) -> Result<Survey, RegistryError> {
        let work_root = self.work_root()?;
        let root = self.identity_root()?;
        let resolved = match self.pinned(pinned)? {
            Some(pin) => Some(pin),
            None => self.bound_checked(&root, false, false)?,
        };
        let projects = self.projects_dir()?;
        let index = index::load(&*self.fs, &projects.join("index.yaml"))?;
        let named = |id: String| index.canonical_id(&id).to_string();
        let resolved = resolved.map(|(id, source)| (named(id), source));
        let marker = read_marker(&*self.fs, &self.marker(&root))?.map(named);
        let legacy_marker = self.first_older_marker(&root)?.map(named);
        let registry = index
            .projects
            .iter()
            .cloned()
            .into_iter()
            .map(|e| Registered {
                canonical: self.canonical(Path::new(&e.path)).display().to_string(),
                exists: is(&*self.fs, Path::new(&e.path), Kind::Dir),
                id: e.project_id,
                path: e.path,
            })
            .collect();
        Ok(Survey {
            work_root: work_root.display().to_string(),
            root: root.display().to_string(),
            resolved,
            marker,
            legacy_marker,
            registry,
            databases: databases(&*self.fs, &projects)?,
            projects,
        })
    }

    /// The id of the first older marker of `root` that names one.
    fn first_older_marker(&self, root: &Path) -> Result<Option<String>, RegistryError> {
        for older in self.older_markers(root) {
            if let Some(id) = read_marker(&*self.fs, &older)? {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    /// Every project with a database directory, by id, each rooted where
    /// the registry first holds it.
    pub(crate) fn every(&self) -> Result<Vec<Project>, RegistryError> {
        let projects = self.projects_dir()?;
        let registry = index::load(&*self.fs, &projects.join("index.yaml"))?;
        databases(&*self.fs, &projects)?
            .into_iter()
            .map(|id| {
                let root = registry.root_of(&*self.fs, &id);
                let store = projects.join(&id).join("state.db");
                Ok(Project { id, root, store })
            })
            .collect()
    }

    fn apply_changes(&self, seen: &Survey, changes: &[Change]) -> Result<(), RegistryError> {
        let projects = self.projects_dir()?;
        let path = projects.join("index.yaml");
        let _locked = index::lock_within(&*self.fs, &path, self.lock_wait)?;
        if self.survey_of(None)? != *seen {
            return Err(RegistryError::Changed);
        }
        let mut registry = index::load(&*self.fs, &path)?;
        let mut registry_changed = false;
        for change in changes {
            match change {
                Change::Register { id, path } => {
                    registry.register(&id::valid(id, "a change")?, path);
                    registry_changed = true;
                }
                Change::Unregister { id, path } => {
                    registry.projects.retain(|e| {
                        !(e.project_id == *id
                            && crate::path::same(
                                self.fs.os().flavor(),
                                &self.canonical(Path::new(&e.path)),
                                Path::new(path),
                            ))
                    });
                    registry_changed = true;
                }
                Change::WriteMarker { .. } | Change::RemoveDatabase { .. } => {}
            }
        }
        if registry_changed {
            index::save(&*self.fs, &path, &registry)?;
        }
        for change in changes {
            match change {
                Change::WriteMarker { root, id } => {
                    write_marker(
                        &*self.fs,
                        &self.marker(Path::new(root)),
                        &id::valid(id, "a change")?,
                    )?;
                }
                Change::RemoveDatabase { id } => {
                    remove_database(&*self.fs, &projects, &id::valid(id, "a change")?)?;
                }
                Change::Register { .. } | Change::Unregister { .. } => {}
            }
        }
        Ok(())
    }
}

// No Names bound: surveying and changing the registry never mints an id.
impl<N> ProjectAdmin for ProjectRegistry<N> {
    fn survey(&mut self, pinned: Option<&str>) -> Result<Survey, Report> {
        self.survey_of(pinned).map_err(|e| Report::of(&e))
    }

    /// The registry's changes are saved first, in one write; then the
    /// markers are written and the databases removed, in order.
    fn apply(&mut self, seen: &Survey, changes: &[Change]) -> Result<(), Report> {
        self.apply_changes(seen, changes)
            .map_err(|e| Report::of(&e))
    }
}

/// The ids with a directory of their own under `projects`, sorted: what is
/// not a directory (the registry, its lock, a symlink) or not named as a
/// project id is left out.
fn databases(fs: &dyn Fs, projects: &Path) -> Result<Vec<String>, RegistryError> {
    let listing = match fs.read_dir(projects) {
        Ok(listing) => listing,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(RegistryError::io(projects, e)),
    };
    // Listed sorted by name already.
    Ok(listing
        .into_iter()
        .filter(|entry| entry.kind == Kind::Dir)
        .map(|entry| entry.name.to_string_lossy().to_string())
        .filter(|name| id::valid(name, "").is_ok())
        .collect())
}

/// Delete `<projects>/<id>/`, which must be a directory of its own, not a
/// link to one elsewhere.
fn remove_database(fs: &dyn Fs, projects: &Path, id: &str) -> Result<(), RegistryError> {
    let dir = projects.join(id);
    let is_dir = fs
        .symlink_metadata(&dir)
        .map_err(|e| RegistryError::io(&dir, e))?
        .kind
        == Kind::Dir;
    if !is_dir {
        return Err(RegistryError::NotADatabase {
            path: dir.display().to_string(),
        });
    }
    fs.remove_dir_all(&dir)
        .map_err(|e| RegistryError::io(&dir, e))
}

#[cfg(test)]
#[path = "admin.test.rs"]
mod tests;
