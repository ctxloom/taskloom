//! The home registry, `~/.ctxloom/projects/index.yaml`: every project id
//! and the path it was registered for, a tidemark-versioned file
//! (`schema_version`, at [`SCHEMA_VERSION`]) in tidemark's YAML form
//! (`tidemark-yaml`). Taskloom owns it: every write to it is taskloom's,
//! and ctxloom changes it through taskloom's verbs.
//!
//! - A read migrates in memory and never writes. A file with no stamp is
//!   version 0 (tidemark's rule); the steps 0 -> 1 and 1 -> 2 are the stamp
//!   alone (version 2 adds an entry's optional `aliases`, empty in every
//!   older file). A newer version is refused, typed
//!   (`tidemark-files-migrate`).
//! - A write puts the file at the current version, lossless: what it does
//!   not change keeps its bytes (comments, layout), and a file that was
//!   carried up a version is first copied to `index.yaml.pre-<version>`.
//!   A file that is not there is made through the form's create path.
//! - Strict for every writer: a key this version does not know is refused,
//!   never kept.
//!
//! Changes are made under an exclusive lock on `index.yaml.lock`, the
//! registry's lock file (taken through file-lock, as every ctxloom lock is),
//! and written by rename, so a reader never sees half a file.

use std::path::{Path, PathBuf};
use std::time::Duration;

use coded_diagnostic::Report;
use file_system::{Fs, Perms};

use os::Mode;
use serde::{Deserialize, Serialize};
use tidemark::{Registry, UNSTAMPED};
use tidemark_files::{FilesError, Layout, Opened};
use tidemark_yaml::Yaml;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::path::{canonical, same};
use crate::RegistryError;

/// A directory only its owner may enter: the registry's, beside the
/// project stores, and each one above it that a save or the lock makes (the
/// owner's ruling, 2026-11-12). The seam sets no mode on Windows, where the
/// profile's ACL holds them.
const PRIVATE_DIR: Mode = Mode::from_bits(0o700);

/// The schema version this registry writes: version 2 adds an entry's
/// aliases. Version 0 (no stamp) and version 1 are read and migrated in
/// memory.
pub const SCHEMA_VERSION: u32 = 2;

/// The version before aliases.
const BEFORE_ALIASES: u32 = 1;

/// Where the stamp is: the root key the version is kept under.
const STAMP_KEY: &str = "schema_version";

/// One project: its id and the path it was registered for.
#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub project_id: String,
    pub path: String,
    /// RFC 3339, as written.
    pub created_at: String,
    /// RFC 3339, as written; empty (and left out of the file) when it was
    /// not.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub last_seen_at: String,
    /// The ids this project was known by before a rename, which still
    /// resolve to it; left out of the file when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
}

/// An entry before aliases: versions 0 and 1.
#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct EntryV1 {
    project_id: String,
    path: String,
    created_at: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    last_seen_at: String,
}

impl From<EntryV1> for Entry {
    fn from(old: EntryV1) -> Entry {
        Entry {
            project_id: old.project_id,
            path: old.path,
            created_at: old.created_at,
            last_seen_at: old.last_seen_at,
            aliases: Vec::new(),
        }
    }
}

/// The registry at version 0: no stamp.
#[derive(Clone, PartialEq, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Unstamped {
    #[serde(default)]
    projects: Vec<EntryV1>,
}

/// The registry at version 1: stamped, no aliases.
#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct IndexV1 {
    schema_version: u32,
    #[serde(default)]
    projects: Vec<EntryV1>,
}

/// The registry at the current version.
#[derive(Clone, PartialEq, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Index {
    pub schema_version: u32,
    #[serde(default)]
    pub projects: Vec<Entry>,
}

impl Default for Index {
    fn default() -> Index {
        Index {
            schema_version: SCHEMA_VERSION,
            projects: Vec::new(),
        }
    }
}

/// Version 0 to 1: the stamp, and nothing else.
impl From<Unstamped> for IndexV1 {
    fn from(old: Unstamped) -> IndexV1 {
        IndexV1 {
            schema_version: BEFORE_ALIASES,
            projects: old.projects,
        }
    }
}

