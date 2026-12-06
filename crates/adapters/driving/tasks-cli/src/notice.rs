//! What a command tells the person besides its answer: in text on stderr,
//! in JSON the notes of the envelope.

use std::fmt;

use coded_diagnostic::{code, Arg, Diagnostic, Severity};
use tasks_application::Project;

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Notice {
    /// The project a write went to.
    Project { root: String, id: String },
    /// The project a write went to, which has no root: a pinned project
    /// the registry holds no path for.
    UnrootedProject { id: String },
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
}

impl Notice {
    pub fn project(project: &Project) -> Notice {
        let id = project.id.clone();
        match &project.root {
            Some(root) => Notice::Project {
                root: root.clone(),
                id,
            },
            None => Notice::UnrootedProject { id },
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
            Notice::Project { root, id } => {
                vec![("root", root.as_str().into()), ("id", id.as_str().into())]
            }
            Notice::UnrootedProject { id } => vec![("id", id.as_str().into())],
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
            Notice::NoProject | Notice::NothingToPrune => Vec::new(),
        }
    }
}
