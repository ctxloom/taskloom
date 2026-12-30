//! Why a project could not be resolved.

use std::fmt;
use std::path::Path;

use coded_diagnostic::{code, Arg, Diagnostic, Report};

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum RegistryError {
    /// The home directory's variable (HOME, or USERPROFILE on Windows:
    /// `flavor`'s) is not set, so there is no registry and no store.
    NoHome { flavor: os::Flavor },
    /// A file could not be read or written.
    Io { path: String, detail: String },
    /// An id that is not a clean path segment: from the flag, the
    /// environment or a marker, any of which a third party can set.
    InvalidId {
        id: String,
        origin: String,
        reason: String,
    },
    /// The registry does not load or write through tidemark's YAML form: not
    /// the YAML it reads, a version it does not read (a newer one is
    /// `tidemark-files-migrate`), a key this version does not know or a
    /// value of the wrong shape. Its code and args are the form's.
    Load(Report),
    /// Every freshly minted project id was already registered.
    Exhausted { attempts: u32 },
    /// The working directory, needed to find the work root, cannot be read
    /// (it was deleted, say).
    NoWorkingDirectory { detail: String },
    /// A file the registry would write or lock is at a relative path, which
    /// would land wherever the process happens to run.
    RelativePath { path: String },
    /// The registry's lock was held by another process for longer than
    /// the wait.
    LockTimeout { path: String, waited_ms: u64 },
    /// Each lock taken was on a lock file unlinked meanwhile.
    LockReplaced { path: String, attempts: u32 },
    /// The registry, a marker or the projects directory changed between
    /// planning a change and making it.
    Changed,
    /// What a removal would delete is not a database's directory.
    NotADatabase { path: String },
    /// A linked worktree whose git directory is gone: its primary checkout
    /// was deleted or moved.
    StaleWorktree { root: String, git_dir: String },
    /// The registry's lock could not be taken: the lock's own failure, its
    /// key and args.
    LockFailed { cause: Report },
    /// Two retired markers of one root name different projects, and the
    /// root has no marker to settle it: which to trust is not for the
    /// registry to pick. Both are left as they are.
    MarkerConflict {
        path: String,
        id: String,
        other_path: String,
        other_id: String,
    },
    /// Neither the registry nor the projects directory holds the project
    /// a rename names.
    RenameUnknown { id: String },
    /// The id a project would be renamed to is taken: a directory, a
    /// registered id or another project's alias.
    RenameTargetTaken { id: String },
    /// The project is in use: `lock` is held, by `holder` (a store's
    /// holder record, `unknown` when it names none, or a session).
    RenameHeld {
        id: String,
        lock: String,
        holder: String,
    },
    /// The project's directory moved from `from` to `to` and the registry
    /// could not be written, and the directory could not be moved back:
    /// running the rename again finishes it.
    RenameStranded {
        from: String,
        to: String,
        detail: String,
    },
    /// taskloom's data directory is a `.taskloom`, and the registry is
    /// still in the older directory beside it (`old`) with none in the new
    /// (`new`): a project would be given a new id, losing its list.
    RegistryNotMoved { old: String, new: String },
    /// taskloom's data directory is a `.taskloom`, and the list of the
    /// project `id` is still a file at the older directory (`old`) with
    /// none in the new (`new`): it would be started afresh, empty.
    ListNotMoved {
        id: String,
        old: String,
        new: String,
    },
}

impl RegistryError {
    pub(crate) fn io(path: &Path, error: impl fmt::Display) -> RegistryError {
        RegistryError::Io {
            path: path.display().to_string(),
            detail: error.to_string(),
        }
    }
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        coded_diagnostic::display(self, f)
    }
}

