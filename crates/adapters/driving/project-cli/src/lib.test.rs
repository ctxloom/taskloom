//! The group parsed as a binary mounts it, run over a fake port: what each
//! command asks for, and how its answer is written.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use clap::Parser;
use coded_diagnostic::{code, Diagnostic, Report};
use presentation::{Catalog, Format};
use project_application::{
    Change, Checked, IdSource, ProjectAdmin, ProjectRename, Projects, Registered, RenameError,
    Renamed, StoreCheck, Survey,
};
use serde_json::{json, Value};

use super::{run, Command, DoctorCommand, OrphansAction, ProjectCommand, Settings};

/// A binary mounting the group beside nothing else.
#[derive(Parser, Debug)]
struct Bin {
    #[command(subcommand)]
    group: Group,
}

#[derive(clap::Subcommand, Debug)]
enum Group {
    #[command(subcommand)]
    Project(ProjectCommand),
    #[command(subcommand)]
    Doctor(DoctorCommand),
}

fn parse(args: &[&str]) -> Command {
    match Bin::try_parse_from(std::iter::once("bin").chain(args.iter().copied()))
        .unwrap()
        .group
    {
        Group::Project(project) => Command::Project(project),
        Group::Doctor(doctor) => Command::Doctor(doctor),
    }
}

struct Fake {
    survey: Survey,
    pinned: Vec<Option<String>>,
    applied: Vec<Vec<Change>>,
    renamed: Vec<(String, String, bool)>,
    rename_answer: std::cell::RefCell<Result<Renamed, RenameError>>,
}

impl ProjectRename for Fake {
    fn rename(&mut self, from: &str, to: &str, apply: bool) -> Result<Renamed, RenameError> {
        self.renamed.push((from.to_string(), to.to_string(), apply));
        self.rename_answer.borrow().clone()
    }
}

impl ProjectAdmin for Fake {
    fn survey(&mut self, pinned: Option<&str>) -> Result<Survey, Report> {
        self.pinned.push(pinned.map(str::to_string));
        Ok(self.survey.clone())
    }

    fn apply(&mut self, _: &Survey, changes: &[Change]) -> Result<(), Report> {
        self.applied.push(changes.to_vec());
        Ok(())
    }
}

/// A database check answering `found`.
struct FakeCheck {
    found: Checked,
}

impl StoreCheck for FakeCheck {
    fn check(&mut self, _: &Path) -> Result<Checked, Report> {
        Ok(self.found.clone())
    }
}

fn entry(id: &str, path: &str, exists: bool) -> Registered {
    Registered {
        id: id.to_string(),
        path: path.to_string(),
        canonical: path.to_string(),
        exists,
    }
}

/// The fake's projects directory.
const PROJECTS: &str = "/h/.ctxloom/projects";

/// `rel` (`/`-separated) under [`PROJECTS`], displayed as the application
/// joins it: by the host's separator (`\` on Windows).
fn database(rel: &str) -> String {
    rel.split('/')
        .fold(PathBuf::from(PROJECTS), |path, part| path.join(part))
        .display()
        .to_string()
}

/// /w marked `m` but registered as `a`; a stray database.
fn projects() -> Projects<Fake, FakeCheck> {
    checked(Checked::Intact)
}

/// [`projects`], its database's check finding `found`.
fn checked(found: Checked) -> Projects<Fake, FakeCheck> {
    let admin = Fake {
        survey: Survey {
            work_root: "/w".to_string(),
            root: "/w".to_string(),
            resolved: Some(("m".to_string(), IdSource::Marker)),
            marker: Some("m".to_string()),
            legacy_marker: None,
            registry: vec![entry("a", "/w", true), entry("t", "/gone", false)],
            databases: vec!["stray".to_string(), "t".to_string()],
            projects: PathBuf::from(PROJECTS),
        },
        pinned: Vec::new(),
        applied: Vec::new(),
        renamed: Vec::new(),
        rename_answer: std::cell::RefCell::new(Ok(Renamed::Planned)),
    };
    Projects::new(admin, FakeCheck { found })
}

/// A store's damage, its catalog message differing from its English.
const STORE: (&str, &str) = (
    "fake-store",
    "fake-store-damaged = from the catalog: { $first } (+{ $more })\n",
);

/// The program's own message of a preview's note.
const PROGRAM: (&str, &str) = (
    "taskloom",
    "taskloom-previewed = changed nothing; to apply exactly this, run { $apply_command }\n",
);