/// Version 1 to 2: the stamp, and no entry holds an alias.
impl From<IndexV1> for Index {
    fn from(old: IndexV1) -> Index {
        Index {
            schema_version: SCHEMA_VERSION,
            projects: old.projects.into_iter().map(Entry::from).collect(),
        }
    }
}

impl Index {
    /// The id registered for `root`, a canonical path, if any: the first,
    /// if several are. Each entry's path is compared canonical on `fs` too.
    pub fn id_for(&self, fs: &dyn Fs, root: &Path) -> Option<&str> {
        self.projects
            .iter()
            .find(|e| same(fs.os().flavor(), &canonical(fs, Path::new(&e.path)), root))
            .map(|e| e.project_id.as_str())
    }

    /// Where the project `id` is rooted: the first path registered for it,
    /// canonical; `None` when none is.
    pub fn root_of(&self, fs: &dyn Fs, id: &str) -> Option<String> {
        self.projects
            .iter()
            .find(|e| e.project_id == id)
            .map(|e| canonical(fs, Path::new(&e.path)).display().to_string())
    }

    /// Whether `id` is taken: registered, for any path, or an alias.
    pub fn holds(&self, id: &str) -> bool {
        self.projects
            .iter()
            .any(|e| e.project_id == id || e.aliases.iter().any(|a| a == id))
    }

    /// The id `id` resolves to: the project an alias names, else `id`.
    pub fn canonical_id<'a>(&'a self, id: &'a str) -> &'a str {
        if self.projects.iter().any(|e| e.project_id == id) {
            return id;
        }
        self.projects
            .iter()
            .find(|e| e.aliases.iter().any(|a| a == id))
            .map_or(id, |e| e.project_id.as_str())
    }

    /// Register `id` for `path`, seen now.
    pub fn register(&mut self, id: &str, path: &str) {
        let now = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .expect("now formats as RFC 3339");
        self.projects.push(Entry {
            project_id: id.to_string(),
            path: path.to_string(),
            created_at: now.clone(),
            last_seen_at: now,
            aliases: Vec::new(),
        });
    }
}

/// The registry file under `home`.
pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("projects").join("index.yaml")
}

/// The registry's versions, version 0 (no stamp) to [`SCHEMA_VERSION`].
fn registry() -> Registry<Index> {
    Registry::builder(UNSTAMPED, SCHEMA_VERSION)
        .forward::<Unstamped, IndexV1>(UNSTAMPED)
        .forward::<IndexV1, Index>(BEFORE_ALIASES)
        .build()
        .expect("the one step lines up with the versions")
}

/// The registry file's layout: YAML, the stamp under `schema_version`, each
/// version's type.
fn layout() -> Layout<Yaml> {
    Layout::new(Yaml::default())
        .root_key(STAMP_KEY)
        .at::<Unstamped>(UNSTAMPED)
        .at::<IndexV1>(BEFORE_ALIASES)
        .at::<Index>(SCHEMA_VERSION)
}

fn load_error(error: FilesError) -> RegistryError {
    RegistryError::Load(Report::of(&error))
}

/// The registry at `path` on `fs`, migrated in memory to the current
/// version and never written; empty if there is none.
pub fn load(fs: &dyn Fs, path: &Path) -> Result<Index, RegistryError> {
    Ok(open(fs, path)?.map_or_else(Index::default, |opened| opened.object))
}

/// The file at `path` as the form opens it; `None` when it is not there.
fn open(fs: &dyn Fs, path: &Path) -> Result<Option<Opened<Index>>, RegistryError> {
    match fs.metadata(path) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(RegistryError::io(path, e)),
    }
    match tidemark_files::load(fs, path, &layout(), &registry()) {
        Ok(opened) => Ok(Some(opened)),
        // A read of a directory (or a file that vanished) is an I/O failure,
        // not a registry that does not parse.
        Err(FilesError::Read { path, ext_err_txt }) => Err(RegistryError::Io {
            path,
            detail: ext_err_txt,
        }),
        Err(e) => Err(load_error(e)),
    }
}

