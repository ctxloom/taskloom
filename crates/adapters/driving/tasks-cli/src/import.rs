//! `import`: a command group of its own, which a binary mounts beside the
//! task commands and runs on an importer it builds for `import` alone
//! ([`run_import`]), so no other command reaches the
//! JSONL task logs; and its answer: what each project's log came to, and
//! everything that could not be brought over, as text or JSON, its
//! diagnostics rendered from the catalog.

use std::io::{self, Write};

use cli_output::{Output, View};
use cli_support::Exit;
use presentation::line::Line;
use presentation::{Catalog, Format, Render};
use serde::Serialize;
use tasks_application::{ImportReport, ImportRequest, ImportService, Lost, ProjectImport};

use crate::{answered, dead_lettered, finish_with, output_failed, render, CliError};

/// `import`, mounted beside the task commands.
#[derive(clap::Subcommand, Clone, PartialEq, Eq, Debug)]
pub enum ImportGroup {
    /// Import Go taskloom's task logs (~/.ctxloom/tasks/<project-id>.jsonl)
    /// into each project's store: every project's, or --project's alone.
    /// Running it again imports only what is new.
    Import,
}

/// `import` on `importer`, of `--project`'s log or every one, written in
/// `format`: its report on `out`, and the exit, a failure (32) when the import
/// could not start or left something behind.
pub async fn run_import<S: ImportService>(
    project: Option<String>,
    format: Format,
    catalog: &Catalog,
    importer: &mut S,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Exit {
    let output = Output::new(crate::PROG, format, catalog);
    let result = match importer.import(ImportRequest { project }).await {
        Ok(report) => imported(&report, &output, out, err),
        Err(e) => Err(CliError::App(e)),
    };
    finish_with(result, &output, out, err)
}

/// Render the report; refuse when it left something behind, so a script
/// sees it in the exit code.
fn imported(
    report: &ImportReport,
    output: &Output<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Exit, CliError> {
    dead_lettered(&report.dead_letters, output, err).map_err(output_failed)?;
    let failure = (!report.complete()).then(|| {
        let stopped = report
            .projects
            .iter()
            .filter(|p| p.failed.is_some())
            .count();
        let lost = report.projects.iter().map(|p| p.lost.len()).sum();
        CliError::Incomplete { stopped, lost }
    });
    answered(&Imported { report, output }, failure, output, out, err)
}

/// An import's report, with the catalog its diagnostics are rendered from:
/// JSON the whole report; text a line per project.
pub struct Imported<'a> {
    pub report: &'a ImportReport,
    pub output: &'a Output<'a>,
}

impl View for Imported<'_> {
    const TYPE: &'static str = "taskloom.cli.v1.TaskLogImport";
}

impl Render for Imported<'_> {
    fn json(&self) -> impl Serialize + '_ {
        ImportJson::of(self.report, self.output)
    }

    fn text(&self, out: &mut dyn Write) -> io::Result<()> {
        text(out, self.report, self.output.catalog())
    }
}

/// The report as JSON.
#[derive(Serialize)]
pub struct ImportJson<'a> {
    /// Whether everything was brought over.
    complete: bool,
    projects: Vec<ProjectJson<'a>>,
}

#[derive(Serialize)]
struct ProjectJson<'a> {
    project_id: &'a str,
    failed: Option<Line>,
    records: usize,
    repeated: usize,
    tasks: usize,
    applied: usize,
    already: usize,
    unchanged: usize,
    ignored: usize,
    repaired: usize,
    lost: Vec<LostJson<'a>>,
}

#[derive(Serialize)]
struct LostJson<'a> {
    line: u32,
    op: &'static str,
    harp_id: &'a str,
    text: &'a str,
    why: Line,
}

impl<'a> ImportJson<'a> {
    /// `report` as JSON, each diagnostic a line from `output`.
    pub fn of(report: &'a ImportReport, output: &Output<'_>) -> ImportJson<'a> {
        ImportJson {
            complete: report.complete(),
            projects: report
                .projects
                .iter()
                .map(|p| project_json(p, output))
                .collect(),
        }
    }
}

fn project_json<'a>(project: &'a ProjectImport, output: &Output<'_>) -> ProjectJson<'a> {
    ProjectJson {
        project_id: &project.project_id,
        failed: project.failed.as_ref().map(|r| output.line(r)),
        records: project.records,
        repeated: project.repeated,
        tasks: project.tasks,
        applied: project.applied,
        already: project.already,
        unchanged: project.unchanged,
        ignored: project.ignored,
        repaired: project.repaired,
        lost: project
            .lost
            .iter()
            .map(|lost| LostJson {
                line: lost.line,
                op: lost.op,
                harp_id: &lost.harp_id,
                text: &lost.text,
                why: output.line(&lost.why),
            })
            .collect(),
    }
}

/// The report as text: a line per project, then a line per record left
/// behind and the reason the project stopped, if it did, each reason its
/// message from `catalog`.
pub fn text(out: &mut dyn Write, report: &ImportReport, catalog: &Catalog) -> io::Result<()> {
    for project in &report.projects {
        writeln!(out, "{}: {}", project.project_id, summary(project))?;
        for lost in &project.lost {
            writeln!(out, "  not imported: {}", lost_line(lost, catalog))?;
        }
        if let Some(failed) = &project.failed {
            writeln!(out, "  stopped: {}", catalog.message(failed))?;
        }
    }
    Ok(())
}

/// What a project's import counted, the counts that are zero left out
/// after the first three.
fn summary(project: &ProjectImport) -> String {
    let mut parts = vec![
        format!("{} records", project.records),
        format!("{} tasks added", project.tasks),
        format!("{} records imported", project.applied),
    ];
    let optional = [
        (project.already, "already imported"),
        (project.repeated, "repeated lines skipped"),
        (project.unchanged, "retags changing nothing"),
        (project.ignored, "to no live task, as Go ignores them"),
        (project.repaired, "displaced adds Go's repair re-added"),
        (project.lost.len(), "not imported"),
    ];
    parts.extend(
        optional
            .iter()
            .filter(|(count, _)| *count > 0)
            .map(|(count, what)| format!("{count} {what}")),
    );
    parts.join(", ")
}

fn lost_line(lost: &Lost, catalog: &Catalog) -> String {
    let mut line = format!("line {}, {} {}", lost.line, lost.op, lost.harp_id);
    if !lost.text.is_empty() {
        line.push_str(&format!(" {:?}", render::headline(&lost.text)));
    }
    line.push_str(&format!(": {}", catalog.message(&lost.why)));
    line
}

#[cfg(test)]
#[path = "import.test.rs"]
mod tests;
