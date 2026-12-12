//! What a command tells the person besides its answer: in text on stderr,
//! in JSON the notes of the envelope.

use std::fmt;

use coded_diagnostic::{code, Arg, Diagnostic, Severity};
use tasks_application::{LegacyDissent, Project};

/// How a call resolved its project.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub enum Via {
    /// `--project`.
    Flag,
    /// CTXLOOM_PROJECT_ID.
    Environment,
    /// The working directory's work root: the enclosing git
    /// work tree, or the directory itself.
    #[default]
    WorkingDirectory,
}

impl Via {
    /// How the project is resolved given what was supplied: `--project`
    /// outranks CTXLOOM_PROJECT_ID, which outranks the working directory.
    pub fn resolving(flag: bool, environment: bool) -> Via {
        match (flag, environment) {
            (true, _) => Via::Flag,
            (false, true) => Via::Environment,
            (false, false) => Via::WorkingDirectory,
        }
    }

    /// The stable name the notice carries, which the catalog words.
    pub fn as_str(self) -> &'static str {
        match self {
            Via::Flag => "flag",
            Via::Environment => "environment",
            Via::WorkingDirectory => "working-directory",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Notice {
    /// The project a call was in (a write went to, a read read), and how
    /// it was resolved.
    Project { root: String, id: String, via: Via },
    /// The same, for a project with no root: a pinned project the
    /// registry holds no path for.
    UnrootedProject { id: String, via: Via },
    /// A listing found no project here, so lists nothing.
    NoProject,
    /// A read found no project in `directory`, which lies in no work
    /// root, so it read every project.
    EveryProject { directory: String },
    /// A search's matches the default view hid: `completed` terminal,
    /// `deferred` Deferred.
    Hidden {
        hidden: usize,
        completed: usize,
        deferred: usize,
    },
    /// The tasks a limit left out.
    Omitted { omitted: usize },
    /// A prune found no project here, so prunes nothing.
    NothingToPrune,
    /// A line the kernel wrote to its dead letters, as it is said.
    DeadLetter { line: String },
    /// A retired marker names another project than the work root's
    /// `.ctxloom/project`, which is used.
    LegacyMarkerDiffers(LegacyDissent),
}

impl Notice {
    pub fn project(project: &Project, via: Via) -> Notice {
        let id = project.id.clone();
        match &project.root {
            Some(root) => Notice::Project {
                root: root.clone(),
                id,
                via,
            },
            None => Notice::UnrootedProject { id, via },
        }
    }
}

impl fmt::Display for Notice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        coded_diagnostic::display(self, f)
    }
}

impl Diagnostic for Notice {
    fn code(&self) -> &str {
        match self {
            Notice::Project { .. } => code!("project"),
            Notice::UnrootedProject { .. } => code!("unrooted-project"),
            Notice::NoProject => code!("no-project"),
            Notice::EveryProject { .. } => code!("every-project"),
            Notice::Hidden { .. } => code!("hidden"),
            Notice::Omitted { .. } => code!("omitted"),
            Notice::NothingToPrune => code!("nothing-to-prune"),
            Notice::DeadLetter { .. } => code!("dead-letter"),
            Notice::LegacyMarkerDiffers(_) => code!("legacy-marker-differs"),
        }
    }

    fn severity(&self) -> Severity {
        match self {
            Notice::Project { .. } | Notice::UnrootedProject { .. } => Severity::Info,
            _ => Severity::Warn,
        }
    }

    fn args(&self) -> Vec<(&str, Arg)> {
        match self {
            Notice::Project { root, id, via } => vec![
                ("root", root.as_str().into()),
                ("id", id.as_str().into()),
                ("via", via.as_str().into()),
            ],
            Notice::UnrootedProject { id, via } => {
                vec![("id", id.as_str().into()), ("via", via.as_str().into())]
            }
            Notice::EveryProject { directory } => vec![("directory", directory.as_str().into())],
            Notice::Hidden {
                hidden,
                completed,
                deferred,
            } => vec![
                ("hidden", (*hidden).into()),
                ("completed", (*completed).into()),
                ("deferred", (*deferred).into()),
            ],
            Notice::Omitted { omitted } => vec![("omitted", (*omitted).into())],
            Notice::DeadLetter { line } => vec![("line", line.as_str().into())],
            Notice::LegacyMarkerDiffers(dissent) => vec![
                ("path", dissent.path.as_str().into()),
                ("id", dissent.id.as_str().into()),
                ("legacy_path", dissent.legacy_path.as_str().into()),
                ("legacy_id", dissent.legacy_id.as_str().into()),
            ],
            Notice::NoProject | Notice::NothingToPrune => Vec::new(),
        }
    }
}
