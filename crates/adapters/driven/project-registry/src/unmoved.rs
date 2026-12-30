//! The data is not started empty, nor a project named afresh, where it is
//! not yet moved.
//!
//! taskloom's data directory `<home>/.taskloom` is valid, as a whole, once
//! `<home>/.taskloom/projects` exists: the move makes it there by one
//! rename of a directory it prepared beside it. Until then, while the older
//! `<home>/.ctxloom/projects` holds a registry or a project's list (a file,
//! a link or the note directory of one set aside), nothing may resolve a
//! project, bind an id, write the registry or start a list in the new
//! place: a new id or an empty list would lose the project's tasks as well.
//! Every way in (resolution, survey, the registry's lock and write, which
//! each change and rename takes) asks [`refuse`] first. Once the move has
//! made the new place, the older directory is refused by name in the same
//! ways (a `TASKLOOM_HOME` still at it).

use std::path::Path;

use file_system::Fs;

use crate::RegistryError;

/// What taskloom's own data directory is called under a home.
const OWN: &str = ".taskloom";

/// The older directory beside it, where taskloom's data was kept among
/// ctxloom's own files.
const OLDER: &str = ".ctxloom";

/// Refused if `registry` (the registry file, `<data dir>/projects/index.yaml`)
/// is in a `.taskloom` whose `projects` is not there while the older place
/// holds taskloom's data: a registry, or any project directory holding a
/// `state.db` of whatever kind. A directory that cannot be looked at is not
/// read as empty. Another data directory (`TASKLOOM_HOME` elsewhere: a test's,
/// a container's own) is not concerned.
pub(crate) fn refuse(fs: &dyn Fs, registry: &Path) -> Result<(), RegistryError> {
    let Some(new) = registry
        .parent()
        .filter(|p| p.file_name().is_some_and(|n| n == "projects"))
    else {
        return Ok(());
    };
    // The older directory itself, once the move has made the new place
    // beside it, whatever TASKLOOM_HOME says: nothing is started there.
    if let Some(older) = new
        .parent()
        .filter(|p| p.file_name().is_some_and(|n| n == OLDER))
    {
        let made = older.with_file_name(OWN).join("projects");
        if fs.symlink_metadata(&made).is_ok() {
            return Err(RegistryError::MovedAway {
                old: new.display().to_string(),
                new: made.display().to_string(),
            });
        }
        return Ok(());
    }
    let Some(own) = new
        .parent()
        .filter(|p| p.file_name().is_some_and(|n| n == OWN))
    else {
        return Ok(());
    };
    if fs.symlink_metadata(new).is_ok() {
        return Ok(());
    }
    let old = own.with_file_name(OLDER).join("projects");
    let unmoved = || RegistryError::NotMoved {
        old: old.display().to_string(),
        new: new.display().to_string(),
    };
    match fs.symlink_metadata(&old) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(unmoved()),
    }
    let holds = |path: &Path| match fs.symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(unmoved()),
    };
    if holds(&old.join("index.yaml"))? {
        return Err(unmoved());
    }
    let entries = match fs.read_dir(&old) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(unmoved()),
    };
    for entry in entries {
        if holds(&old.join(&entry.name).join("state.db"))? {
            return Err(unmoved());
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "unmoved.test.rs"]
mod tests;
