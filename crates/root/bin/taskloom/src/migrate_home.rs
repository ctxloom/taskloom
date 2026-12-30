//! `taskloom manage migrate home`: the lists and the registry of the older
//! directory moved into taskloom's own (tasks-lib's `migrate_home`). Only
//! the translation is here: what it did, as the answer in either format, and
//! its exit. Nothing else runs it: no command moves a list by itself.

use std::io::{self, Write};
use std::path::Path;

use cli_output::{Output, View};
use cli_support::{Exit, Failure};
use presentation::{Catalog, Format, Render};
use serde::Serialize;
use tasks_lib::{Check, HomeMigration, Outcome, Taskloom};

/// `manage migrate home`: the move from `from` (else the default older
/// directory), a preview only with `dry_run`; its answer on stdout. Exit:
/// ok; "would change" for a preview that has something to do; declined when
/// a project or a path was refused or named.
pub fn command(
    taskloom: &Taskloom,
    from: Option<&Path>,
    dry_run: bool,
    format: Format,
    catalog: &Catalog,
) -> Exit {
    let (out, err) = (&mut io::stdout().lock(), &mut io::stderr().lock());
    let output = Output::new(tasks_cli::PROG, format, catalog);
    match taskloom.migrate_home(from, dry_run) {
        Ok(report) => {
            if dry_run && format != Format::Text {
                let _ = output.previewed("taskloom manage migrate home", err);
            }
            let answered = output.answer(
                out,
                &Moved {
                    report: &report,
                    catalog,
                },
            );
            match answered {
                Ok(()) => exit_of(&report),
                Err(_) => Exit::FAILED,
            }
        }
        Err(failure) => {
            let exit = if refused(&failure) {
                Exit::REFUSED
            } else {
                Exit::FAILED
            };
            let _ = output.failed(&Failure::new(failure, exit), out, err);
            exit
        }
    }
}

/// Whether the run could not begin for a reason of the request or the
/// state, rather than a failure of its own.
fn refused(failure: &coded_diagnostic::Report) -> bool {
    use coded_diagnostic::Diagnostic;
    matches!(
        failure.code(),
        "tasks-lib-migrate-no-home"
            | "tasks-lib-migrate-same-place"
            | "tasks-lib-migrate-no-source"
    )
}

fn exit_of(report: &HomeMigration) -> Exit {
    let refused = !report.obstacles.is_empty();
    let would = report
        .projects
        .iter()
        .any(|p| matches!(p.outcome, Outcome::WouldMove));
    match (refused, would) {
        (true, _) => Exit::REFUSED,
        (false, true) => Exit::WOULD_CHANGE,
        (false, false) => Exit::OK,
    }
}

/// The answer: one line, or one document, for the whole move.
struct Moved<'a> {
    report: &'a HomeMigration,
    catalog: &'a Catalog,
}

impl View for Moved<'_> {
    const TYPE: &'static str = "taskloom.cli.v1.HomeMove";
}

#[derive(Serialize)]
struct MovedJson<'a> {
    /// The older projects directory looked in, there or not.
    source: String,
    projects: Vec<ProjectJson<'a>>,
    /// Everything that stopped the move, all together; when there is any,
    /// nothing was changed.
    obstacles: Vec<ObstacleJson<'a>>,
    entries: usize,
    aliases: usize,
    /// What a move cannot promise, said in words.
    caveats: &'static [&'static str],
}

#[derive(Serialize)]
struct ProjectJson<'a> {
    id: &'a str,
    to: String,
    outcome: &'static str,
    copied: usize,
    /// How many records the list held (every table but the ledger's), the
    /// same in the source and in the copy; null where it was not copied.
    records: Option<u64>,
    /// How many tasks the list held, where this build can read them
    /// (null where it cannot: an older format).
    tasks: Option<u64>,
    /// How the list was checked: `bytes+integrity`, or
    /// `bytes+integrity+export`; `""` where it was not copied.
    checked: &'static str,
    /// The refusal's code, `""` where there is none.
    code: &'a str,
    /// The refusal in words, `""` where there is none.
    message: String,
}

#[derive(Serialize)]
struct ObstacleJson<'a> {
    /// The project it is of, `""` where it is of none.
    project: &'a str,
    code: &'a str,
    message: String,
}

