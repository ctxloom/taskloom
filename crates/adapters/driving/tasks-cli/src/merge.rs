//! `tasks import`: one project's tasks merged into another's, and its
//! answer: what became of each source task, as a person reads it and as a
//! program does (one JSON document), and the command that applies a
//! report.

use std::io::{self, Write};

use clap::Args;
use cli_output::View;
use cli_support::Exit;
use presentation::{text, Render};
use serde::Serialize;
use tasks_application::{MergeRequest, MergeService, Merging, Outcome};

use crate::commands::{ApplyArgs, Ctx};
use crate::shell::shell_word;
use crate::{answered, dead_lettered, output_failed, CliError, Notice, PROG};

/// `tasks import`'s arguments.
#[derive(Args, Debug)]
pub struct ImportArgs {
    /// The project to take tasks from: its id, or the path to its
    /// state.db (read, never written).
    source: String,
    #[command(flatten)]
    apply: ApplyArgs,
}

/// Merge the source's tasks into this project's: say the project written
/// to, dead letters, and the report; after a report that would change
/// something, say nothing was imported and the command that does it.
/// Conflicts end the command refused, in the report's own document.
pub(crate) async fn import(
    args: ImportArgs,
    ctx: Ctx<'_>,
    service: &mut impl MergeService,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Exit, CliError> {
    let apply = ImportArgs {
        source: args.source.clone(),
        apply: args.apply,
    };
    let request = MergeRequest {
        project: ctx.project.clone(),
        source: args.source,
        apply: args.apply.applies(),
    };
    let output = ctx.output;
    let merging = service.merge(request).await.map_err(CliError::App)?;
    dead_lettered(&merging.dead_letters, output, err).map_err(output_failed)?;
    if let (Some(target), true) = (&merging.target, merging.applied) {
        output
            .notice(&Notice::project(target, ctx.via), err)
            .map_err(output_failed)?;
    }
    if !merging.applied && merging.would_change() {
        let command = format!("{PROG} tasks import {} --yes", shell_word(&apply.source));
        output.previewed(&command, err).map_err(output_failed)?;
    }
    let failure = match merging.count(Outcome::Conflict) {
        0 => None,
        count => Some(CliError::ImportConflicts { count }),
    };
    let exit = answered(&MergeReport(&merging), failure, output, out, err)?;
    match exit {
        Exit::OK => Ok(args.apply.exit_after(merging.would_change())),
        refused => Ok(refused),
    }
}

/// A merge's report: JSON its fields in this order; text a line of counts
/// and a line for each task the merge does something about.
pub struct MergeReport<'a>(pub &'a Merging);

#[derive(Serialize)]
struct ReportJson<'a> {
    source: SourceJson<'a>,
    target: Option<TargetJson<'a>>,
    tasks_added: usize,
    tasks_extended: usize,
    tasks_already: usize,
    tasks_ahead: usize,
    tasks_removed: usize,
    tasks_conflicting: usize,
    events_applied: usize,
    tasks: Vec<TaskJson<'a>>,
}

#[derive(Serialize)]
struct SourceJson<'a> {
    project_id: &'a str,
    store: String,
}

#[derive(Serialize)]
struct TargetJson<'a> {
    project_id: &'a str,
}

#[derive(Serialize)]
struct TaskJson<'a> {
    harp_id: &'a str,
    outcome: &'static str,
    events: usize,
    differs: &'a Vec<&'static str>,
}

impl View for MergeReport<'_> {
    const TYPE: &'static str = "taskloom.cli.v1.TaskMerge";
}

impl Render for MergeReport<'_> {
    fn json(&self) -> impl Serialize + '_ {
        let merging = self.0;
        ReportJson {
            source: SourceJson {
                project_id: &merging.source.id,
                store: merging.source.store.display().to_string(),
            },
            target: merging.target.as_ref().map(|target| TargetJson {
                project_id: &target.id,
            }),
            tasks_added: merging.count(Outcome::Added),
            tasks_extended: merging.count(Outcome::Extended),
            tasks_already: merging.count(Outcome::Already),
            tasks_ahead: merging.count(Outcome::Ahead),
            tasks_removed: merging.count(Outcome::Removed),
            tasks_conflicting: merging.count(Outcome::Conflict),
            events_applied: merging.events(),
            tasks: merging
                .tasks
                .iter()
                .map(|t| TaskJson {
                    harp_id: &t.harp_id,
                    outcome: t.outcome.as_str(),
                    events: t.events,
                    differs: &t.differs,
                })
                .collect(),
        }
    }

    fn text(&self, out: &mut dyn Write) -> io::Result<()> {
        let merging = self.0;
        let verb = if merging.applied {
            "Imported"
        } else {
            "Would import"
        };
        writeln!(
            out,
            "{verb} from {}: {} added, {} extended, {} already there, {} ahead, {} removed in the source, {} in conflict ({} event(s)).",
            merging.source.id,
            merging.count(Outcome::Added),
            merging.count(Outcome::Extended),
            merging.count(Outcome::Already),
            merging.count(Outcome::Ahead),
            merging.count(Outcome::Removed),
            merging.count(Outcome::Conflict),
            merging.events(),
        )?;
        let shown: Vec<_> = merging
            .tasks
            .iter()
            .filter(|t| t.outcome != Outcome::Already)
            .collect();
        let id_width = shown
            .iter()
            .map(|t| text::width(&t.harp_id))
            .max()
            .unwrap_or(0);
        for task in shown {
            let differs = match task.differs.is_empty() {
                true => String::new(),
                false => format!(" (differs: {})", task.differs.join(", ")),
            };
            writeln!(
                out,
                "  {}  {}{differs}",
                text::pad(&task.harp_id, id_width),
                task.outcome.as_str()
            )?;
        }
        Ok(())
    }
}
