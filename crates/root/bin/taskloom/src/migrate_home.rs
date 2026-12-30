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
        "tasks-lib-migrate-no-home" | "tasks-lib-migrate-same-place"
    )
}

fn exit_of(report: &HomeMigration) -> Exit {
    let refused = report
        .projects
        .iter()
        .any(|p| matches!(p.outcome, Outcome::Refused(_)))
        || !report.conflicts.is_empty()
        || !report.refused_aliases.is_empty();
    let would = report.projects.iter().any(|p| {
        matches!(
            p.outcome,
            Outcome::WouldMove | Outcome::WouldTombstone | Outcome::WouldComplete
        )
    });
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
    projects: Vec<ProjectJson<'a>>,
    conflicts: Vec<ConflictJson<'a>>,
    entries: usize,
    aliases: usize,
    refused_aliases: &'a [String],
}

#[derive(Serialize)]
struct ProjectJson<'a> {
    id: &'a str,
    to: String,
    outcome: &'static str,
    copied: usize,
    /// How the list was checked: `bytes+integrity`, or
    /// `bytes+integrity+export`; `""` where it was not copied.
    checked: &'static str,
    /// The refusal's code, `""` where there is none.
    code: &'a str,
    /// The refusal in words, `""` where there is none.
    message: String,
}

#[derive(Serialize)]
struct ConflictJson<'a> {
    path: &'a str,
    ids: &'a [String],
}

/// The word an outcome goes by: stable, in both formats.
fn word(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::Moved => "moved",
        Outcome::WouldMove => "would-move",
        Outcome::AlreadyMoved => "already-moved",
        Outcome::Completed => "completed",
        Outcome::WouldComplete => "would-complete",
        Outcome::Tombstoned => "set-aside",
        Outcome::WouldTombstone => "would-set-aside",
        Outcome::Refused(_) => "refused",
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
            Outcome::Refused(refusal) => Some(self.catalog.message(refusal)),
            _ => None,
        }
    }
}

impl Render for Moved<'_> {
    fn json(&self) -> impl Serialize + '_ {
        use coded_diagnostic::Diagnostic;
        MovedJson {
            projects: self
                .report
                .projects
                .iter()
                .map(|p| ProjectJson {
                    id: &p.id,
                    to: p.to.display().to_string(),
                    outcome: word(&p.outcome),
                    copied: p.copied,
                    checked: checked_word(p.checked),
                    code: match &p.outcome {
                        Outcome::Refused(refusal) => refusal.code(),
                        _ => "",
                    },
                    message: self.why(&p.outcome).unwrap_or_default(),
                })
                .collect(),
            conflicts: self
                .report
                .conflicts
                .iter()
                .map(|c| ConflictJson {
                    path: &c.path,
                    ids: &c.ids,
                })
                .collect(),
            entries: self.report.entries,
            aliases: self.report.aliases,
            refused_aliases: &self.report.refused_aliases,
        }
    }

    fn text(&self, out: &mut dyn Write) -> io::Result<()> {
        for project in &self.report.projects {
            let (word, id) = (word(&project.outcome), &project.id);
            write!(out, "{word} {id} {}", project.to.display())?;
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
        for conflict in &self.report.conflicts {
            writeln!(
                out,
                "conflict {} is registered for {}: none of its entries is moved",
                conflict.path,
                conflict.ids.join(", ")
            )?;
        }
        for alias in &self.report.refused_aliases {
            writeln!(
                out,
                "refused the old name {alias}: the registry holds it for another project"
            )?;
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
        )
    }
}
