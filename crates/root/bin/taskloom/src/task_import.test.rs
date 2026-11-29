//! Acceptance (red until `taskloom tasks import` is built; the spec is
//! `docs/plans/task-import.md`): one project's tasks merged into another's
//! through the real binary over SQLite, in a temporary home. The target is
//! `env.project`'s project; the source is a second work root's. A report
//! changes nothing, `--yes` applies, and each answer is one JSON document.

use std::path::PathBuf;

use serde_json::{json, Value};

use super::{disk, one_document, Env, Ran, Temp};

/// Two projects in one home: the target is `env.project`'s, the source the
/// project of a second work root.
struct Pair {
    env: Env,
    source_root: Temp,
}

impl Pair {
    fn new(session: &'static str) -> Pair {
        Pair {
            env: Env::new(session),
            source_root: Temp::new(),
        }
    }

    /// `taskloom args` in the source project's work root, filed from
    /// session `session`.
    fn in_source(&self, session: &str, args: &[&str]) -> Ran {
        self.env.run_in(
            self.source_root.path(),
            args,
            &[("CTXLOOM_SESSION", &format!("projects/p/sessions/{session}"))],
        )
    }

    fn source_ok(&self, session: &str, args: &[&str]) -> Value {
        let mut args = args.to_vec();
        args.extend(["--format", "json"]);
        let ran = self.in_source(session, &args);
        assert!(ran.ok, "{args:?}: {}", ran.stderr);
        ran.json()
    }

    fn target_ok(&self, args: &[&str]) -> Value {
        let mut args = args.to_vec();
        args.extend(["--format", "json"]);
        let ran = self.env.run(&args);
        assert!(ran.ok, "{args:?}: {}", ran.stderr);
        ran.json()
    }

    /// Permit every tag in both projects, so a test writes whatever tags it
    /// names.
    fn permit_every_tag(&self) {
        self.env.permit_every_tag();
        let declared = self.in_source(
            "setup-harp",
            &[
                "manage",
                "schema",
                "declare",
                "--add",
                r#"tagma.permit:"*:*""#,
                "--yes",
                "--format",
                "json",
            ],
        );
        assert!(declared.ok, "{}", declared.stderr);
    }

    fn source_id(&self) -> String {
        let shown = self.source_ok("setup-harp", &["manage", "project", "show"]);
        shown["project_id"].as_str().unwrap().to_string()
    }

    /// The source's store file, which a path source names.
    fn source_store(&self) -> PathBuf {
        self.env
            .home
            .path()
            .join(".ctxloom/projects")
            .join(self.source_id())
            .join("state.db")
    }

    fn add_source(&self, session: &str, args: &[&str]) -> String {
        let mut all = vec!["tasks", "add"];
        all.extend(args);
        self.source_ok(session, &all)["harp_id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    /// `tasks import <source> [extra...] --format json` in the target.
    fn import(&self, source: &str, extra: &[&str]) -> Ran {
        let mut args = vec!["tasks", "import", source];
        args.extend(extra);
        args.extend(["--format", "json"]);
        self.env.run(&args)
    }

    /// The target's tasks, every status, by harp.
    fn target_tasks(&self) -> Vec<Value> {
        let listed = self.target_ok(&["tasks", "list", "--all"]);
        listed.as_array().unwrap().clone()
    }

    fn source_tasks(&self) -> Vec<Value> {
        let listed = self.source_ok("setup-harp", &["tasks", "list", "--all"]);
        listed.as_array().unwrap().clone()
    }
}

/// A task as the listing shows it, less what depends on the project's
/// schema (the derived priority).
fn shown(task: &Value) -> Value {
    let mut task = task.clone();
    task.as_object_mut().unwrap().remove("derived_priority");
    task
}

fn find<'t>(tasks: &'t [Value], harp: &str) -> &'t Value {
    tasks
        .iter()
        .find(|t| t["harp_id"] == harp)
        .unwrap_or_else(|| panic!("{harp} is not in {tasks:?}"))
}

