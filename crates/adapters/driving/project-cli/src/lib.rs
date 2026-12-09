//! The project commands: `manage project show` ([`ProjectCommand`]) and
//! `manage doctor heal|repoint|unbind|orphans` ([`DoctorCommand`]), translated into
//! the project use cases and their answers rendered through presentation,
//! as text or one JSON document. It depends on no tasks crate, so any
//! binary mounts it: taskloom does, beside its task commands, and ctxloom
//! can.
//!
//! A binary mounts the two enums under its own groups, parses its own
//! global flags (the format, the pinned project), and hands the [`Command`],
//! those and its catalog (with this crate's [`EN_US`], the use cases' and
//! the store's, whose damage `heal` reports) to [`run`]. Exit 0, or 1 with
//! the error on stderr: its catalog message in text; in JSON everything,
//! the answer, its notes and the error, is the one envelope on stdout.
//! Only `show` takes the pinned project; the others act on this
//! directory's and refuse one. A change (`heal`, `repoint`, `unbind`, `orphans
//! remove`) only reports what it would do unless `--yes` applies it;
//! `--dry-run` always wins over `--yes`.

mod error;
mod render;

use std::io::{self, Write};

use clap::Subcommand;
use cli_output::Output;
use cli_support::{Exit, ExitClass, Failure};
use presentation::{Catalog, Format};
use project_application::{ProjectAdmin, ProjectRename, Projects, Renamed, StoreCheck};

#[cfg(any(test, feature = "test-support"))]
pub use error::diagnostic_samples;
pub use error::{CliError, EN_US};
use render::{Orphans, Planned, Renaming, Show, YesIgnored};

/// `manage project`.
#[derive(Subcommand, Debug, PartialEq, Eq)]
pub enum ProjectCommand {
    /// Show which project this directory is
    #[command(
        after_help = "Examples:\n  taskloom manage project show\n\nThe project is the work root's: CTXLOOM_ROOT if set, else the enclosing git work tree,\nelse the directory's own. Its id is committed in .project-id; the registry at\n~/.ctxloom/projects maps it to the trees sharing it, and holds its database."
    )]
    Show,
}

/// `manage doctor`.
#[derive(Subcommand, Debug, PartialEq, Eq)]
pub enum DoctorCommand {
    /// Repair the skew between .project-id and the registry (a preview unless --yes)
    #[command(
        after_help = "Examples:\n  taskloom manage doctor heal\n  taskloom manage doctor heal --yes"
    )]
    Heal {
        /// Make the changes.
        #[arg(long)]
        yes: bool,
        /// Report what it would change and change nothing (wins over --yes).
        #[arg(long)]
        dry_run: bool,
    },
    /// Bind this directory to an existing project (a preview unless --yes)
    #[command(after_help = "Examples:\n  taskloom manage doctor repoint swift-amber-falcon --yes")]
    Repoint {
        /// The project to bind to.
        project_id: String,
        /// Bind it even though another existing tree holds the project:
        /// the two trees are meant to share it, as clones with one
        /// .project-id do.
        #[arg(long)]
        share: bool,
        /// Make the changes.
        #[arg(long)]
        yes: bool,
        /// Report what it would change and change nothing (wins over --yes).
        #[arg(long)]
        dry_run: bool,
    },
    /// Unbind this directory from all but one project (a preview unless --yes)
    #[command(
        after_help = "Examples:\n  taskloom manage doctor unbind swift-amber-falcon\n  taskloom manage doctor unbind swift-amber-falcon --yes\n\nEvery registry entry for this directory's root that names a project other than\nPROJECT_ID is taken out; PROJECT_ID's own entries, other trees' entries and the\n.project-id marker are left as they are. PROJECT_ID need not be registered. Nothing\nis written when no other project is registered for the root."
    )]
    Unbind {
        /// The project whose registrations stay.
        project_id: String,
        /// Make the changes.
        #[arg(long)]
        yes: bool,
        /// Report what it would change and change nothing (wins over --yes).
        #[arg(long)]
        dry_run: bool,
    },
    /// Rename a project's id: its directory and registry entries move, the old id keeps resolving (a preview unless --yes)
    #[command(
        after_help = "Examples:\n  taskloom manage doctor rename high-tight-gulf crushing-unhappy-switch\n  taskloom manage doctor rename high-tight-gulf crushing-unhappy-switch --yes\n\nThe project's whole directory under the projects directory (its store, and what\nsits beside it) moves to NEW_ID, the registry's entries take NEW_ID, and OLD_ID\nstays an alias that resolves to NEW_ID. Refused (exit 48) while the project is in\nuse: its store held open, or a session's lock under locks/ held. Running it again\nafter an interruption finishes it; the .project-id marker is not rewritten."
    )]
    Rename {
        /// The project's present id.
        old_id: String,
        /// The id it takes.
        new_id: String,
        /// Make the change.
        #[arg(long)]
        yes: bool,
        /// Report what it would change and change nothing (wins over --yes).
        #[arg(long)]
        dry_run: bool,
    },
    /// List the databases no live registered path points at
    Orphans {
        #[command(subcommand)]
        action: Option<OrphansAction>,
    },
}