/// What a move cannot promise, in the report of every run: the page's
/// export comparison, and the connection that ignores the lock.
const CAVEATS: &[&str] = &[
    "A list written by the installed taskloom is of a format this build cannot export, so its export was not compared with the copy's: it was checked byte for byte and by SQLite's own integrity check (`checked` says which, for each list).",
    "A connection that ignores a list's lock (a taskloom from before the lock, or any program that opens the file) can still write into the file set aside as state.db.moved-<time>, or into its log (state.db-wal.moved-<time>, which SQLite does not pair with it), after the move: such a write is not in the new list.",
];

/// The word an outcome goes by: stable, in both formats.
fn word(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::Moved => "moved",
        Outcome::WouldMove => "would-move",
        Outcome::AlreadyMoved => "already-moved",
        Outcome::Waiting => "waiting",
        Outcome::Blocked(_) => "blocked",
    }
}

/// The words a check goes by: stable, in both formats.
fn checked_word(checked: Option<Check>) -> &'static str {
    match checked {
        None => "",
        Some(Check::BytesAndIntegrity) => "bytes+integrity",
        Some(Check::BytesIntegrityAndExport) => "bytes+integrity+export",
    }
}

impl Moved<'_> {
    fn why(&self, outcome: &Outcome) -> Option<String> {
        match outcome {
            Outcome::Blocked(refusal) => Some(self.catalog.message(refusal)),
            _ => None,
        }
    }
}

impl Render for Moved<'_> {
    fn json(&self) -> impl Serialize + '_ {
        use coded_diagnostic::Diagnostic;
        MovedJson {
            source: self.report.source.display().to_string(),
            projects: self
                .report
                .projects
                .iter()
                .map(|p| ProjectJson {
                    id: &p.id,
                    to: p.to.display().to_string(),
                    outcome: word(&p.outcome),
                    copied: p.copied,
                    records: p.records,
                    tasks: p.tasks,
                    checked: checked_word(p.checked),
                    code: match &p.outcome {
                        Outcome::Blocked(refusal) => refusal.code(),
                        _ => "",
                    },
                    message: self.why(&p.outcome).unwrap_or_default(),
                })
                .collect(),
            obstacles: self
                .report
                .obstacles
                .iter()
                .map(|o| ObstacleJson {
                    project: o.project.as_deref().unwrap_or(""),
                    code: o.cause.code(),
                    message: self.catalog.message(&o.cause),
                })
                .collect(),
            entries: self.report.entries,
            aliases: self.report.aliases,
            caveats: CAVEATS,
        }
    }

    fn text(&self, out: &mut dyn Write) -> io::Result<()> {
        for project in &self.report.projects {
            let (word, id) = (word(&project.outcome), &project.id);
            write!(out, "{word} {id} {}", project.to.display())?;
            if let Some(records) = project.records {
                write!(
                    out,
                    " [{records} records (table rows, the ledger's not counted)"
                )?;
                if let Some(tasks) = project.tasks {
                    write!(out, ", {tasks} tasks")?;
                }
                write!(out, "]")?;
            }
            if let Some(checked) = project.checked {
                let said = match checked {
                    Check::BytesAndIntegrity => "bytes and integrity; no export compared",
                    Check::BytesIntegrityAndExport => "bytes, integrity and export",
                };
                write!(out, " [checked: {said}]")?;
            }
            if project.copied > 0 {
                write!(out, " (+{} files beside it)", project.copied)?;
            }
            if let Some(why) = self.why(&project.outcome) {
                write!(out, ": {why}")?;
            }
            writeln!(out)?;
        }
        if self.report.projects.is_empty() && self.report.obstacles.is_empty() {
            writeln!(
                out,
                "nothing to move: {} holds no lists of taskloom's",
                self.report.source.display()
            )?;
        }
        for obstacle in &self.report.obstacles {
            writeln!(
                out,
                "obstacle {}{}",
                obstacle
                    .project
                    .as_deref()
                    .map(|p| format!("{p}: "))
                    .unwrap_or_default(),
                self.catalog.message(&obstacle.cause)
            )?;
        }
        if !self.report.obstacles.is_empty() {
            writeln!(out, "nothing was changed: the older place goes on working")?;
        }
        writeln!(
            out,
            "registered {} entr{} and {} old name{}{}",
            self.report.entries,
            if self.report.entries == 1 { "y" } else { "ies" },
            self.report.aliases,
            if self.report.aliases == 1 { "" } else { "s" },
            if self.report.dry_run {
                " (preview: nothing changed)"
            } else {
                ""
            }
        )?;
        for caveat in CAVEATS {
            writeln!(out, "note: {caveat}")?;
        }
        Ok(())
    }
}
