//! Acceptance: `taskloom manage migrate home` moves a project's list from
//! the older directory (`~/.ctxloom`) into taskloom's own (`~/.taskloom`),
//! and nothing else does: no other command moves a list by itself, and a
//! taskloom that still looks in the older directory meets an error, never
//! an empty list.

use serde_json::Value;

use super::{disk, Env, Isolated, Ran};

/// `TASKLOOM_HOME` at the older directory, as an older taskloom's
/// environment names it.
fn older(env: &Env) -> (String, Vec<(&'static str, String)>) {
    let place = env.home.path().join(".ctxloom");
    let text = place.to_str().unwrap().to_string();
    (text.clone(), vec![("TASKLOOM_HOME", text)])
}

fn run_old(env: &Env, args: &[&str]) -> Ran {
    let (_, vars) = older(env);
    let vars: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (*k, v.as_str())).collect();
    env.run_with(args, &vars)
}

/// A project whose one task, `text`, was written under the older directory;
/// the project's id.
fn older_project(env: &Env, text: &str) -> String {
    let added = run_old(env, &["tasks", "add", text, "--format", "json"]);
    assert!(added.ok, "{}", added.said());
    super::seeded_project(env)
}

fn texts(env: &Env) -> Vec<String> {
    env.list()
        .iter()
        .map(|task| task["text"].as_str().unwrap().to_string())
        .collect()
}

