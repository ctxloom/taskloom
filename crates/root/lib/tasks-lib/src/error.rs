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
    /// The list `id` is at the older place (`old`) and at the new (`new`),
    /// and they differ: which is right is not for a move to decide.
    StoresDiffer {
        id: String,
        old: String,
        new: String,
    },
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
            MigrateError::StoresDiffer { .. } => code!("migrate-stores-differ"),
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
            MigrateError::StoresDiffer { id, old, new } => vec![
                ("id", id.as_str().into()),
                ("old", old.as_str().into()),
                ("new", new.as_str().into()),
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
        Box::new(MigrateError::StoresDiffer {
            id: "jolly-mute-magma".to_string(),
            old: "/home/u/.ctxloom/projects/jolly-mute-magma/state.db".to_string(),
            new: "/home/u/.taskloom/projects/jolly-mute-magma/state.db".to_string(),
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
