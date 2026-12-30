//! Why the wiring could not be built.

use std::fmt;

use coded_diagnostic::{code, Arg, Diagnostic};

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum BuildError {
    /// The working directory given is not absolute, so the real
    /// filesystem has nothing to resolve relative paths against.
    RelativeCwd { cwd: String },
}

/// Why `manage migrate home` could not begin, or could not finish a step.
/// What it refuses of one project (a list in use, two lists that differ) is
/// a project's own outcome, with the cause's own code.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum MigrateError {
    /// There is no home to move from or to: no TASKLOOM_HOME, and no HOME
    /// (or account home) to put `.taskloom` or `.ctxloom` under.
    NoHome,
    /// The place to move from is the place to move to: the data directory
    /// (`TASKLOOM_HOME`, perhaps still at the older place) is `path`.
    SamePlace { path: String },
    /// A file or directory step failed.
    Failed { path: String, detail: String },
    /// The source named with `--from` is not a directory holding `projects`.
    NoSource { path: String },
    /// A directory is registered for more than one project (`ids`, joined):
    /// which is right is not for a move to decide.
    Conflict { path: String, ids: String },
    /// A link where a project directory or a list is: not followed, not
    /// skipped.
    Link { path: String },
    /// A directory of the older place holds a list and has a name that is
    /// no project id.
    BadName { path: String },
    /// A directory that cannot be read.
    Unreadable { path: String, detail: String },
    /// Something is in the new place already (`path`), complete or not, with
    /// lists still unmoved at the old.
    NewPlaceExists { path: String },
    /// A project has a list (`list`) and a list set aside (`aside`) both:
    /// something made a list in the gap of a move cut short, and which is
    /// right is not for a move to decide.
    BothLists {
        id: String,
        list: String,
        aside: String,
        /// Every file of both sets, each with its size and, for a database,
        /// its number of records.
        files: String,
        /// The directory to move the whole stray set into.
        move_to: String,
    },
    /// More than one file set aside for a project (`files`): never a choice.
    SeveralLists { id: String, files: String },
    /// The file at `path` is no whole database (`why`): of no bytes, no
    /// migrations ledger, or not SQLite's.
    NotWhole { path: String, why: String },
    /// A project directory has what is left of a list (`what`) and no list
    /// to move.
    NoList {
        id: String,
        path: String,
        what: String,
    },
    /// A list or a registry was made at `path` in the older place after the
    /// move.
    StrayList { path: String },
    /// The registry is two files: `file` (`index.yaml`, made by an old build
    /// in the gap of a move cut short) and `aside`; `differing` are the
    /// entries only the new one has.
    BothRegistries {
        file: String,
        aside: String,
        differing: String,
        move_to: String,
    },
    /// Lists are there and no registry at all: no directory without a marker
    /// would find its project.
    NoRegistry { path: String },
    /// The copy of the list `old` exports differently from the list: it is
    /// not put in place.
    ExportsDiffer { old: String, copy: String },
}

impl fmt::Display for MigrateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        coded_diagnostic::display(self, f)
    }
}

impl std::error::Error for MigrateError {}

impl Diagnostic for MigrateError {
    fn code(&self) -> &str {
        match self {
            MigrateError::NoHome => code!("migrate-no-home"),
            MigrateError::SamePlace { .. } => code!("migrate-same-place"),
            MigrateError::Failed { .. } => code!("migrate-failed"),
            MigrateError::NoSource { .. } => code!("migrate-no-source"),
            MigrateError::Conflict { .. } => code!("migrate-conflict"),
            MigrateError::Link { .. } => code!("migrate-link"),
            MigrateError::BadName { .. } => code!("migrate-bad-name"),
            MigrateError::Unreadable { .. } => code!("migrate-unreadable"),
            MigrateError::NewPlaceExists { .. } => code!("migrate-new-place-exists"),
            MigrateError::BothLists { .. } => code!("migrate-both-lists"),
            MigrateError::SeveralLists { .. } => code!("migrate-several-lists"),
            MigrateError::NotWhole { .. } => code!("migrate-not-whole"),
            MigrateError::NoList { .. } => code!("migrate-no-list"),
            MigrateError::StrayList { .. } => code!("migrate-stray-list"),
            MigrateError::BothRegistries { .. } => code!("migrate-both-registries"),
            MigrateError::NoRegistry { .. } => code!("migrate-no-registry"),
            MigrateError::ExportsDiffer { .. } => code!("migrate-exports-differ"),
        }
    }

