//! Acceptance: `taskloom manage migrate home` moves a project's list from
//! the older directory (`~/.ctxloom`) into taskloom's own (`~/.taskloom`),
//! and nothing else does: no other command moves a list by itself, and a
//! taskloom that still looks in the older directory meets an error, never
//! an empty list.

use serde_json::Value;

use super::{disk, Env, Ran};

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

#[test]
fn test_nothing_moves_a_list_by_itself() {
    let env = Env::new("migrate-never-harp");
    let id = older_project(&env, "Ship it");

    let listed = env.run(&["tasks", "list", "--format", "json"]);

    assert!(listed.ok, "{}", listed.said());
    assert_eq!(listed.json(), serde_json::json!([]), "no list there yet");
    assert!(
        disk::is_file(
            env.home
                .path()
                .join(".ctxloom/projects")
                .join(&id)
                .join("state.db")
        ),
        "the older list is where it was"
    );
    assert!(
        !disk::exists(env.home.path().join(".taskloom/projects").join(&id)),
        "and nothing was moved or made"
    );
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