#[derive(Subcommand, Debug, PartialEq, Eq)]
pub enum OrphansAction {
    /// Delete orphaned databases (a preview unless --yes)
    #[command(
        after_help = "Examples:\n  taskloom manage doctor orphans remove swift-amber-falcon --yes"
    )]
    Remove {
        /// The orphaned databases' project ids.
        #[arg(required = true, num_args = 1..)]
        project_ids: Vec<String>,
        /// Delete them.
        #[arg(long)]
        yes: bool,
        /// Report what it would delete and delete nothing (wins over --yes).
        #[arg(long)]
        dry_run: bool,
    },
}

/// What [`run`] runs.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Project(ProjectCommand),
    Doctor(DoctorCommand),
}

/// What the mounting binary parsed for the group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Text, or JSON (one document).
    pub format: Format,
    /// `--project`: the id `show` reports, overriding the directory's;
    /// every other command refuses it.
    pub project: Option<String>,
    /// The program's name: every diagnostic's prefix.
    pub prog: &'static str,
}

/// Run `command` against `projects`, writing to `out` and `err` with
/// messages from `catalog`; the exit it ends with.
pub fn run<A: ProjectAdmin + ProjectRename, C: StoreCheck>(
    command: Command,
    settings: &Settings,
    catalog: &Catalog,
    projects: &mut Projects<A, C>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Exit {
    let output = Output::new(settings.prog, settings.format, catalog);
    match answer(command, settings, &output, projects, out, err) {
        Ok(exit) => exit,
        Err(error) => {
            let exit = error.exit();
            let _ = output.failed(&Failure::of(error), out, err);
            exit
        }
    }
}

fn answer<A: ProjectAdmin + ProjectRename, C: StoreCheck>(
    command: Command,
    settings: &Settings,
    output: &Output<'_>,
    projects: &mut Projects<A, C>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Exit, CliError> {
    let unpinned = match &command {
        Command::Project(ProjectCommand::Show) => None,
        Command::Doctor(DoctorCommand::Heal { .. }) => Some("heal"),
        Command::Doctor(DoctorCommand::Repoint { .. }) => Some("repoint"),
        Command::Doctor(DoctorCommand::Unbind { .. }) => Some("unbind"),
        Command::Doctor(DoctorCommand::Rename { .. }) => Some("rename"),
        Command::Doctor(DoctorCommand::Orphans { .. }) => Some("orphans"),
    };
    if let (Some(command), Some(_)) = (unpinned, &settings.project) {
        return Err(CliError::ProjectNotTaken {
            command: command.to_string(),
        });
    }
    let wrote = match command {
        Command::Project(ProjectCommand::Show) => {
            let shown = projects
                .show(settings.project.as_deref())
                .map_err(CliError::Project)?;
            output.answer(out, &Show(&shown, output)).map(|()| Exit::OK)
        }
        Command::Doctor(DoctorCommand::Heal { yes, dry_run }) => {
            let plan = projects.heal(yes && !dry_run).map_err(CliError::Project)?;
            let apply = format!("{} manage doctor heal --yes", settings.prog);
            planned(out, err, output, &plan, Asked::of(yes, dry_run, &apply))
        }
        Command::Doctor(DoctorCommand::Repoint {
            project_id,
            share,
            yes,
            dry_run,
        }) => {
            let plan = projects
                .repoint(&project_id, share, yes && !dry_run)
                .map_err(CliError::Project)?;
            let share = if share { " --share" } else { "" };
            let apply = format!(
                "{} manage doctor repoint {project_id}{share} --yes",
                settings.prog
            );
            planned(out, err, output, &plan, Asked::of(yes, dry_run, &apply))
        }
        Command::Doctor(DoctorCommand::Unbind {
            project_id,
            yes,
            dry_run,
        }) => {
            let plan = projects
                .unbind(&project_id, yes && !dry_run)
                .map_err(CliError::Project)?;
            let apply = format!("{} manage doctor unbind {project_id} --yes", settings.prog);
            planned(out, err, output, &plan, Asked::of(yes, dry_run, &apply))
        }
        Command::Doctor(DoctorCommand::Rename {
            old_id,
            new_id,
            yes,
            dry_run,
        }) => {
            let renamed = projects
                .rename(&old_id, &new_id, yes && !dry_run)
                .map_err(CliError::Project)?;
            let apply = format!(
                "{} manage doctor rename {old_id} {new_id} --yes",
                settings.prog
            );
            renamed_answer(out, err, output, (&old_id, &new_id), renamed, &apply)
        }
        Command::Doctor(DoctorCommand::Orphans { action: None }) => {
            let orphans = projects.orphans().map_err(CliError::Project)?;
            output.answer(out, &Orphans(&orphans)).map(|()| Exit::OK)
        }
        Command::Doctor(DoctorCommand::Orphans {
            action:
                Some(OrphansAction::Remove {
                    project_ids,
                    yes,
                    dry_run,
                }),
        }) => {
            let plan = projects
                .remove_orphans(&project_ids, yes && !dry_run)
                .map_err(CliError::Project)?;
            let apply = format!(
                "{} manage doctor orphans remove {} --yes",
                settings.prog,
                project_ids.join(" ")
            );
            planned(out, err, output, &plan, Asked::of(yes, dry_run, &apply))
        }
    };
    wrote.map_err(output_failed)
}

/// `doctor rename`'s answer for `ids` (old, new): a preview says so in a
/// note (JSON), and its exit is "would change" until the rename is made.
fn renamed_answer(
    out: &mut dyn Write,
    err: &mut dyn Write,
    output: &Output<'_>,
    ids: (&str, &str),
    renamed: Renamed,
    apply: &str,
) -> io::Result<Exit> {
    if renamed == Renamed::Planned && output.format() != Format::Text {
        output.previewed(apply, err)?;
    }
    let (from, to) = ids;
    output.answer(out, &Renaming { from, to, renamed })?;
    Ok(match renamed {
        Renamed::Planned => Exit::WOULD_CHANGE,
        Renamed::Nothing | Renamed::Made => Exit::OK,
    })
}

/// What a change was asked: whether `--yes` applies it (`--dry-run` wins),
/// whether `--yes` was overruled, and the command that applies it.
struct Asked<'a> {
    applies: bool,
    ignored: bool,
    command: &'a str,
}

impl<'a> Asked<'a> {
    fn of(yes: bool, dry_run: bool, command: &'a str) -> Asked<'a> {
        Asked {
            applies: yes && !dry_run,
            ignored: yes && dry_run,
            command,
        }
    }
}

/// A plan, written; if `--yes` was overruled by `--dry-run`, saying so. A
/// change not asked to be made is a preview, and says so as a note before
/// the plan (in text the plan's own words already say it).
fn planned(
    out: &mut dyn Write,
    err: &mut dyn Write,
    output: &Output<'_>,
    plan: &project_application::Plan,
    asked: Asked<'_>,
) -> io::Result<Exit> {
    if !asked.applies && output.format() != Format::Text {
        output.previewed(asked.command, err)?;
    }
    match asked.ignored {
        true => output.answer(out, &YesIgnored(plan, output)),
        false => output.answer(out, &Planned(plan, output)),
    }
    .map(|()| after(plan))
}

/// The exit after a plan: a plan that was not made and holds changes is
/// "would change"; one made, or with nothing to make, is ok.
fn after(plan: &project_application::Plan) -> Exit {
    match !plan.applied && !plan.changes.is_empty() {
        true => Exit::WOULD_CHANGE,
        false => Exit::OK,
    }
}

fn output_failed(error: io::Error) -> CliError {
    CliError::Output {
        detail: error.to_string(),
    }
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
