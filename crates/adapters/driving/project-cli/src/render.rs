//! The project commands' answers as a person reads them (text) or a
//! program does (JSON: one document, for jq). A problem carrying a
//! diagnostic (a damaged database) is rendered from the catalog: its
//! message in text, a line in JSON.

use std::io::{self, Write};
use std::path::Path;

use cli_output::{Output, View};
use presentation::line::Line;
use presentation::{Catalog, Render};
use project_application::{Change, Plan, Problem, Registered, Renamed, Shown};
use serde::Serialize;

fn shown(path: &Path) -> String {
    path.display().to_string()
}

/// A problem as JSON, tagged by its kind.
#[derive(Serialize, Debug)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ProblemJson<'a> {
    TwoIds {
        root: &'a str,
        project_ids: &'a [String],
    },
    MissingMarker {
        root: &'a str,
        project_id: &'a str,
    },
    LegacyMarkerOnly {
        root: &'a str,
        project_id: &'a str,
    },
    Unregistered {
        root: &'a str,
        project_id: &'a str,
    },
    Gone {
        project_id: &'a str,
        path: &'a str,
    },
    Orphan {
        project_id: &'a str,
        database: String,
    },
    Damaged {
        project_id: &'a str,
        database: String,
        /// The store's diagnostic of the damage, as a line.
        damage: Box<Line>,
    },
}

impl<'a> ProblemJson<'a> {
    pub fn of(problem: &'a Problem, output: &Output<'_>) -> ProblemJson<'a> {
        match problem {
            Problem::TwoIds { root, ids } => ProblemJson::TwoIds {
                root,
                project_ids: ids,
            },
            Problem::MissingMarker { root, id } => ProblemJson::MissingMarker {
                root,
                project_id: id,
            },
            Problem::LegacyMarkerOnly { root, id } => ProblemJson::LegacyMarkerOnly {
                root,
                project_id: id,
            },
            Problem::Unregistered { root, id } => ProblemJson::Unregistered {
                root,
                project_id: id,
            },
            Problem::Gone { id, path } => ProblemJson::Gone {
                project_id: id,
                path,
            },
            Problem::Orphan { id, database } => ProblemJson::Orphan {
                project_id: id,
                database: shown(database),
            },
            Problem::Damaged {
                id,
                database,
                damage,
            } => ProblemJson::Damaged {
                project_id: id,
                database: shown(database),
                damage: Box::new(output.line(damage)),
            },
        }
    }
}

/// A problem in a sentence, with what fixes it, or that nothing here does.
pub fn problem_line(problem: &Problem, catalog: &Catalog) -> String {
    match problem {
        Problem::TwoIds { root, ids } => format!(
            "{root} is bound to more than one project: {}; run `project repoint <project-id>` to choose one",
            ids.join(", ")
        ),
        Problem::MissingMarker { root, id } => format!(
            "{root} is registered as {id} but has no .ctxloom/project; run `project heal`"
        ),
        Problem::LegacyMarkerOnly { root, id } => format!(
            "{root} names {id} only in a retired marker; run `project heal` to adopt it"
        ),
        Problem::Unregistered { root, id } => format!(
            "{root}/.ctxloom/project names {id}, which the registry does not hold for it; run `project heal`"
        ),
        Problem::Gone { id, path } => {
            format!("{id} is registered for {path}, which no longer exists")
        }
        Problem::Orphan { id, database } => format!(
            "{} is orphaned: no live registered path points at {id}; `project orphans remove {id} --yes` deletes it",
            shown(database)
        ),
        Problem::Damaged {
            id,
            database,
            damage,
        } => format!(
            "{}, the database of {id}: {}; heal reports damage and does not repair it",
            shown(database),
            catalog.message(damage)
        ),
    }
}

/// A registry entry as JSON.
#[derive(Serialize, Debug, PartialEq)]
pub struct EntryJson<'a> {
    project_id: &'a str,
    path: &'a str,
    exists: bool,
}