fn outcomes(document: &Value) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = document["tasks"]
        .as_array()
        .expect("a `tasks` list")
        .iter()
        .map(|t| {
            (
                t["harp_id"].as_str().unwrap().to_string(),
                t["outcome"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    rows.sort();
    rows
}

#[test]
fn test_an_import_reports_then_with_yes_adds_each_task_whole_and_the_source_is_untouched() {
    let pair = Pair::new("target-session");
    pair.permit_every_tag();
    let own = pair.env.seed("Already here")["harp_id"]
        .as_str()
        .unwrap()
        .to_string();
    let plain = pair.add_source("filing-session", &["Write the spec"]);
    let waiting = pair.add_source(
        "other-session",
        &[
            "Wait for review",
            "--status",
            "Deferred",
            "--trigger",
            "when the spec is reviewed",
        ],
    );
    let finished = pair.add_source("filing-session", &["Ship it", "--tag", "area:cli"]);
    pair.source_ok(
        "later-session",
        &["tasks", "set", &finished, "--text", "Ship it, edited"],
    );
    pair.source_ok(
        "later-session",
        &["tasks", "set", &finished, "--status", "Done"],
    );
    let source_before = pair.source_tasks();
    let source = pair.source_id();

    // A report changes nothing.
    let report = pair.import(&source, &[]);
    assert!(report.ok, "{}", report.stderr);
    let document = one_document(&report.stdout);
    assert_eq!(document["applied"], false);
    assert_eq!(document["source"]["project_id"], source.as_str());
    assert_eq!(document["tasks_added"], 3);
    assert_eq!(outcomes(&document), {
        let mut rows = vec![
            (plain.clone(), "added".to_string()),
            (waiting.clone(), "added".to_string()),
            (finished.clone(), "added".to_string()),
        ];
        rows.sort();
        rows
    });
    assert!(
        report
            .stderr
            .contains(&format!("taskloom tasks import {source} --yes")),
        "the report names the command that applies it: {}",
        report.stderr
    );
    assert_eq!(pair.target_tasks().len(), 1, "a report adds nothing");

    // --dry-run wins over --yes, as prune's does.
    let dry = pair.import(&source, &["--yes", "--dry-run"]);
    assert!(dry.ok, "{}", dry.stderr);
    assert_eq!(one_document(&dry.stdout)["applied"], false);
    assert_eq!(pair.target_tasks().len(), 1);

    // --yes applies: every task whole, harp ids, text, status, trigger,
    // tags, origin session and the instants preserved.
    let applied = pair.import(&source, &["--yes"]);
    assert!(applied.ok, "{}", applied.stderr);
    let document = one_document(&applied.stdout);
    assert_eq!(document["applied"], true);
    assert_eq!(document["tasks_added"], 3);
    let target = pair.target_tasks();
    assert_eq!(target.len(), 4, "the target's own task, and the three");
    assert!(target.iter().any(|t| t["harp_id"] == own.as_str()));
    for harp in [&plain, &waiting, &finished] {
        assert_eq!(
            shown(find(&target, harp)),
            shown(find(&source_before, harp)),
            "{harp} is the task it was, created_at and deferred_since included"
        );
    }
    assert_eq!(find(&target, &plain)["origin_session"], "filing-session");
    assert_eq!(find(&target, &waiting)["origin_session"], "other-session");
    assert_eq!(find(&target, &finished)["status"], "Done");
    assert_eq!(find(&target, &finished)["text"], "Ship it, edited");

    // The source is read, never written.
    assert_eq!(
        pair.source_tasks().iter().map(shown).collect::<Vec<_>>(),
        source_before.iter().map(shown).collect::<Vec<_>>()
    );
}

#[test]
fn test_a_report_is_17_under_detailed_exitcode_when_it_would_change_and_16_when_it_would_not() {
    let pair = Pair::new("exit-session");
    pair.env.seed("Here already");
    pair.add_source("filing-session", &["There"]);
    let source = pair.source_id();

    let would = pair.env.run(&[
        "tasks",
        "import",
        &source,
        "--detailed-exitcode",
        "--format",
        "json",
    ]);
    assert_eq!(would.code, 17, "{}", would.stderr);

    assert!(pair.import(&source, &["--yes"]).ok);
    let nothing = pair.env.run(&[
        "tasks",
        "import",
        &source,
        "--detailed-exitcode",
        "--format",
        "json",
    ]);
    assert_eq!(nothing.code, 16, "{}", nothing.stderr);
    assert_eq!(one_document(&nothing.stdout)["tasks_added"], 0);
}

#[test]
fn test_a_second_import_adds_nothing_and_a_third_brings_only_what_the_source_did_since() {
    let pair = Pair::new("again-session");
    pair.env.seed("Here already");
    let first = pair.add_source("filing-session", &["First"]);
    let source = pair.source_id();
    assert!(pair.import(&source, &["--yes"]).ok);

    let again = pair.import(&source, &["--yes"]);
    assert!(again.ok, "{}", again.stderr);
    let document = one_document(&again.stdout);
    assert_eq!(document["tasks_added"], 0);
    assert_eq!(document["tasks_extended"], 0);
    assert_eq!(document["tasks_already"], 1);
    assert_eq!(
        outcomes(&document),
        [(first.clone(), "already".to_string())]
    );

    // The source moves on: a status change, and a new task.
    pair.source_ok(
        "filing-session",
        &["tasks", "set", &first, "--status", "Done"],
    );
    let second = pair.add_source("filing-session", &["Second"]);
    let more = pair.import(&source, &["--yes"]);
    assert!(more.ok, "{}", more.stderr);
    let document = one_document(&more.stdout);
    assert_eq!(document["tasks_added"], 1);
    assert_eq!(document["tasks_extended"], 1);
    assert_eq!(outcomes(&document), {
        let mut rows = vec![
            (first.clone(), "extended".to_string()),
            (second.clone(), "added".to_string()),
        ];
        rows.sort();
        rows
    });
    let target = pair.target_tasks();
    assert_eq!(find(&target, &first)["status"], "Done");
    assert_eq!(find(&target, &second)["text"], "Second");
}

#[test]
fn test_a_task_the_target_has_since_moved_on_is_ahead_and_left_as_it_is() {
    let pair = Pair::new("ahead-session");
    let harp = pair.add_source("filing-session", &["Shared"]);
    let source = pair.source_id();
    assert!(pair.import(&source, &["--yes"]).ok);
    pair.target_ok(&["tasks", "set", &harp, "--status", "In Progress"]);

    let ran = pair.import(&source, &["--yes"]);
    assert!(ran.ok, "{}", ran.stderr);
    let document = one_document(&ran.stdout);
    assert_eq!(outcomes(&document), [(harp.clone(), "ahead".to_string())]);
    assert_eq!(find(&pair.target_tasks(), &harp)["status"], "In Progress");
}

#[test]
fn test_a_task_both_sides_changed_is_a_conflict_left_alone_while_the_rest_is_imported() {
    let pair = Pair::new("conflict-session");
    let shared = pair.add_source("filing-session", &["Shared"]);
    let source = pair.source_id();
    assert!(pair.import(&source, &["--yes"]).ok);
    // Each side changes the shared task after the import.
    pair.source_ok(
        "filing-session",
        &["tasks", "set", &shared, "--status", "Done"],
    );
    pair.target_ok(&["tasks", "set", &shared, "--text", "Shared, edited here"]);
    let fresh = pair.add_source("filing-session", &["Fresh"]);

    let ran = pair.import(&source, &["--yes"]);
    assert_eq!(ran.code, 48, "a conflict is a decline: {}", ran.stderr);
    let document = one_document(&ran.stdout);
    assert_eq!(document["applied"], true, "what could be merged was");
    assert_eq!(outcomes(&document), {
        let mut rows = vec![
            (shared.clone(), "conflict".to_string()),
            (fresh.clone(), "added".to_string()),
        ];
        rows.sort();
        rows
    });
    let conflict = document["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["harp_id"] == shared.as_str())
        .unwrap();
    assert_eq!(conflict["differs"], json!(["status", "text"]));
    // The project written to is said first, then the refusal's envelope.
    let envelope = &ran.stderr[ran.stderr.find('{').expect("an envelope")..];
    assert_eq!(
        one_document(envelope)["code"],
        super::codes::task_import_conflicts()
    );
    let target = pair.target_tasks();
    assert_eq!(find(&target, &shared)["text"], "Shared, edited here");
    assert_eq!(find(&target, &shared)["status"], "To Do");
    assert_eq!(find(&target, &fresh)["text"], "Fresh");
}

#[test]
fn test_a_path_to_a_projects_database_is_a_source_as_its_id_is() {
    let pair = Pair::new("path-session");
    let harp = pair.add_source("filing-session", &["Named by its file"]);
    let store = pair.source_store();

    let ran = pair.import(store.to_str().unwrap(), &["--yes"]);
    assert!(ran.ok, "{}", ran.stderr);
    let document = one_document(&ran.stdout);
    assert_eq!(document["source"]["project_id"], pair.source_id().as_str());
    assert_eq!(outcomes(&document), [(harp.clone(), "added".to_string())]);
    assert_eq!(
        find(&pair.target_tasks(), &harp)["text"],
        "Named by its file"
    );
}

#[test]
fn test_an_import_where_the_target_has_no_project_yet_mints_it_as_an_add_does() {
    let pair = Pair::new("mint-session");
    let harp = pair.add_source("filing-session", &["Moves in"]);
    let source = pair.source_id();

    let ran = pair.import(&source, &["--yes"]);
    assert!(ran.ok, "{}", ran.stderr);
    assert_eq!(pair.target_tasks().len(), 1);
    assert_eq!(pair.target_tasks()[0]["harp_id"], harp.as_str());
    assert_ne!(
        pair.target_ok(&["manage", "project", "show"])["project_id"],
        source.as_str()
    );
}

#[test]
fn test_an_import_refuses_the_projects_own_log_and_a_source_nobody_has() {
    let pair = Pair::new("refuse-session");
    let own = pair.env.seed("Mine");
    assert!(own["harp_id"].is_string());
    let me = pair.target_ok(&["manage", "project", "show"])["project_id"]
        .as_str()
        .unwrap()
        .to_string();

    let same = pair.import(&me, &["--yes"]);
    assert_eq!(same.code, 48, "{}", same.stderr);
    assert_eq!(same.stdout, "");
    assert_eq!(
        one_document(&same.stderr),
        json!({
            "code": super::codes::task_import_same_project(),
            "args": {"project": me},
            "message": format!("{me} is this project: there is nothing to import from it"),
        })
    );

    let unknown = pair.import("no-such-project", &["--yes"]);
    assert_eq!(unknown.code, 48, "{}", unknown.stderr);
    assert_eq!(unknown.stdout, "");
    let envelope = one_document(&unknown.stderr);
    assert_eq!(envelope["code"], super::codes::task_import_no_source());
    assert_eq!(envelope["args"], json!({"source": "no-such-project"}));
    assert_eq!(pair.target_tasks().len(), 1, "a refusal writes nothing");
}

/// A Go log of `project` in the home: one task added then removed, one
/// kept, each in its own words; made a project's store by `manage migrate
/// tasks`.
fn migrated_project_with_a_removed_task(pair: &Pair, project: &str) {
    let tasks = pair.env.home.path().join(".ctxloom/tasks");
    disk::create_dir_all(&tasks).unwrap();
    let log = [
        r#"{"op":"add","task":"gone-fast-otter","text":"Removed in the source","session":"s1","ts":"2026-03-01T10:01:00Z"}"#,
        r#"{"op":"add","task":"kept-calm-heron","text":"Kept in the source","session":"s1","ts":"2026-03-01T10:02:00Z"}"#,
        r#"{"op":"remove","task":"gone-fast-otter","ts":"2026-03-01T10:03:00Z"}"#,
    ]
    .join("\n");
    disk::write(tasks.join(format!("{project}.jsonl")), format!("{log}\n")).unwrap();
    let ran = pair
        .env
        .run_outside(&["manage", "migrate", "tasks", "--format", "json"]);
    assert!(ran.ok, "{}", ran.stderr);
}

#[test]
fn test_a_task_removed_in_the_source_is_reported_removed_and_never_brought_over() {
    let pair = Pair::new("removed-session");
    pair.env.seed("Mine");
    migrated_project_with_a_removed_task(&pair, "quiet-ember-heron");

    let ran = pair.import("quiet-ember-heron", &["--yes"]);
    assert!(ran.ok, "{}", ran.stderr);
    let document = one_document(&ran.stdout);
    assert_eq!(
        outcomes(&document),
        [
            ("gone-fast-otter".to_string(), "removed".to_string()),
            ("kept-calm-heron".to_string(), "added".to_string()),
        ]
    );
    let target = pair.target_tasks();
    let harps: Vec<&str> = target
        .iter()
        .map(|t| t["harp_id"].as_str().unwrap())
        .collect();
    assert!(harps.contains(&"kept-calm-heron"), "{harps:?}");
    assert!(!harps.contains(&"gone-fast-otter"), "{harps:?}");
}

#[test]
fn test_a_forked_copy_of_the_target_is_recognised_by_its_events_and_extends_it() {
    let pair = Pair::new("fork-session");
    let shared = pair.env.seed("Shared before the fork")["harp_id"]
        .as_str()
        .unwrap()
        .to_string();
    let me = pair.target_ok(&["manage", "project", "show"])["project_id"]
        .as_str()
        .unwrap()
        .to_string();
    // The copy: the same database under another id, as a copied directory
    // forks its own.
    let projects = pair.env.home.path().join(".ctxloom/projects");
    let fork = "forked-copy-heron";
    disk::create_dir_all(projects.join(fork)).unwrap();
    disk::copy(
        projects.join(&me).join("state.db"),
        projects.join(fork).join("state.db"),
    )
    .unwrap();

    // Its tasks are the target's own: nothing to bring.
    let first = pair.import(fork, &["--yes"]);
    assert!(first.ok, "{}", first.stderr);
    let document = one_document(&first.stdout);
    assert_eq!(
        outcomes(&document),
        [(shared.clone(), "already".to_string())]
    );
    assert_eq!(document["events_applied"], 0);

    // The copy moves on; the target takes it up.
    let moved = pair.env.run(&[
        "--project",
        fork,
        "tasks",
        "set",
        &shared,
        "--status",
        "Done",
        "--format",
        "json",
    ]);
    assert!(moved.ok, "{}", moved.stderr);
    let next = pair.import(fork, &["--yes"]);
    assert!(next.ok, "{}", next.stderr);
    assert_eq!(
        outcomes(&one_document(&next.stdout)),
        [(shared.clone(), "extended".to_string())]
    );
    assert_eq!(find(&pair.target_tasks(), &shared)["status"], "Done");
}