/// Write `index` to `path` on `fs`, at the current version, by rename, its
/// directory (and each one above it that is missing) made its owner's
/// alone. A file that is there is edited in place, keeping every byte
/// `index` does not change (a file carried up a version is first copied to
/// `index.yaml.pre-<version>`); one that is not is created.
pub fn save(fs: &dyn Fs, path: &Path, index: &Index) -> Result<(), RegistryError> {
    let mut index = index.clone();
    index.schema_version = SCHEMA_VERSION;
    private_dir(fs, path)?;
    match open(fs, path)? {
        Some(mut opened) => {
            opened.object = index;
            tidemark_files::save(fs, path, &layout(), &opened, &registry())
                .map(drop)
                .map_err(load_error)
        }
        None => tidemark_files::create(fs, path, &layout(), &index, &registry())
            .map(drop)
            .map_err(load_error),
    }
}

/// The directory of `path`, an absolute path, and each one above it that
/// is missing, made its owner's alone ([`PRIVATE_DIR`]).
fn private_dir(fs: &dyn Fs, path: &Path) -> Result<(), RegistryError> {
    let dir = absolute(path)?.parent().unwrap_or(Path::new("/"));
    fs.create_dir_all(dir, PRIVATE_DIR)
        .map_err(|e| RegistryError::io(dir, e))
}

/// `path`, refused if it is relative: nothing here is written or locked
/// relative to the working directory.
fn absolute(path: &Path) -> Result<&Path, RegistryError> {
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(RegistryError::RelativePath {
            path: path.display().to_string(),
        })
    }
}

/// Write `bytes` to `path`, an absolute path, whole and private, by the
/// seam's atomic write, creating the directory if need be. A directory
/// made here is the work tree's (a marker's), made as std makes them;
/// the registry's own is made private first ([`save`]).
pub fn write_atomically(fs: &dyn Fs, path: &Path, bytes: &[u8]) -> Result<(), RegistryError> {
    let dir = absolute(path)?.parent().unwrap_or(Path::new("/"));
    // As std's create_dir_all makes them: 0777 before the umask.
    fs.create_dir_all(dir, Mode::from_bits(0o777))
        .map_err(|e| RegistryError::io(dir, e))?;
    fs.write_atomic(path, bytes, Perms::Exact(Mode::PRIVATE_FILE))
        .map_err(|e| RegistryError::io(path, e))
}

/// How long a change waits for whoever holds the registry's lock before
/// giving up (file-lock's wait).
pub use file_lock::LOCK_WAIT;

/// An exclusive lock on the registry, held until dropped.
pub use file_lock::Locked;

/// Take the lock of the registry at `path`, an absolute path, waiting up
/// to `wait` (in use, [`LOCK_WAIT`]) for whoever holds it: `index.yaml.lock`
/// beside it, taken as every ctxloom lock is (file-lock's re-check and
/// bounded wait). Its directory, the registry's, is made its owner's alone
/// first, so the lock never makes it open to others.
pub fn lock_within(fs: &dyn Fs, path: &Path, wait: Duration) -> Result<Locked, RegistryError> {
    private_dir(fs, path)?;
    let lock_path = absolute(path)?.with_file_name("index.yaml.lock");
    file_lock::lock_within(fs, &lock_path, wait).map_err(from_lock)
}

/// A failure to take the registry's lock, as the registry's: a timeout
/// and a replacement keep their own codes, naming the registry's lock, as
/// does an I/O failure on the lock file; anything else is the lock's own
/// failure, nested.
fn from_lock(error: file_lock::LockError) -> RegistryError {
    use file_lock::LockError;
    match error {
        LockError::Timeout { path, waited_ms } => RegistryError::LockTimeout { path, waited_ms },
        LockError::Replaced { path, attempts } => RegistryError::LockReplaced { path, attempts },
        LockError::RelativePath { path } => RegistryError::RelativePath { path },
        LockError::Io { path, detail } => RegistryError::Io { path, detail },
        other => RegistryError::LockFailed {
            cause: coded_diagnostic::Report::of(&other),
        },
    }
}

#[cfg(test)]
#[path = "index.test.rs"]
pub(crate) mod tests;