impl<'a> EntryJson<'a> {
    fn of(entry: &'a Registered) -> EntryJson<'a> {
        EntryJson {
            project_id: &entry.id,
            path: &entry.path,
            exists: entry.exists,
        }
    }
}

/// `project show` as JSON.
#[derive(Serialize, Debug)]
pub struct ShowJson<'a> {
    project_id: Option<&'a str>,
    /// Where the id came from: flag, environment, marker, legacy-marker or
    /// registry.
    source: Option<&'static str>,
    work_root: &'a str,
    root: &'a str,
    marker: Option<&'a str>,
    legacy_marker: Option<&'a str>,
    entries: Vec<EntryJson<'a>>,
    database: Option<String>,
    /// The other live trees holding the project's id: one project, one
    /// database (a second clone with the same committed `.ctxloom/project`).
    shared_with: &'a [String],
    problems: Vec<ProblemJson<'a>>,
}

impl<'a> ShowJson<'a> {
    pub fn of(shown_: &'a Shown, output: &Output<'_>) -> ShowJson<'a> {
        let survey = &shown_.survey;
        ShowJson {
            project_id: survey.resolved.as_ref().map(|(id, _)| id.as_str()),
            source: survey.resolved.as_ref().map(|(_, source)| source.as_str()),
            work_root: &survey.work_root,
            root: &survey.root,
            marker: survey.marker.as_deref(),
            legacy_marker: survey.legacy_marker.as_deref(),
            entries: shown_.entries.iter().map(EntryJson::of).collect(),
            database: shown_.store.as_deref().map(shown),
            shared_with: &shown_.shared_with,
            problems: shown_
                .problems
                .iter()
                .map(|p| ProblemJson::of(p, output))
                .collect(),
        }
    }
}

/// `project show` as text.
pub fn show_text(out: &mut dyn Write, shown_: &Shown, catalog: &Catalog) -> io::Result<()> {
    let survey = &shown_.survey;
    match &survey.resolved {
        Some((id, source)) => writeln!(out, "Project:  {id} (from the {})", source.as_str())?,
        None => writeln!(out, "Project:  none yet (a write would mint one)")?,
    }
    writeln!(out, "Root:     {}", survey.root)?;
    if survey.work_root != survey.root {
        writeln!(
            out,
            "Worktree: {} (a linked worktree of the root, with no marker of its own)",
            survey.work_root
        )?;
    }
    writeln!(
        out,
        "Marker:   {}",
        survey.marker.as_deref().unwrap_or("none")
    )?;
    if let Some(id) = &survey.legacy_marker {
        writeln!(out, "Retired marker: {id}")?;
    }
    if shown_.entries.is_empty() {
        writeln!(out, "Registry: no entry for the root")?;
    }
    for entry in &shown_.entries {
        writeln!(out, "Registry: {}\t{}", entry.id, entry.path)?;
    }
    match &shown_.store {
        Some(store) => writeln!(out, "Database: {}", shown(store))?,
        None => writeln!(out, "Database: none")?,
    }
    for other in &shown_.shared_with {
        writeln!(
            out,
            "Shared:   {other} (another tree holding the same project id: one project, one database)"
        )?;
    }
    problems_text(
        out,
        "Problems:",
        &shown_.problems,
        "No problems found.",
        catalog,
    )
}

fn problems_text(
    out: &mut dyn Write,
    heading: &str,
    problems: &[Problem],
    none: &str,
    catalog: &Catalog,
) -> io::Result<()> {
    if problems.is_empty() {
        return if none.is_empty() {
            Ok(())
        } else {
            writeln!(out, "{none}")
        };
    }
    writeln!(out, "{heading}")?;
    for problem in problems {
        writeln!(out, "  - {}", problem_line(problem, catalog))?;
    }
    Ok(())
}

/// A change as JSON, tagged by its kind.
#[derive(Serialize, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ChangeJson<'a> {
    WriteMarker { root: &'a str, project_id: &'a str },
    Register { project_id: &'a str, path: &'a str },
    Unregister { project_id: &'a str, path: &'a str },
    RemoveDatabase { project_id: &'a str },
}