impl Diagnostic for RegistryError {
    fn code(&self) -> &str {
        match self {
            RegistryError::NoHome { .. } => code!("no-home"),
            RegistryError::Io { .. } => code!("io"),
            RegistryError::InvalidId { .. } => code!("invalid-id"),
            RegistryError::Load(e) => e.code(),
            RegistryError::Exhausted { .. } => code!("exhausted"),
            RegistryError::NoWorkingDirectory { .. } => code!("no-cwd"),
            RegistryError::RelativePath { .. } => code!("relative-path"),
            RegistryError::LockTimeout { .. } => code!("lock-timeout"),
            RegistryError::LockReplaced { .. } => code!("lock-replaced"),
            RegistryError::Changed => code!("changed"),
            RegistryError::NotADatabase { .. } => code!("not-a-database"),
            RegistryError::StaleWorktree { .. } => code!("stale-worktree"),
            RegistryError::LockFailed { .. } => code!("lock-failed"),
            RegistryError::MarkerConflict { .. } => code!("marker-conflict"),
            RegistryError::RenameUnknown { .. } => code!("rename-unknown"),
            RegistryError::RenameTargetTaken { .. } => code!("rename-target-taken"),
            RegistryError::RenameHeld { .. } => code!("rename-held"),
            RegistryError::RenameStranded { .. } => code!("rename-stranded"),
            RegistryError::RegistryNotMoved { .. } => code!("registry-not-moved"),
            RegistryError::ListNotMoved { .. } => code!("list-not-moved"),
        }
    }

    fn args(&self) -> Vec<(&str, Arg)> {
        match self {
            RegistryError::NoHome { flavor } => vec![("var", flavor.home_var().into())],
            RegistryError::Changed => Vec::new(),
            RegistryError::Load(e) => e.args(),
            RegistryError::Io { path, detail } => {
                vec![
                    ("path", path.as_str().into()),
                    ("ext_err_txt", detail.as_str().into()),
                ]
            }
            RegistryError::InvalidId { id, origin, reason } => vec![
                ("id", id.as_str().into()),
                ("origin", origin.as_str().into()),
                ("reason", reason.as_str().into()),
            ],
            RegistryError::Exhausted { attempts } => vec![("attempts", (*attempts).into())],
            RegistryError::NoWorkingDirectory { detail } => {
                vec![("ext_err_txt", detail.as_str().into())]
            }
            RegistryError::RelativePath { path } | RegistryError::NotADatabase { path } => {
                vec![("path", path.as_str().into())]
            }
            RegistryError::LockTimeout { path, waited_ms } => vec![
                ("path", path.as_str().into()),
                ("waited_ms", (*waited_ms).into()),
            ],
            RegistryError::StaleWorktree { root, git_dir } => vec![
                ("root", root.as_str().into()),
                ("git_dir", git_dir.as_str().into()),
            ],
            RegistryError::LockReplaced { path, attempts } => vec![
                ("path", path.as_str().into()),
                ("attempts", (*attempts).into()),
            ],
            RegistryError::LockFailed { cause } => vec![("cause", Arg::nested(cause))],
            RegistryError::MarkerConflict {
                path,
                id,
                other_path,
                other_id,
            } => vec![
                ("path", path.as_str().into()),
                ("id", id.as_str().into()),
                ("other_path", other_path.as_str().into()),
                ("other_id", other_id.as_str().into()),
            ],
            RegistryError::RenameUnknown { id } | RegistryError::RenameTargetTaken { id } => {
                vec![("id", id.as_str().into())]
            }
            RegistryError::RenameHeld { id, lock, holder } => vec![
                ("id", id.as_str().into()),
                ("lock", lock.as_str().into()),
                ("holder", holder.as_str().into()),
            ],
            RegistryError::RegistryNotMoved { old, new } => {
                vec![("old", old.as_str().into()), ("new", new.as_str().into())]
            }
            RegistryError::ListNotMoved { id, old, new } => vec![
                ("id", id.as_str().into()),
                ("old", old.as_str().into()),
                ("new", new.as_str().into()),
            ],
            RegistryError::RenameStranded { from, to, detail } => vec![
                ("from", from.as_str().into()),
                ("to", to.as_str().into()),
                ("ext_err_txt", detail.as_str().into()),
            ],
        }
    }
}