fn outcomes(value: &Value) -> Vec<(String, String)> {
    value["projects"]
        .as_array()
        .expect("projects")
        .iter()
        .map(|p| {
            (
                p["id"].as_str().unwrap().to_string(),
                p["outcome"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

#[test]
fn test_the_move_takes_a_list_from_the_older_directory_to_taskloom_s_own() {
    let env = Env::new("migrate-home-harp");
    let id = older_project(&env, "Ship it");

    let moved = env.run(&["manage", "migrate", "home"]);

    assert!(moved.ok, "{}", moved.said());
    assert_eq!(outcomes(&moved.json()), [(id.clone(), "moved".to_string())]);
    assert_eq!(texts(&env), ["Ship it"], "the list is where taskloom looks");
    let old = env
        .home
        .path()
        .join(".ctxloom/projects")
        .join(&id)
        .join("state.db");
    assert!(disk::is_dir(&old), "a directory at the old path");
    assert!(
        disk::read_to_string(old.join("README.txt"))
            .unwrap()
            .contains(".taskloom"),
        "naming the new place"
    );
}

#[test]
fn test_a_preview_changes_nothing_and_says_what_it_would_do() {
    let env = Env::new("migrate-preview-harp");
    let id = older_project(&env, "Ship it");

    let preview = env.run(&[
        "--detailed-exitcode",
        "manage",
        "migrate",
        "home",
        "--dry-run",
    ]);

    assert_eq!(preview.code, 17, "would change: {}", preview.said());
    assert!(preview.previewed(), "{}", preview.stdout);
    assert_eq!(
        outcomes(&preview.json()),
        [(id.clone(), "would-move".to_string())]
    );
    assert!(
        !disk::exists(env.home.path().join(".taskloom")),
        "nothing made"
    );
    assert!(disk::is_file(
        env.home
            .path()
            .join(".ctxloom/projects")
            .join(&id)
            .join("state.db")
    ));
}

/// The unmoved state: a list in the older directory, taskloom of today
/// (no `TASKLOOM_HOME`) looking in its own.
fn unmoved(env: &Env, text: &str) -> String {
    older_project(env, text)
}

fn assert_nothing_started(env: &Env, id: &str) {
    assert!(
        disk::is_file(
            env.home
                .path()
                .join(".ctxloom/projects")
                .join(id)
                .join("state.db")
        ),
        "the older list is where it was"
    );
    assert!(
        !disk::exists(env.home.path().join(".taskloom")),
        "nothing was moved or made"
    );
}

#[test]
fn test_nothing_moves_a_list_by_itself_and_nothing_starts_an_empty_one_in_its_place() {
    let env = Env::new("migrate-never-harp");
    let id = unmoved(&env, "Ship it");

    for args in [
        &["tasks", "list"][..],
        &["tasks", "add", "Into an empty list"],
        &["tasks", "list", "--project", &id],
    ] {
        let ran = env.run(args);
        assert!(!ran.ok, "{args:?}: {}", ran.stdout);
        let said = ran.said();
        assert!(said.contains("manage migrate home"), "{args:?}: {said}");
        assert!(
            said.contains(".ctxloom") && said.contains(".taskloom"),
            "{args:?}: {said}"
        );
        assert_nothing_started(&env, &id);
    }
    let code = env.run(&["tasks", "list"]).error()["code"].clone();
    assert!(
        code.as_str().unwrap().starts_with("project-registry-"),
        "a code of its own: {code}"
    );
}

#[test]
fn test_a_project_never_given_a_new_id_while_the_registry_is_unmoved() {
    let env = Env::new("migrate-no-newid-harp");
    unmoved(&env, "Ship it");
    // A second tree with no marker: it would be given a new id.
    let other = super::Temp::new();
    let ran = env.run_in(other.path(), &["tasks", "add", "Elsewhere"], &[]);
    assert!(!ran.ok, "{}", ran.stdout);
    assert!(
        !disk::exists(other.path().join(".ctxloom/project")),
        "no id minted"
    );
    assert!(!disk::exists(env.home.path().join(".taskloom")));
}

#[test]
fn test_the_move_help_loadout_and_version_work_without_the_move() {
    let env = Env::new("migrate-unmoved-works-harp");
    let id = unmoved(&env, "Ship it");
    for args in [
        &["--version"][..],
        &["version"],
        &["loadout", "--format", "yaml"],
        &["manage", "migrate", "home", "--help"],
        &["tasks", "--help"],
    ] {
        let ran = env.run(args);
        assert!(ran.ok, "{args:?}: {} {}", ran.stdout, ran.stderr);
    }
    let preview = env.run(&["manage", "migrate", "home", "--dry-run"]);
    assert!(preview.ok, "{}", preview.said());
    assert_nothing_started(&env, &id);
}

#[test]
fn test_the_stamp_plan_hook_still_always_exits_zero_while_unmoved() {
    let env = Env::new("migrate-hook-harp");
    unmoved(&env, "Ship it");
    let payload = r#"{"tool_input":{"file_path":"/nowhere/x.plan.md"}}"#;
    let mut command = std::process::Command::new(super::binary());
    command
        .args(["manage", "hook", "stamp-plan"])
        .isolated(env.home.path())
        .working_in(env.project.path())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = command.spawn().unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), payload.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn test_with_taskloom_home_still_at_the_older_directory_the_move_refuses_and_names_it() {
    let env = Env::new("migrate-same-harp");
    older_project(&env, "Ship it");
    let (place, _) = older(&env);

    let refused = run_old(&env, &["manage", "migrate", "home"]);

    assert_eq!(refused.code, 48, "declined: {}", refused.said());
    assert!(refused.said().contains(&place), "{}", refused.said());
    assert!(
        refused.said().contains("TASKLOOM_HOME"),
        "{}",
        refused.said()
    );
}

#[test]
fn test_an_option_names_the_older_directory_when_it_is_another() {
    let env = Env::new("migrate-from-harp");
    let id = older_project(&env, "Ship it");
    let elsewhere = env.home.path().join("elsewhere");
    disk::rename(env.home.path().join(".ctxloom"), &elsewhere).unwrap();

    let nothing = env.run(&["manage", "migrate", "home"]);
    assert!(nothing.ok, "{}", nothing.said());
    assert_eq!(outcomes(&nothing.json()), []);

    let moved = env.run(&[
        "manage",
        "migrate",
        "home",
        "--from",
        elsewhere.to_str().unwrap(),
    ]);
    assert!(moved.ok, "{}", moved.said());
    assert_eq!(outcomes(&moved.json()), [(id, "moved".to_string())]);
    assert_eq!(texts(&env), ["Ship it"]);
}

#[test]
fn test_a_taskloom_that_still_looks_in_the_older_directory_fails_and_starts_no_list() {
    let env = Env::new("migrate-older-harp");
    let id = older_project(&env, "Ship it");
    let moved = env.run(&["manage", "migrate", "home"]);
    assert!(moved.ok, "{}", moved.said());
    let old = env.home.path().join(".ctxloom/projects").join(&id);
    let before = disk::read_dir(&old).unwrap();

    for args in [
        &["tasks", "list"][..],
        &["tasks", "add", "An empty list's first"],
    ] {
        let ran = run_old(&env, args);
        assert!(!ran.ok, "{args:?}: {}", ran.stdout);
        assert_eq!(
            ran.error()["ext"]["args"]["cause"]["code"],
            "task-store-sqlite-moved",
            "{args:?}: {}",
            ran.stdout
        );
    }

    assert!(
        disk::is_dir(old.join("state.db")),
        "still the note's directory"
    );
    assert_eq!(
        disk::read_dir(&old).unwrap(),
        before,
        "no file made beside it"
    );
    assert_eq!(texts(&env), ["Ship it"], "the list is whole");
}

#[test]
fn test_the_text_form_says_a_line_for_each_project() {
    let env = Env::new("migrate-text-harp");
    let id = older_project(&env, "Ship it");
    let moved = env.run(&["manage", "migrate", "home", "--format", "text"]);
    assert!(moved.ok, "{}", moved.stderr);
    assert!(
        moved.stdout.contains(&format!("moved {id}")),
        "{}",
        moved.stdout
    );
}

#[test]
fn test_a_source_named_that_is_not_there_is_declined_and_the_default_not_there_is_nothing_to_move()
{
    let env = Env::new("migrate-nosource-harp");
    let default = env.run(&["manage", "migrate", "home"]);
    assert!(default.ok, "{}", default.said());
    assert_eq!(outcomes(&default.json()), []);
    let named = env.run(&["manage", "migrate", "home", "--from", "/no/such/place"]);
    assert_eq!(named.code, 48, "{}", named.said());
    assert!(named.said().contains("/no/such/place"), "{}", named.said());
}

#[test]
fn test_every_obstacle_is_in_the_answer_together_nothing_is_changed_and_the_exit_is_declined() {
    let env = Env::new("migrate-obstacles-harp");
    older_project(&env, "Ship it");
    // Two obstacles at once: a name that is no name holding a list, and a
    // link where a project directory is.
    let projects = env.home.path().join(".ctxloom/projects");
    disk::create_dir_all(projects.join("not a name")).unwrap();
    disk::write(projects.join("not a name/state.db"), b"x").unwrap();
    let before = disk::read_dir(&projects).unwrap();

    let ran = env.run(&["manage", "migrate", "home"]);

    assert_eq!(ran.code, 48, "{}", ran.said());
    let value = ran.json();
    let codes: Vec<&str> = value["obstacles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, ["tasks-lib-migrate-bad-name"]);
    assert_eq!(outcomes(&value)[0].1, "waiting");
    assert!(
        !disk::exists(env.home.path().join(".taskloom")),
        "nothing changed"
    );
    assert_eq!(disk::read_dir(&projects).unwrap(), before);
}

#[test]
fn test_the_answer_says_what_a_move_cannot_promise() {
    let env = Env::new("migrate-caveats-harp");
    older_project(&env, "Ship it");
    let ran = env.run(&["manage", "migrate", "home", "--format", "text"]);
    assert!(ran.ok, "{}", ran.stderr);
    assert!(
        ran.stdout
            .contains("[checked: bytes, integrity and export]"),
        "{}",
        ran.stdout
    );
    assert!(
        ran.stdout.contains("ignores a list's lock"),
        "{}",
        ran.stdout
    );
    assert!(
        ran.stdout.contains("could not be compared") || ran.stdout.contains("cannot export"),
        "{}",
        ran.stdout
    );
}
