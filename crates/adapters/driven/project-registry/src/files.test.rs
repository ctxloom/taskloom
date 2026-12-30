//! A registry in a projects directory read, locked and merged into, on a
//! filesystem of the test's own.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use super::*;
use crate::tests::World;

fn entry(id: &str, path: &str, at: &str) -> Entry {
    Entry {
        project_id: id.to_string(),
        path: path.to_string(),
        created_at: at.to_string(),
        last_seen_at: at.to_string(),
    }
}

fn projects(world: &World, name: &str) -> PathBuf {
    let dir = world.home().join(name).join("projects");
    world.mkdir(&dir);
    dir
}

fn aliases(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

fn saved(world: &World, dir: &Path, entries: Vec<Entry>, pairs: &[(&str, &str)]) {
    let registry = Index {
        projects: entries,
        aliases: aliases(pairs),
        ..Index::default()
    };
    index::save(&*world.fs, &dir.join("index.yaml"), &registry).unwrap();
}

#[test]
fn test_a_projects_directory_with_no_registry_reads_empty_and_makes_nothing() {
    let world = World::new();
    let dir = projects(&world, ".older");
    let registry = read(&*world.fs, &dir).unwrap();
    assert_eq!(
        (registry.projects, registry.aliases),
        (vec![], aliases(&[]))
    );
    assert!(!world.exists(&dir.join("index.yaml")));
}

#[test]
fn test_a_registry_is_read_with_its_entries_in_order_and_its_aliases() {
    let world = World::new();
    let dir = projects(&world, ".older");
    saved(
        &world,
        &dir,
        vec![entry("b", "/x", "t1"), entry("a", "/y", "t2")],
        &[("old-b", "b")],
    );
    let registry = read(&*world.fs, &dir).unwrap();
    assert_eq!(
        registry.projects,
        [entry("b", "/x", "t1"), entry("a", "/y", "t2")]
    );
    assert_eq!(registry.aliases, aliases(&[("old-b", "b")]));
}

#[test]
fn test_reading_a_registry_of_an_older_version_writes_nothing() {
    let world = World::new();
    let dir = projects(&world, ".older");
    let text = "projects:\n- project_id: a\n  path: /x\n  created_at: t\n";
    world.write(&dir.join("index.yaml"), text);
    assert_eq!(read(&*world.fs, &dir).unwrap().projects.len(), 1);
    assert_eq!(world.read(&dir.join("index.yaml")), text);
    assert!(!world.exists(&dir.join("index.yaml.pre-0")));
}

#[test]
fn test_the_databases_are_the_project_directories_by_id() {
    let world = World::new();
    let dir = projects(&world, ".older");
    world.mkdir(&dir.join("zed-id"));
    world.mkdir(&dir.join("abc-id"));
    world.write(&dir.join("index.yaml"), "");
    assert_eq!(databases(&*world.fs, &dir).unwrap(), ["abc-id", "zed-id"]);
}

#[test]
fn test_merging_adds_what_is_not_held_keeps_the_times_and_counts_it() {
    let world = World::new();
    let dir = projects(&world, ".taskloom");
    let held = entry("a", "/x", "t1");
    saved(&world, &dir, vec![held.clone()], &[]);
    let incoming = [held.clone(), entry("a", "/z", "t3"), entry("b", "/y", "t2")];
    let merged = merge(&*world.fs, &dir, &incoming, &aliases(&[])).unwrap();
    assert_eq!((merged.entries, merged.aliases), (2, 0));
    let registry = read(&*world.fs, &dir).unwrap();
    assert_eq!(
        registry.projects,
        [held, entry("a", "/z", "t3"), entry("b", "/y", "t2")],
        "each as it was written, times kept"
    );
    let again = merge(&*world.fs, &dir, &incoming, &aliases(&[])).unwrap();
    assert_eq!(
        (again.entries, again.aliases),
        (0, 0),
        "a second time adds none"
    );
}

#[test]
fn test_merging_into_no_registry_makes_one_and_merging_nothing_makes_none() {
    let world = World::new();
    let dir = projects(&world, ".taskloom");
    merge(&*world.fs, &dir, &[], &aliases(&[])).unwrap();
    assert!(!world.exists(&dir.join("index.yaml")), "nothing to write");
    merge(&*world.fs, &dir, &[entry("a", "/x", "t1")], &aliases(&[])).unwrap();
    assert_eq!(
        read(&*world.fs, &dir).unwrap().projects,
        [entry("a", "/x", "t1")]
    );
}

#[test]
fn test_merging_carries_the_old_names_and_names_one_that_disagrees_without_merging_it() {
    let world = World::new();
    let dir = projects(&world, ".taskloom");
    saved(
        &world,
        &dir,
        vec![entry("kept", "/k", "t0")],
        &[("same", "kept"), ("clash", "kept")],
    );
    let incoming = aliases(&[
        ("same", "kept"),
        ("clash", "other"),
        ("fresh", "kept"),
        ("kept", "elsewhere"),
    ]);
    let merged = merge(&*world.fs, &dir, &[], &incoming).unwrap();
    assert_eq!(merged.aliases, 1, "only the fresh one is added");
    assert_eq!(
        merged.refused_aliases,
        ["clash", "kept"],
        "a name held for another project, and a name that is a project's id"
    );
    assert_eq!(
        read(&*world.fs, &dir).unwrap().aliases,
        aliases(&[("same", "kept"), ("clash", "kept"), ("fresh", "kept")])
    );
}

#[test]
fn test_the_registrys_lock_is_one_holder_at_a_time() {
    let world = World::new();
    let dir = projects(&world, ".taskloom");
    let held = lock(&*world.fs, &dir, Duration::ZERO).unwrap();
    assert!(lock(&*world.fs, &dir, Duration::ZERO).is_err());
    drop(held);
    assert!(lock(&*world.fs, &dir, Duration::ZERO).is_ok());
}

#[test]
fn test_ensuring_makes_an_empty_registry_where_there_is_none_and_keeps_one_that_is() {
    let world = World::new();
    let dir = projects(&world, ".taskloom");
    ensure(&*world.fs, &dir).unwrap();
    assert!(read(&*world.fs, &dir).unwrap().projects.is_empty());
    assert!(world.exists(&dir.join("index.yaml")));
    saved(&world, &dir, vec![entry("a", "/x", "t1")], &[]);
    ensure(&*world.fs, &dir).unwrap();
    assert_eq!(read(&*world.fs, &dir).unwrap().projects.len(), 1);
}