fn catalog() -> Catalog {
    Catalog::en_us(&[project_application::EN_US, super::EN_US, STORE, PROGRAM])
        .expect("the catalog loads")
}

fn damage() -> Report {
    Report::new("fake-store-damaged")
        .arg("first", "row 2 missing from index i")
        .arg("more", 1u64)
}

fn format(json: bool) -> Format {
    if json {
        Format::Json
    } else {
        Format::Text
    }
}

struct Ran {
    code: u8,
    out: String,
    err: String,
}

fn ran(args: &[&str], json: bool, projects: &mut Projects<Fake, FakeCheck>) -> Ran {
    let settings = Settings {
        format: format(json),
        project: None,
        prog: "taskloom",
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(
        parse(args),
        &settings,
        &catalog(),
        projects,
        &mut out,
        &mut err,
    );
    Ran {
        code: code.code(false),
        out: String::from_utf8(out).unwrap(),
        err: String::from_utf8(err).unwrap(),
    }
}

/// The envelope the command printed on stdout, its stderr empty.
fn envelope(ran: &Ran) -> Value {
    assert_eq!(ran.err, "", "everything is on stdout under json");
    serde_json::from_str(&ran.out).expect("one JSON document")
}

/// The value of the answer the command printed, in an envelope with no
/// error.
fn document(ran: &Ran) -> Value {
    assert_eq!(ran.code, 0, "{}", ran.err);
    let envelope = envelope(ran);
    assert_eq!(envelope["tidemark"], 1);
    assert_eq!(envelope["source"], "taskloom");
    assert_eq!(envelope["error"], Value::Null);
    envelope["value"].clone()
}

/// The codes of the notes of the envelope the command printed.
fn note_codes(ran: &Ran) -> Vec<String> {
    envelope(ran)["notes"]
        .as_array()
        .expect("notes")
        .iter()
        .map(|note| note["code"].as_str().expect("a code").to_string())
        .collect()
}

#[test]
fn test_each_command_parses() {
    assert_eq!(
        parse(&["project", "show"]),
        Command::Project(ProjectCommand::Show)
    );
    assert_eq!(
        parse(&["doctor", "heal", "--yes"]),
        Command::Doctor(DoctorCommand::Heal {
            yes: true,
            dry_run: false
        })
    );
    assert_eq!(
        parse(&["doctor", "repoint", "t", "--share"]),
        Command::Doctor(DoctorCommand::Repoint {
            project_id: "t".to_string(),
            share: true,
            yes: false,
            dry_run: false,
        })
    );
    assert_eq!(
        parse(&["doctor", "unbind", "t", "--yes"]),
        Command::Doctor(DoctorCommand::Unbind {
            project_id: "t".to_string(),
            yes: true,
            dry_run: false,
        })
    );
    assert_eq!(
        parse(&["doctor", "orphans"]),
        Command::Doctor(DoctorCommand::Orphans { action: None })
    );
    assert_eq!(
        parse(&["doctor", "orphans", "remove", "x", "y"]),
        Command::Doctor(DoctorCommand::Orphans {
            action: Some(OrphansAction::Remove {
                project_ids: vec!["x".to_string(), "y".to_string()],
                yes: false,
                dry_run: false,
            })
        })
    );
    assert!(
        Bin::try_parse_from(["bin", "doctor", "orphans", "remove"]).is_err(),
        "a removal names what it removes"
    );
}

#[test]
fn test_show_as_json_is_one_document_with_every_part() {
    let ran = ran(&["project", "show"], true, &mut projects());
    assert_eq!(
        document(&ran),
        json!({
            "project_id": "m",
            "source": "marker",
            "work_root": "/w",
            "root": "/w",
            "marker": "m",
            "legacy_marker": null,
            "entries": [{"project_id": "a", "path": "/w", "exists": true}],
            "database": database("m/state.db"),
            "shared_with": [],
            "problems": [
                {"kind": "two-ids", "root": "/w", "project_ids": ["a", "m"]},
                {"kind": "gone", "project_id": "t", "path": "/gone"},
                {"kind": "orphan", "project_id": "stray", "database": database("stray")},
                {"kind": "orphan", "project_id": "t", "database": database("t")},
            ],
        })
    );
}

#[test]
fn test_show_as_json_lists_the_other_trees_sharing_the_project() {
    let mut survey = projects().admin().survey.clone();
    survey.registry = vec![
        entry("m", "/w", true),
        entry("m", "/clone", true),
        entry("m", "/gone", false),
    ];
    let admin = Fake {
        survey,
        pinned: Vec::new(),
        applied: Vec::new(),
        renamed: Vec::new(),
        rename_answer: std::cell::RefCell::new(Ok(Renamed::Planned)),
    };
    let mut projects = Projects::new(
        admin,
        FakeCheck {
            found: Checked::Intact,
        },
    );
    let shown = document(&ran(&["project", "show"], true, &mut projects));
    assert_eq!(shown["shared_with"], json!(["/clone"]));
    assert_eq!(
        shown["problems"],
        json!([
            {"kind": "gone", "project_id": "m", "path": "/gone"},
            {"kind": "orphan", "project_id": "stray", "database": database("stray")},
            {"kind": "orphan", "project_id": "t", "database": database("t")},
        ]),
        "sharing is no problem"
    );
}

#[test]
fn test_show_as_text() {
    let ran = ran(&["project", "show"], false, &mut projects());
    assert_eq!(ran.code, 0);
    assert_eq!(
        ran.out.lines().take(5).collect::<Vec<_>>(),
        [
            "Project:  m (from the marker)",
            "Root:     /w",
            "Marker:   m",
            "Registry: a\t/w",
            format!("Database: {}", database("m/state.db")).as_str(),
        ]
    );
    assert!(ran
        .out
        .contains("Problems:\n  - /w is bound to more than one project: a, m"));
}

#[test]
fn test_heal_reports_and_changes_only_with_yes() {
    let mut projects = projects();
    let would = ran(&["doctor", "heal"], true, &mut projects);
    assert_eq!(
        document(&would),
        json!({
            "changes": [
                {"kind": "register", "project_id": "m", "path": "/w"},
                {"kind": "unregister", "project_id": "a", "path": "/w"},
            ],
            "unresolved": [],
            "previous": null,
        })
    );
    assert_eq!(note_codes(&would), ["taskloom-previewed"]);
    let preview = envelope(&would)["notes"][0].clone();
    assert_eq!(preview["severity_text"], "INFO");
    assert_eq!(
        preview["ext"]["args"]["apply_command"],
        "taskloom manage doctor heal --yes"
    );
    let made = ran(&["doctor", "heal", "--yes"], false, &mut projects);
    assert_eq!(made.code, 0);
    assert!(
        made.out.starts_with("Changed:\n  - register m for /w\n"),
        "{}",
        made.out
    );
}

#[test]
fn test_heal_reports_damage_from_the_catalog_in_one_document_or_a_line() {
    let mut projects = checked(Checked::Damaged(damage()));
    let found = ran(&["doctor", "heal"], true, &mut projects);
    let unresolved = &document(&found)["unresolved"];
    assert_eq!(unresolved[0]["kind"], "damaged");
    assert_eq!(unresolved[0]["project_id"], "m");
    assert_eq!(unresolved[0]["database"], database("m/state.db"));
    let damage = &unresolved[0]["damage"];
    assert_eq!(damage["code"], "fake-store-damaged");
    assert_eq!(
        damage["message"],
        "from the catalog: row 2 missing from index i (+1)"
    );
    assert_eq!(damage["severity_text"], "ERROR");
    assert_eq!(damage["ext"]["args"]["more"], 1);
    let found = ran(&["doctor", "heal"], false, &mut projects);
    assert_eq!(found.code, 0);
    assert!(
        found.out.ends_with(&format!(
            "Not resolved:\n  - {}, the database of m: \
             from the catalog: row 2 missing from index i (+1); \
             heal reports damage and does not repair it\n",
            database("m/state.db")
        )),
        "{}",
        found.out
    );
}

#[test]
fn test_repoint_reports_what_it_was() {
    let ran = ran(&["doctor", "repoint", "t"], true, &mut projects());
    let doc = document(&ran);
    assert_eq!(doc["previous"], "m");
    assert_eq!(doc["changes"][0]["kind"], "write-marker");
}

// The fake's registry holds `a` for /w (the root) and `t` for /gone: unbinding
// all but `t` takes `a` out, and the answer says so, as a plan.
#[test]
fn test_unbind_previews_by_default_and_applies_with_yes() {
    let mut projects = projects();
    let preview = ran(&["doctor", "unbind", "t"], true, &mut projects);
    let doc = document(&preview);
    assert_eq!(note_codes(&preview), ["taskloom-previewed"]);
    assert_eq!(doc["changes"][0]["kind"], "unregister");
    assert_eq!(doc["changes"][0]["project_id"], "a");
    assert_eq!(doc["changes"][0]["path"], "/w");
    assert!(projects.admin().applied.is_empty());
    let made = ran(&["doctor", "unbind", "t", "--yes"], true, &mut projects);
    assert_eq!(note_codes(&made), Vec::<String>::new(), "a change made");
    assert_eq!(document(&made)["changes"][0]["kind"], "unregister");
    assert_eq!(
        projects.admin().applied,
        [vec![Change::Unregister {
            id: "a".to_string(),
            path: "/w".to_string()
        }]]
    );
}

#[test]
fn test_unbind_dry_run_wins_over_yes() {
    let mut projects = projects();
    let ran = ran(
        &["doctor", "unbind", "t", "--yes", "--dry-run"],
        true,
        &mut projects,
    );
    let doc = document(&ran);
    assert_eq!(doc["yes_ignored_by_dry_run"], true);
    assert_eq!(note_codes(&ran), ["taskloom-previewed"]);
    assert!(projects.admin().applied.is_empty());
}

#[test]
fn test_rename_parses_both_ids_and_the_flags() {
    assert_eq!(
        parse(&["doctor", "rename", "old", "new", "--yes"]),
        Command::Doctor(DoctorCommand::Rename {
            old_id: "old".to_string(),
            new_id: "new".to_string(),
            yes: true,
            dry_run: false,
        })
    );
    assert!(Bin::try_parse_from(["bin", "doctor", "rename", "old"]).is_err());
}

#[test]
fn test_rename_previews_by_default_and_applies_with_yes() {
    let mut projects = projects();
    let preview = ran(&["doctor", "rename", "old", "new"], true, &mut projects);
    assert_eq!(note_codes(&preview), ["taskloom-previewed"]);
    let doc = document(&preview);
    assert_eq!(doc["from"], "old");
    assert_eq!(doc["to"], "new");
    assert_eq!(doc["outcome"], "would-rename");
    projects.admin().rename_answer.replace(Ok(Renamed::Made));
    let made = ran(
        &["doctor", "rename", "old", "new", "--yes"],
        true,
        &mut projects,
    );
    assert_eq!(note_codes(&made), Vec::<String>::new(), "a change made");
    assert_eq!(document(&made)["outcome"], "renamed");
    assert_eq!(
        projects.admin().renamed,
        [
            ("old".to_string(), "new".to_string(), false),
            ("old".to_string(), "new".to_string(), true)
        ]
    );
}

#[test]
fn test_rename_dry_run_wins_over_yes_and_a_finished_rename_says_so() {
    let mut projects = projects();
    let dry = ran(
        &["doctor", "rename", "old", "new", "--yes", "--dry-run"],
        true,
        &mut projects,
    );
    assert_eq!(
        projects.admin().renamed,
        [("old".to_string(), "new".to_string(), false)]
    );
    assert_eq!(document(&dry)["outcome"], "would-rename");
    projects.admin().rename_answer.replace(Ok(Renamed::Nothing));
    let done = ran(
        &["doctor", "rename", "old", "new", "--yes"],
        true,
        &mut projects,
    );
    assert_eq!(document(&done)["outcome"], "nothing-to-rename");
}

#[test]
fn test_rename_text_says_what_it_did() {
    let mut projects = projects();
    let preview = ran(&["doctor", "rename", "old", "new"], false, &mut projects);
    assert_eq!(preview.code, 0);
    assert!(
        preview.out.contains("old") && preview.out.contains("new"),
        "{}",
        preview.out
    );
    assert!(preview.out.contains("--yes"), "{}", preview.out);
    projects.admin().rename_answer.replace(Ok(Renamed::Made));
    let made = ran(
        &["doctor", "rename", "old", "new", "--yes"],
        false,
        &mut projects,
    );
    assert!(made.out.starts_with("Renamed"), "{}", made.out);
}

#[test]
fn test_a_refused_rename_exits_48_and_a_failed_one_32() {
    let mut projects = projects();
    projects
        .admin()
        .rename_answer
        .replace(Err(RenameError::Refused(damage())));
    let refused = ran(
        &["doctor", "rename", "old", "new", "--yes"],
        false,
        &mut projects,
    );
    assert_eq!(refused.code, 48);
    assert!(refused.err.contains("from the catalog"), "{}", refused.err);
    projects
        .admin()
        .rename_answer
        .replace(Err(RenameError::Failed(damage())));
    let failed = ran(
        &["doctor", "rename", "old", "new", "--yes"],
        false,
        &mut projects,
    );
    assert_eq!(failed.code, 32);
}

#[test]
fn test_a_refused_command_exits_48_naming_the_program() {
    let ran = ran(&["doctor", "repoint", "tpyo"], false, &mut projects());
    assert_eq!(ran.code, 48);
    assert_eq!(ran.out, "");
    assert_eq!(
        ran.err,
        "taskloom: no project tpyo is registered or has a database: nothing to repoint to\n"
    );
}

#[test]
fn test_in_json_a_refused_command_is_the_error_of_an_envelope_with_no_value() {
    let ran = ran(&["doctor", "repoint", "tpyo"], true, &mut projects());
    assert_eq!(ran.code, 48);
    assert_eq!(ran.err, "", "everything is on stdout under json");
    let envelope = envelope(&ran);
    assert_eq!(envelope["value"], Value::Null);
    assert_eq!(envelope["type"], Value::Null);
    let error = &envelope["error"];
    assert_eq!(
        error["code"],
        project_application::ProjectError::UnknownProject { id: String::new() }.code()
    );
    assert_eq!(
        error["message"],
        "no project tpyo is registered or has a database: nothing to repoint to"
    );
    assert_eq!(error["ext"]["args"]["id"], "tpyo");
    assert_eq!(error["severity_text"], "ERROR");
}

#[test]
fn test_orphans_are_listed_and_removed_by_name() {
    let mut projects = projects();
    let listed = ran(&["doctor", "orphans"], true, &mut projects);
    assert_eq!(
        document(&listed),
        json!([
            {"project_id": "stray", "database": database("stray")},
            {"project_id": "t", "database": database("t")},
        ])
    );
    let text = ran(&["doctor", "orphans"], false, &mut projects);
    assert_eq!(
        text.out,
        format!("stray\t{}\nt\t{}\n", database("stray"), database("t"))
    );
    let removed = ran(
        &["doctor", "orphans", "remove", "stray", "--yes"],
        true,
        &mut projects,
    );
    assert_eq!(
        note_codes(&removed),
        Vec::<String>::new(),
        "made, not previewed"
    );
    assert_eq!(document(&removed)["changes"][0]["kind"], "remove-database");
    assert_eq!(
        projects_applied(&projects),
        [vec![Change::RemoveDatabase {
            id: "stray".to_string()
        }]]
    );
}

fn projects_applied(projects: &Projects<Fake, FakeCheck>) -> Vec<Vec<Change>> {
    projects.admin().applied.clone()
}

#[test]
fn test_show_reports_the_pinned_project() {
    let mut projects = projects();
    let settings = Settings {
        format: Format::Json,
        project: Some("pinned-id".to_string()),
        prog: "p",
    };
    let code = run(
        parse(&["project", "show"]),
        &settings,
        &catalog(),
        &mut projects,
        &mut Vec::new(),
        &mut Vec::new(),
    );
    assert_eq!(code.code(false), 0);
    assert_eq!(projects.admin().pinned, [Some("pinned-id".to_string())]);
}

/// Output that cannot be written.
struct Broken;

impl Write for Broken {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "broken pipe"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn test_output_that_cannot_be_written_exits_32() {
    for json in [true, false] {
        for args in [
            &["project", "show"][..],
            &["doctor", "heal"],
            &["doctor", "orphans"],
        ] {
            let mut err = Vec::new();
            let settings = Settings {
                format: format(json),
                project: None,
                prog: "p",
            };
            let code = run(
                parse(args),
                &settings,
                &catalog(),
                &mut projects(),
                &mut Broken,
                &mut err,
            );
            assert_eq!(
                code.code(false),
                32,
                "an answer that cannot be written is a failure"
            );
            let err = String::from_utf8(err).unwrap();
            if json {
                // The envelope would go where the answer could not.
                assert_eq!(err, "");
            } else {
                assert_eq!(err, "p: cannot write the output: broken pipe\n");
            }
        }
    }
}

// Only `show` takes --project: heal, repoint and orphans act on this
// directory's project, so a pin given them is refused, naming it, before
// anything is surveyed or changed, rather than silently ignored.
#[test]
fn test_project_is_refused_by_every_command_but_show() {
    let cases: [(&[&str], &str); 7] = [
        (&["doctor", "unbind", "t", "--yes"], "unbind"),
        (&["doctor", "rename", "t", "u", "--yes"], "rename"),
        (&["doctor", "heal"], "heal"),
        (&["doctor", "heal", "--yes"], "heal"),
        (&["doctor", "repoint", "t", "--yes"], "repoint"),
        (&["doctor", "orphans"], "orphans"),
        (
            &["doctor", "orphans", "remove", "stray", "--yes"],
            "orphans",
        ),
    ];
    for (args, command) in cases {
        for json in [false, true] {
            let mut projects = projects();
            let settings = Settings {
                format: format(json),
                project: Some("pinned-id".to_string()),
                prog: "taskloom",
            };
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let code = run(
                parse(args),
                &settings,
                &catalog(),
                &mut projects,
                &mut out,
                &mut err,
            );
            let (out, err) = (
                String::from_utf8(out).unwrap(),
                String::from_utf8(err).unwrap(),
            );
            assert_eq!(code.code(false), 48, "{args:?}");
            let expected = format!(
                "--project is not taken by manage doctor {command}, which acts on this directory's project: only manage project show takes it"
            );
            if json {
                assert_eq!(err, "", "{args:?}");
                let envelope: Value = serde_json::from_str(&out).expect("one JSON document");
                assert_eq!(envelope["value"], Value::Null);
                assert_eq!(envelope["error"]["code"], code!("project-not-taken"));
                assert_eq!(envelope["error"]["ext"]["args"]["command"], command);
                assert_eq!(envelope["error"]["message"], expected);
            } else {
                assert!(out.is_empty(), "{args:?}");
                assert_eq!(err, format!("taskloom: {expected}\n"));
            }
            assert!(projects.admin().pinned.is_empty(), "nothing surveyed");
            assert!(projects_applied(&projects).is_empty(), "nothing changed");
        }
    }
}

/// The status `args` end with, under `--detailed-exitcode` or not.
fn status(args: &[&str], detailed: bool, projects: &mut Projects<Fake, FakeCheck>) -> u8 {
    let settings = Settings {
        format: Format::Json,
        project: None,
        prog: "taskloom",
    };
    run(
        parse(args),
        &settings,
        &catalog(),
        projects,
        &mut Vec::new(),
        &mut Vec::new(),
    )
    .code(detailed)
}

#[test]
fn test_a_preview_that_would_change_is_would_change_and_a_change_made_is_ok() {
    for args in [
        &["doctor", "heal"][..],
        &["doctor", "repoint", "t"],
        &["doctor", "orphans", "remove", "stray"],
    ] {
        let status_of = |flags: &[&str], detailed| {
            let mut line = args.to_vec();
            line.extend_from_slice(flags);
            status(&line, detailed, &mut projects())
        };
        assert_eq!(status_of(&[], true), 17, "{args:?} previewed");
        assert_eq!(status_of(&[], false), 0, "{args:?} previewed, no flag");
        assert_eq!(status_of(&["--yes", "--dry-run"], true), 17, "{args:?}");
        assert_eq!(status_of(&["--yes"], true), 16, "{args:?} made");
        assert_eq!(status_of(&["--yes"], false), 0, "{args:?} made, no flag");
    }
}

#[test]
fn test_a_preview_with_nothing_to_change_is_ok() {
    let sound = || {
        let admin = Fake {
            survey: Survey {
                work_root: "/w".to_string(),
                root: "/w".to_string(),
                resolved: Some(("m".to_string(), IdSource::Marker)),
                marker: Some("m".to_string()),
                legacy_marker: None,
                registry: vec![entry("m", "/w", true)],
                databases: vec!["m".to_string()],
                projects: PathBuf::from(PROJECTS),
            },
            pinned: Vec::new(),
            applied: Vec::new(),
            renamed: Vec::new(),
            rename_answer: std::cell::RefCell::new(Ok(Renamed::Planned)),
        };
        Projects::new(
            admin,
            FakeCheck {
                found: Checked::Intact,
            },
        )
    };
    assert_eq!(status(&["doctor", "heal"], true, &mut sound()), 16);
    assert_eq!(status(&["doctor", "heal"], false, &mut sound()), 0);
}