/// This crate's en-US messages, its name first: what an edge's catalog
/// embeds to render its diagnostics.
pub const EN_US: (&str, &str) = (
    env!("CARGO_PKG_NAME"),
    include_str!(concat!(env!("OUT_DIR"), "/en-US.ftl")),
);

/// The refusal of a registry stamped with a newer version.
#[cfg(any(test, feature = "test-support"))]
fn newer_registry() -> RegistryError {
    RegistryError::Load(Report::of(&tidemark_files::FilesError::Migrate {
        path: "/home/u/.ctxloom/projects/index.yaml".to_string(),
        cause: tidemark::MigrateError::TooNew {
            found: 3,
            current: crate::index::SCHEMA_VERSION,
        },
    }))
}

/// One value of every error, for the catalog test.
#[cfg(any(test, feature = "test-support"))]
pub fn diagnostic_samples() -> Vec<Box<dyn Diagnostic>> {
    let path = || "/home/u/.ctxloom/projects/index.yaml".to_string();
    let detail = || "permission denied".to_string();
    vec![
        Box::new(RegistryError::NoHome {
            flavor: os::Flavor::Unix,
        }),
        Box::new(RegistryError::Io {
            path: path(),
            detail: detail(),
        }),
        Box::new(RegistryError::InvalidId {
            id: "../x".to_string(),
            origin: "--project".to_string(),
            reason: "it contains '/'".to_string(),
        }),
        Box::new(newer_registry()),
        Box::new(RegistryError::Exhausted { attempts: 100 }),
        Box::new(RegistryError::NoWorkingDirectory {
            detail: "No such file or directory (os error 2)".to_string(),
        }),
        Box::new(RegistryError::RelativePath {
            path: "index.yaml".to_string(),
        }),
        Box::new(RegistryError::LockTimeout {
            path: "/home/u/.ctxloom/projects/index.yaml.lock".to_string(),
            waited_ms: 10000,
        }),
        Box::new(RegistryError::LockReplaced {
            path: "/home/u/.ctxloom/projects/index.yaml.lock".to_string(),
            attempts: 16,
        }),
        Box::new(RegistryError::Changed),
        Box::new(RegistryError::NotADatabase {
            path: "/home/u/.ctxloom/projects/jolly-mute-magma".to_string(),
        }),
        Box::new(RegistryError::StaleWorktree {
            root: "/work/linked".to_string(),
            git_dir: "/work/main/.git/worktrees/linked".to_string(),
        }),
        Box::new(RegistryError::LockFailed {
            cause: Report::of(&file_lock::LockError::NotRegular {
                path: "/h/.ctxloom/projects/index.yaml.lock".to_string(),
            }),
        }),
        Box::new(RegistryError::MarkerConflict {
            path: "/work/tree/.project-id".to_string(),
            id: "one-id".to_string(),
            other_path: "/work/tree/.ctxloom/project-id".to_string(),
            other_id: "other-id".to_string(),
        }),
        Box::new(RegistryError::RenameUnknown {
            id: "old-id".to_string(),
        }),
        Box::new(RegistryError::RenameTargetTaken {
            id: "new-id".to_string(),
        }),
        Box::new(RegistryError::RenameHeld {
            id: "old-id".to_string(),
            lock: "/home/u/.ctxloom/projects/old-id/state.db.lock".to_string(),
            holder: "4242 taskloom tasks add".to_string(),
        }),
        Box::new(RegistryError::RenameStranded {
            from: "/home/u/.ctxloom/projects/old-id".to_string(),
            to: "/home/u/.ctxloom/projects/new-id".to_string(),
            detail: detail(),
        }),
        Box::new(RegistryError::RegistryNotMoved {
            old: "/home/u/.ctxloom/projects/index.yaml".to_string(),
            new: "/home/u/.taskloom/projects/index.yaml".to_string(),
        }),
        Box::new(RegistryError::ListNotMoved {
            id: "old-id".to_string(),
            old: "/home/u/.ctxloom/projects/old-id/state.db".to_string(),
            new: "/home/u/.taskloom/projects/old-id/state.db".to_string(),
        }),
    ]
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