impl<'a> ChangeJson<'a> {
    pub fn of(change: &'a Change) -> ChangeJson<'a> {
        match change {
            Change::WriteMarker { root, id } => ChangeJson::WriteMarker {
                root,
                project_id: id,
            },
            Change::Register { id, path } => ChangeJson::Register {
                project_id: id,
                path,
            },
            Change::Unregister { id, path } => ChangeJson::Unregister {
                project_id: id,
                path,
            },
            Change::RemoveDatabase { id } => ChangeJson::RemoveDatabase { project_id: id },
        }
    }
}

/// A change in a line.
pub fn change_line(change: &Change) -> String {
    match change {
        Change::WriteMarker { root, id } => format!("write {id} into {root}/.ctxloom/project"),
        Change::Register { id, path } => format!("register {id} for {path}"),
        Change::Unregister { id, path } => format!("unregister {id} for {path}"),
        Change::RemoveDatabase { id } => format!("delete the database directory of {id}"),
    }
}

/// A plan as JSON.
#[derive(Serialize, Debug)]
pub struct PlanJson<'a> {
    changes: Vec<ChangeJson<'a>>,
    unresolved: Vec<ProblemJson<'a>>,
    previous: Option<&'a str>,
}

impl<'a> PlanJson<'a> {
    pub fn of(plan: &'a Plan, output: &Output<'_>) -> PlanJson<'a> {
        PlanJson {
            changes: plan.changes.iter().map(ChangeJson::of).collect(),
            unresolved: plan
                .unresolved
                .iter()
                .map(|p| ProblemJson::of(p, output))
                .collect(),
            previous: plan.previous.as_deref(),
        }
    }
}

/// A plan as text: what changed, or would with `--yes`, and what is left.
pub fn plan_text(out: &mut dyn Write, plan: &Plan, catalog: &Catalog) -> io::Result<()> {
    match (plan.changes.is_empty(), plan.applied) {
        (true, _) => writeln!(out, "Nothing to change.")?,
        (false, true) => writeln!(out, "Changed:")?,
        (false, false) => writeln!(
            out,
            "Would change (run again with --yes to make the change):"
        )?,
    }
    for change in &plan.changes {
        writeln!(out, "  - {}", change_line(change))?;
    }
    if let Some(previous) = &plan.previous {
        writeln!(
            out,
            "It was {previous}, whose database stays; `project show` reports it once nothing points at it."
        )?;
    }
    problems_text(out, "Not resolved:", &plan.unresolved, "", catalog)
}

/// An orphan as JSON.
#[derive(Serialize, Debug, PartialEq)]
pub struct OrphanJson<'a> {
    project_id: &'a str,
    database: String,
}

/// The orphans as JSON; anything else in `orphans` is left out.
pub fn orphans_json(orphans: &[Problem]) -> Vec<OrphanJson<'_>> {
    orphans
        .iter()
        .filter_map(|o| match o {
            Problem::Orphan { id, database } => Some(OrphanJson {
                project_id: id,
                database: shown(database),
            }),
            _ => None,
        })
        .collect()
}

/// The orphans as text, one a line: the id, then its directory.
pub fn orphans_text(out: &mut dyn Write, orphans: &[Problem]) -> io::Result<()> {
    let listed = orphans_json(orphans);
    if listed.is_empty() {
        return writeln!(out, "No orphaned databases.");
    }
    for orphan in listed {
        writeln!(out, "{}\t{}", orphan.project_id, orphan.database)?;
    }
    Ok(())
}

/// `project show`'s answer, in either format, its diagnostics from the
/// catalog.
pub struct Show<'a>(pub &'a Shown, pub &'a Output<'a>);

impl Render for Show<'_> {
    fn json(&self) -> impl Serialize + '_ {
        ShowJson::of(self.0, self.1)
    }

    fn text(&self, out: &mut dyn Write) -> io::Result<()> {
        show_text(out, self.0, self.1.catalog())
    }
}

