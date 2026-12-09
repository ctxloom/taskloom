//! Why a project use case did not complete.

use std::fmt;

use coded_diagnostic::{code, Arg, Diagnostic, Report};
use exit_code::{Exit, ExitClass};

/// Why a project use case did not complete. [`ProjectError::Port`] is the
/// port's own diagnostic: its code, args and English.
#[derive(Clone, PartialEq, Debug)]
pub enum ProjectError {
    /// The registry, a marker or the projects directory failed, or the
    /// check of a project's database could not run.
    Port(Report),
    /// A rename the request or the state forbids (an unknown project, a
    /// taken new id, a project in use): the port's own diagnostic.
    Refused(Report),
    /// A repoint to an id neither registered nor with a database.
    UnknownProject { id: String },
    /// A repoint to an id registered for another tree that still exists.
    InUse { id: String, path: String },
    /// A removal named a database something still points at, or none.
    NotOrphan { id: String },
    /// An export with no project here to export.
    NoProject,
    /// An export of a project that has no database.
    NoDatabase { id: String },
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        coded_diagnostic::display(self, f)
    }
}

/// A decline (48) where the request or the state forbids it (a project that
/// is unknown, in use, not an orphan, or absent); a failure (32) where the
/// registry, a marker or a database broke.
impl ExitClass for ProjectError {
    fn exit(&self) -> Exit {
        match self {
            ProjectError::Port(_) => Exit::FAILED,
            ProjectError::Refused(_)
            | ProjectError::UnknownProject { .. }
            | ProjectError::InUse { .. }
            | ProjectError::NotOrphan { .. }
            | ProjectError::NoProject
            | ProjectError::NoDatabase { .. } => Exit::REFUSED,
        }
    }
}

impl Diagnostic for ProjectError {
    fn code(&self) -> &str {
        match self {
            ProjectError::Port(cause) | ProjectError::Refused(cause) => cause.code(),
            ProjectError::UnknownProject { .. } => code!("unknown-project"),
            ProjectError::InUse { .. } => code!("in-use"),
            ProjectError::NotOrphan { .. } => code!("not-orphan"),
            ProjectError::NoProject => code!("no-project"),
            ProjectError::NoDatabase { .. } => code!("no-database"),
        }
    }

    fn args(&self) -> Vec<(&str, Arg)> {
        match self {
            ProjectError::Port(cause) | ProjectError::Refused(cause) => cause.args(),
            ProjectError::UnknownProject { id }
            | ProjectError::NotOrphan { id }
            | ProjectError::NoDatabase { id } => vec![("id", id.as_str().into())],
            ProjectError::NoProject => Vec::new(),
            ProjectError::InUse { id, path } => {
                vec![("id", id.as_str().into()), ("path", path.as_str().into())]
            }
        }
    }
}

/// This crate's en-US messages, its name first: what an edge's catalog
/// embeds to render its diagnostics.
pub const EN_US: (&str, &str) = (
    env!("CARGO_PKG_NAME"),
    include_str!(concat!(env!("OUT_DIR"), "/en-US.ftl")),
);

/// One value of every error this crate defines (not the wrapper), for the
/// catalog test.
#[cfg(any(test, feature = "test-support"))]
pub fn diagnostic_samples() -> Vec<Box<dyn Diagnostic>> {
    vec![
        Box::new(ProjectError::UnknownProject {
            id: "tpyo-id".to_string(),
        }),
        Box::new(ProjectError::InUse {
            id: "jolly-mute-magma".to_string(),
            path: "/work/old".to_string(),
        }),
        Box::new(ProjectError::NotOrphan {
            id: "jolly-mute-magma".to_string(),
        }),
        Box::new(ProjectError::NoProject),
        Box::new(ProjectError::NoDatabase {
            id: "jolly-mute-magma".to_string(),
        }),
    ]
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