    fn args(&self) -> Vec<(&str, Arg)> {
        match self {
            MigrateError::NoHome => Vec::new(),
            MigrateError::SamePlace { path } => vec![("path", path.as_str().into())],
            MigrateError::Failed { path, detail } => vec![
                ("path", path.as_str().into()),
                ("ext_err_txt", detail.as_str().into()),
            ],
            MigrateError::NoSource { path }
            | MigrateError::Link { path }
            | MigrateError::BadName { path }
            | MigrateError::NewPlaceExists { path } => vec![("path", path.as_str().into())],
            MigrateError::Conflict { path, ids } => {
                vec![("path", path.as_str().into()), ("ids", ids.as_str().into())]
            }
            MigrateError::Unreadable { path, detail } => vec![
                ("path", path.as_str().into()),
                ("ext_err_txt", detail.as_str().into()),
            ],
            MigrateError::BothLists {
                id,
                list,
                aside,
                files,
                move_to,
            } => vec![
                ("id", id.as_str().into()),
                ("list", list.as_str().into()),
                ("aside", aside.as_str().into()),
                ("files", files.as_str().into()),
                ("move_to", move_to.as_str().into()),
            ],
            MigrateError::SeveralLists { id, files } => {
                vec![("id", id.as_str().into()), ("files", files.as_str().into())]
            }
            MigrateError::NotWhole { path, why } => {
                vec![("path", path.as_str().into()), ("why", why.as_str().into())]
            }
            MigrateError::NoList { id, path, what } => vec![
                ("id", id.as_str().into()),
                ("path", path.as_str().into()),
                ("what", what.as_str().into()),
            ],
            MigrateError::StrayList { path } | MigrateError::NoRegistry { path } => {
                vec![("path", path.as_str().into())]
            }
            MigrateError::BothRegistries {
                file,
                aside,
                differing,
                move_to,
            } => vec![
                ("file", file.as_str().into()),
                ("aside", aside.as_str().into()),
                ("differing", differing.as_str().into()),
                ("move_to", move_to.as_str().into()),
            ],
            MigrateError::ExportsDiffer { old, copy } => {
                vec![("old", old.as_str().into()), ("copy", copy.as_str().into())]
            }
        }
    }
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        coded_diagnostic::display(self, f)
    }
}

impl std::error::Error for BuildError {}

impl Diagnostic for BuildError {
    fn code(&self) -> &str {
        match self {
            BuildError::RelativeCwd { .. } => code!("relative-cwd"),
        }
    }

    fn args(&self) -> Vec<(&str, Arg)> {
        match self {
            BuildError::RelativeCwd { cwd } => vec![("cwd", cwd.as_str().into())],
        }
    }
}

/// This crate's en-US messages, its name first: what an edge's catalog
/// embeds to render its diagnostics.
pub const EN_US: (&str, &str) = (
    env!("CARGO_PKG_NAME"),
    include_str!(concat!(env!("OUT_DIR"), "/en-US.ftl")),
);

/// One value of every error, for the catalog test.
#[cfg(any(test, feature = "test-support"))]
pub fn diagnostic_samples() -> Vec<Box<dyn Diagnostic>> {
    vec![
        Box::new(BuildError::RelativeCwd {
            cwd: "work/taskloom".to_string(),
        }),
        Box::new(MigrateError::NoHome),
        Box::new(MigrateError::SamePlace {
            path: "/home/u/.ctxloom".to_string(),
        }),
        Box::new(MigrateError::Failed {
            path: "/home/u/.taskloom/projects/jolly-mute-magma".to_string(),
            detail: "no space left on device".to_string(),
        }),
        Box::new(MigrateError::NoSource {
            path: "/home/u/.ctxloom".to_string(),
        }),
        Box::new(MigrateError::Conflict {
            path: "/work/tree".to_string(),
            ids: "jolly-mute-magma, swift-amber-falcon".to_string(),
        }),
        Box::new(MigrateError::Link {
            path: "/home/u/.ctxloom/projects/jolly-mute-magma/state.db".to_string(),
        }),
        Box::new(MigrateError::BadName {
            path: "/home/u/.ctxloom/projects/not a name".to_string(),
        }),
        Box::new(MigrateError::Unreadable {
            path: "/home/u/.ctxloom/projects/jolly-mute-magma".to_string(),
            detail: "permission denied".to_string(),
        }),
        Box::new(MigrateError::NewPlaceExists {
            path: "/home/u/.taskloom/projects".to_string(),
        }),
        Box::new(MigrateError::BothLists {
            id: "jolly-mute-magma".to_string(),
            list: "/home/u/.ctxloom/projects/jolly-mute-magma/state.db".to_string(),
            aside: "/home/u/.ctxloom/projects/jolly-mute-magma/state.db.moved-20261230T093000Z"
                .to_string(),
            files: "/home/u/.ctxloom/projects/jolly-mute-magma/state.db (4096 bytes, 0 records)"
                .to_string(),
            move_to: "/home/u/.ctxloom/projects/jolly-mute-magma/stray-20261230T093500Z"
                .to_string(),
        }),
        Box::new(MigrateError::SeveralLists {
            id: "jolly-mute-magma".to_string(),
            files: "state.db.moved-20261230T093000Z, state.db.moved-20261230T093500Z".to_string(),
        }),
        Box::new(MigrateError::NotWhole {
            path: "/home/u/.ctxloom/projects/jolly-mute-magma/state.db".to_string(),
            why: "no migrations ledger".to_string(),
        }),
        Box::new(MigrateError::NoList {
            id: "jolly-mute-magma".to_string(),
            path: "/home/u/.ctxloom/projects/jolly-mute-magma".to_string(),
            what: "side files and no list".to_string(),
        }),
        Box::new(MigrateError::StrayList {
            path: "/home/u/.ctxloom/projects/jolly-mute-magma/state.db".to_string(),
        }),
        Box::new(MigrateError::BothRegistries {
            file: "/home/u/.ctxloom/projects/index.yaml".to_string(),
            aside: "/home/u/.ctxloom/projects/index.yaml.moved-20261230T093000Z".to_string(),
            differing: "made-in-the-gap at /work/tree".to_string(),
            move_to: "/home/u/.ctxloom/projects/stray-registry-20261230T093500Z".to_string(),
        }),
        Box::new(MigrateError::NoRegistry {
            path: "/home/u/.ctxloom/projects".to_string(),
        }),
        Box::new(MigrateError::ExportsDiffer {
            old: "/home/u/.ctxloom/projects/jolly-mute-magma/state.db".to_string(),
            copy: "/home/u/.taskloom/projects/jolly-mute-magma/state.db.moving".to_string(),
        }),
    ]
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