/// A plan, from `heal`, `repoint`, `unbind` or `orphans remove`, in either format,
/// its diagnostics from the catalog.
pub struct Planned<'a>(pub &'a Plan, pub &'a Output<'a>);

impl Render for Planned<'_> {
    fn json(&self) -> impl Serialize + '_ {
        PlanJson::of(self.0, self.1)
    }

    fn text(&self, out: &mut dyn Write) -> io::Result<()> {
        plan_text(out, self.0, self.1.catalog())
    }
}

/// A plan from a change given `--yes` beside `--dry-run`, which wins: it
/// says `--yes` was ignored and lists what it would do without
/// `--dry-run` (JSON: `yes_ignored_by_dry_run: true` and `would_apply`
/// beside the plan's own fields).
pub struct YesIgnored<'a>(pub &'a Plan, pub &'a Output<'a>);

#[derive(Serialize)]
struct YesIgnoredJson<'a> {
    #[serde(flatten)]
    plan: PlanJson<'a>,
    yes_ignored_by_dry_run: bool,
    would_apply: Vec<String>,
}

impl YesIgnored<'_> {
    fn would_apply(&self) -> Vec<String> {
        self.0.changes.iter().map(change_line).collect()
    }
}

impl Render for YesIgnored<'_> {
    fn json(&self) -> impl Serialize + '_ {
        YesIgnoredJson {
            plan: PlanJson::of(self.0, self.1),
            yes_ignored_by_dry_run: true,
            would_apply: self.would_apply(),
        }
    }

    fn text(&self, out: &mut dyn Write) -> io::Result<()> {
        writeln!(
            out,
            "--yes was given, but --dry-run is absolute: without --dry-run this would:"
        )?;
        for line in self.would_apply() {
            writeln!(out, "  - {line}")?;
        }
        plan_text(out, self.0, self.1.catalog())
    }
}

/// `doctor rename`'s answer, in either format.
pub struct Renaming<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub renamed: Renamed,
}

#[derive(Serialize)]
struct RenamingJson<'a> {
    from: &'a str,
    to: &'a str,
    outcome: &'static str,
}

impl View for Renaming<'_> {
    const TYPE: &'static str = "taskloom.cli.v1.ProjectRename";
}

impl Render for Renaming<'_> {
    fn json(&self) -> impl Serialize + '_ {
        RenamingJson {
            from: self.from,
            to: self.to,
            outcome: match self.renamed {
                Renamed::Nothing => "nothing-to-rename",
                Renamed::Planned => "would-rename",
                Renamed::Made => "renamed",
            },
        }
    }

    fn text(&self, out: &mut dyn Write) -> io::Result<()> {
        let (from, to) = (self.from, self.to);
        match self.renamed {
            Renamed::Nothing => writeln!(out, "Nothing to rename: {from} is already {to}."),
            Renamed::Planned => writeln!(
                out,
                "Would rename {from} to {to} (run again with --yes to make the change)."
            ),
            Renamed::Made => writeln!(out, "Renamed {from} to {to}; {from} still resolves to it."),
        }
    }
}

/// `project orphans`' answer, in either format.
pub struct Orphans<'a>(pub &'a [Problem]);

impl View for Show<'_> {
    const TYPE: &'static str = "taskloom.cli.v1.ProjectShow";
}

impl View for Planned<'_> {
    const TYPE: &'static str = "taskloom.cli.v1.ProjectPlan";
}

impl View for YesIgnored<'_> {
    const TYPE: &'static str = "taskloom.cli.v1.ProjectPlanYesIgnored";
}

impl View for Orphans<'_> {
    const TYPE: &'static str = "taskloom.cli.v1.ProjectOrphans";
}

impl Render for Orphans<'_> {
    fn json(&self) -> impl Serialize + '_ {
        orphans_json(self.0)
    }

    fn text(&self, out: &mut dyn Write) -> io::Result<()> {
        orphans_text(out, self.0)
    }
}

#[cfg(test)]
#[path = "render.test.rs"]
mod tests;
