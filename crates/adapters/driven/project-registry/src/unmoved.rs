//! Not started empty where the data is not yet moved.

use std::path::{Path, PathBuf};

use file_system::Kind;

use crate::{ProjectRegistry, RegistryError};

/// What taskloom's own data directory is called under a home.
const OWN: &str = ".taskloom";

/// The older directory beside it, where taskloom's data was kept among
/// ctxloom's own files.
const OLDER: &str = ".ctxloom";

impl<N> ProjectRegistry<N> {
    /// The older projects directory, `<home>/.ctxloom/projects`, when the
    /// data directory is a `.taskloom`: a data directory anywhere else (a
    /// test's, a container's own) has no older place and is not concerned.
    fn older_projects(&self) -> Option<PathBuf> {
        let own = self.data_dir().ok()?;
        (own.file_name()? == OWN).then(|| own.with_file_name(OLDER).join("projects"))
    }

    fn is_file(&self, path: &Path) -> bool {
        self.fs
            .symlink_metadata(path)
            .is_ok_and(|m| m.kind == Kind::File)
    }

    /// Refused: there is a registry in the older directory and none in the
    /// new, so a project resolved or bound now would be given a new id and
    /// lose its list.
    pub(crate) fn refuse_unmoved_registry(&self) -> Result<(), RegistryError> {
        let (Some(older), Ok(own)) = (self.older_projects(), self.data_dir()) else {
            return Ok(());
        };
        let (old, new) = (older.join("index.yaml"), own.join("projects/index.yaml"));
        if self.is_file(&old) && self.fs.symlink_metadata(&new).is_err() {
            return Err(RegistryError::RegistryNotMoved {
                old: old.display().to_string(),
                new: new.display().to_string(),
            });
        }
        Ok(())
    }

    /// Refused: the list of `id` is a file in the older directory and
    /// `store`, in the new, is not there, so it would be started empty. A
    /// directory at the old path is a list moved (its note), not this.
    pub(crate) fn refuse_unmoved_list(&self, id: &str, store: &Path) -> Result<(), RegistryError> {
        let Some(older) = self.older_projects() else {
            return Ok(());
        };
        let old = older.join(id).join("state.db");
        if self.is_file(&old) && self.fs.symlink_metadata(store).is_err() {
            return Err(RegistryError::ListNotMoved {
                id: id.to_string(),
                old: old.display().to_string(),
                new: store.display().to_string(),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "unmoved.test.rs"]
mod tests;
