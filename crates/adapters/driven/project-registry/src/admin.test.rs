//! The survey and its changes over a filesystem of the test's own: a home
//! and work tree; and over the real one where git makes the repositories.

use coded_diagnostic::{code, Diagnostic};
use ports::{Change, IdSource, ProjectAdmin, Registered, Survey};

use crate::index;
use crate::tests::{git, names, text, World};
use crate::{Environment, ProjectRegistry};

impl World {
    fn register(&self, id: &str, path: &str) {
        let mut registry = self.index();
        registry.register(id, path);
        self.save(&registry);
    }

    fn database(&self, id: &str) {
        self.write(&self.projects().join(id).join("state.db"), "tasks");
    }

    fn projects(&self) -> std::path::PathBuf {
        self.home().join(".ctxloom/projects")
    }

    fn survey(&self) -> Survey {
        self.registry(&[]).survey(None).unwrap()
    }

    fn apply(&self, changes: &[Change]) -> Result<(), coded_diagnostic::Report> {
        let mut registry = self.registry(&[]);
        let seen = registry.survey(None).unwrap();
        registry.apply(&seen, changes)
    }
}

fn s(text: &str) -> String {
    text.to_string()
}

// ------------------------------------------------------------ survey

// A marker that still holds the id a project had before its rename names
// that project: the survey reports its id, so a repair does not read the
// move in progress as two ids.
#[test]
fn test_a_survey_reports_an_alias_as_the_project_it_names() {
    let world = World::new();
    let tree = text(&world.tree());
    let mut registry = world.index();
    registry.register("new-id", &tree);
    registry.aliases.insert(s("old-id"), s("new-id"));
    world.save(&registry);
    world.write(&world.tree().join(".ctxloom/project"), "old-id\n");
    let survey = world.survey();
    assert_eq!(survey.marker, Some(s("new-id")));
    assert_eq!(survey.resolved, Some((s("new-id"), IdSource::Marker)));
    let pinned = world.registry(&[]).survey(Some("old-id")).unwrap();
    assert_eq!(pinned.resolved, Some((s("new-id"), IdSource::Flag)));
}

#[test]
fn test_a_survey_reads_the_markers_the_registry_and_the_databases() {
    let world = World::new();
    let tree = text(&world.tree());
    world.write(&world.tree().join(".ctxloom/project"), "mark-id\n");
    world.register("mark-id", &format!("{tree}/./"));
    let gone = text(&os::fixture("/no/such/tree"));
    world.register("gone-id", &gone);
    world.database("mark-id");
    world.database("b-orphan");
    world.write(&world.projects().join("not-a-dir"), "");
    world.mkdir(&world.projects().join(".hidden"));
    world.link(&world.tree(), &world.projects().join("linked-id"));
    let survey = world.survey();
    assert_eq!(
        survey,
        Survey {
            work_root: tree.clone(),
            root: tree.clone(),
            resolved: Some((s("mark-id"), IdSource::Marker)),
            marker: Some(s("mark-id")),
            legacy_marker: None,
            registry: vec![
                Registered {
                    id: s("mark-id"),
                    path: format!("{tree}/./"),
                    canonical: tree.clone(),
                    exists: true,
                },
                Registered {
                    id: s("gone-id"),
                    path: gone.clone(),
                    canonical: gone,
                    exists: false,
                },
            ],
            databases: vec![s("b-orphan"), s("mark-id")],
            projects: world.projects(),
        }
    );
    assert_eq!(
        world.marker().as_deref(),
        Some("mark-id\n"),
        "nothing written"
    );
}

#[test]
fn test_a_survey_names_where_the_id_came_from() {
    let world = World::new();
    assert_eq!(world.survey().resolved, None);
    assert_eq!(world.survey().databases, Vec::<String>::new());
    world.register("reg-id", &text(&world.tree()));
    assert_eq!(
        world.survey().resolved,
        Some((s("reg-id"), IdSource::Registry))
    );
    world.write(&world.tree().join(".ctxloom/project"), "marked-id\n");
    assert_eq!(
        world.survey().resolved,
        Some((s("marked-id"), IdSource::Marker))
    );
    let mut env = world.env();
    env.project_id = Some(s("env-id"));
    let mut registry = ProjectRegistry::new(world.fs(), env, names(&[]));
    assert_eq!(
        registry.survey(None).unwrap().resolved,
        Some((s("env-id"), IdSource::Environment))
    );
    assert_eq!(
        registry.survey(Some("flag-id")).unwrap().resolved,
        Some((s("flag-id"), IdSource::Flag))
    );
}

#[test]
fn test_a_survey_in_a_linked_worktree_is_rooted_at_its_primary_checkout() {
    let world = World::real();
    let repo = git::Repo::new();
    let linked = repo.worktree("linked");
    world.write(&repo.root().join(".ctxloom/project"), "primary-id\n");
    let survey = ProjectRegistry::new(world.fs_in(&linked), world.env(), names(&[]))
        .survey(None)
        .unwrap();
    assert_eq!(survey.work_root, text(&linked));
    assert_eq!(survey.root, text(&repo.root()));
    assert_eq!(survey.marker, Some(s("primary-id")));
}

#[test]
fn test_a_survey_fails_on_a_projects_directory_it_cannot_list() {
    // Made unlistable by its mode, which Windows does not have.
    if os::host().flavor() != os::Flavor::Unix {
        return;
    }
    let world = World::new();
    world.mkdir(&world.projects());
    // Its files can be opened by name (there is no registry yet), but it
    // cannot be listed.
    world.chmod(&world.projects(), 0o300);
    let error = world.registry(&[]).survey(None).unwrap_err();
    world.chmod(&world.projects(), 0o700);
    assert_eq!(error.code(), code!("io"));
    assert!(error.to_string().contains("projects"), "{error}");
}

// ------------------------------------------------------------ apply

#[test]
fn test_changes_register_unregister_and_mark() {
    let world = World::new();
    let tree = text(&world.tree());
    world.register("old-id", &format!("{tree}/"));
    world.register("keep-id", "/elsewhere");
    world
        .apply(&[
            Change::Register {
                id: s("new-id"),
                path: tree.clone(),
            },
            Change::Unregister {
                id: s("old-id"),
                path: tree.clone(),
            },
            Change::WriteMarker {
                root: tree.clone(),
                id: s("new-id"),
            },
        ])
        .unwrap();
    let registry = world.index();
    let held: Vec<(&str, &str)> = registry
        .projects
        .iter()
        .map(|e| (e.project_id.as_str(), e.path.as_str()))
        .collect();
    assert_eq!(held, [("keep-id", "/elsewhere"), ("new-id", tree.as_str())]);
    assert_eq!(world.marker().as_deref(), Some("new-id\n"));
}

#[test]
fn test_unregistering_matches_the_id_and_the_path_both() {
    let world = World::new();
    let tree = text(&world.tree());
    world.register("a", &tree);
    world.register("b", &tree);
    world.register("a", "/other");
    world
        .apply(&[Change::Unregister {
            id: s("a"),
            path: tree.clone(),
        }])
        .unwrap();
    let held: Vec<(String, String)> = world
        .index()
        .projects
        .into_iter()
        .map(|e| (e.project_id, e.path))
        .collect();
    assert_eq!(held, [(s("b"), tree), (s("a"), s("/other"))]);
}

// An unregister edits the file in place: every byte of the other entries,
// the comments and the layout stay, and a file already at the current
// version is not backed up.
#[test]
fn test_unregistering_keeps_every_other_byte_of_the_registry() {
    let world = World::new();
    let tree = text(&world.tree());
    let file = index::path(&world.home().join(".ctxloom"));
    let stale = format!(
        "- project_id: stale-id\n  path: {tree}\n  created_at: 2026-06-10T02:35:20.837009562Z\n"
    );
    let before = format!(
        "# the registry, by hand\nschema_version: 2\nprojects:\n- project_id: keep-id # kept\n  path: /elsewhere\n  created_at: 2026-06-10T02:35:20.837009562Z\n  last_seen_at: 2026-06-11T02:35:20.837009562Z\n{stale}- project_id: last-id\n  path: /last\n  created_at: 2026-06-12T02:35:20.837009562Z\n"
    );
    world.write(&file, &before);
    world
        .apply(&[Change::Unregister {
            id: s("stale-id"),
            path: tree,
        }])
        .unwrap();
    assert_eq!(world.read(&file), before.replace(&stale, ""));
    assert!(!world.exists(&file.with_file_name("index.yaml.pre-2")));
}

// A change to a version-1 registry carries it up to 2 and keeps the
// version-1 bytes beside it: any write of the index upgrades it.
#[test]
fn test_a_registry_change_carries_a_version_one_registry_up() {
    let world = World::new();
    let tree = text(&world.tree());
    let file = index::path(&world.home().join(".ctxloom"));
    let before = format!(
        "schema_version: 1\nprojects:\n- project_id: stale-id\n  path: {tree}\n  created_at: 2026-06-10T02:35:20.837009562Z\n"
    );
    world.write(&file, &before);
    world
        .apply(&[Change::Unregister {
            id: s("stale-id"),
            path: tree,
        }])
        .unwrap();
    assert!(world.read(&file).contains("schema_version: 2"));
    assert_eq!(world.read(&file.with_file_name("index.yaml.pre-1")), before);
}

#[test]
fn test_a_change_without_registry_changes_leaves_the_registry_unwritten() {
    let world = World::new();
    world.database("stray-id");
    world
        .apply(&[Change::RemoveDatabase { id: s("stray-id") }])
        .unwrap();
    assert!(!world.exists(&index::path(&world.home().join(".ctxloom"))));
}

#[test]
fn test_a_stale_survey_changes_nothing() {
    let world = World::new();
    let mut registry = world.registry(&[]);
    let seen = registry.survey(None).unwrap();
    world.write(&world.tree().join(".ctxloom/project"), "raced-in\n");
    let refused = registry.apply(
        &seen,
        &[Change::Register {
            id: s("planned"),
            path: text(&world.tree()),
        }],
    );
    assert_eq!(refused.unwrap_err().code(), code!("changed"));
    assert!(world.index().projects.is_empty());
}

#[test]
fn test_a_change_naming_an_invalid_id_is_refused() {
    let world = World::new();
    for change in [
        Change::Register {
            id: s("../x"),
            path: text(&world.tree()),
        },
        Change::WriteMarker {
            root: text(&world.tree()),
            id: s("../x"),
        },
        Change::RemoveDatabase { id: s("..") },
    ] {
        let refused = world.apply(std::slice::from_ref(&change));
        assert_eq!(
            refused.unwrap_err().code(),
            code!("invalid-id"),
            "{change:?}"
        );
    }
    assert!(world.marker().is_none());
    assert!(world.exists(&world.home()));
}

#[test]
fn test_removing_a_database_deletes_only_its_directory() {
    let world = World::new();
    world.database("stray-id");
    world.database("kept-id");
    world.register("kept-id", "/elsewhere");
    world
        .apply(&[Change::RemoveDatabase { id: s("stray-id") }])
        .unwrap();
    assert!(!world.exists(&world.projects().join("stray-id")));
    assert!(world.exists(&world.projects().join("kept-id/state.db")));
    assert_eq!(world.index().projects.len(), 1, "the registry kept");
}

#[test]
fn test_removing_what_is_not_a_database_directory_is_refused() {
    let world = World::new();
    world.mkdir(&world.projects());
    let target = world.tree().join("precious");
    world.mkdir(&target);
    world.write(&target.join("keep"), "");
    world.link(&target, &world.projects().join("link-id"));
    world.write(&world.projects().join("file-id"), "");
    for id in ["link-id", "file-id"] {
        let mut registry = world.registry(&[]);
        let seen = registry.survey(None).unwrap();
        let refused = registry.apply(&seen, &[Change::RemoveDatabase { id: s(id) }]);
        assert_eq!(refused.unwrap_err().code(), code!("not-a-database"), "{id}");
    }
    assert!(world.exists(&target.join("keep")));
    let missing = world.apply(&[Change::RemoveDatabase { id: s("no-such") }]);
    assert_eq!(missing.unwrap_err().code(), code!("io"));
}

#[test]
fn test_a_change_is_made_under_the_registry_lock() {
    let world = World::new();
    let file = index::path(&world.home().join(".ctxloom"));
    let held = index::lock_within(&*world.fs, &file, index::LOCK_WAIT).unwrap();
    let mut registry = world
        .registry(&[])
        .with_lock_wait(std::time::Duration::ZERO);
    let seen = registry.survey(None).unwrap();
    let change = [Change::Register {
        id: s("a"),
        path: s("/p"),
    }];
    let refused = registry.apply(&seen, &change);
    assert_eq!(refused.unwrap_err().code(), code!("lock-timeout"));
    assert!(world.index().projects.is_empty());
    drop(held);
    // A change waits as it does in use: a child forked by another thread
    // here (git) can hold the released lock until it execs.
    let mut registry = registry.with_lock_wait(index::LOCK_WAIT);
    registry.apply(&seen, &change).unwrap();
    assert_eq!(world.index().projects.len(), 1);
}

#[test]
fn test_a_marker_change_writes_ctxloom_project() {
    let world = World::new();
    let tree = text(&world.tree());
    let mut registry = world.registry(&[]);
    let survey = registry.survey(None).unwrap();
    registry
        .apply(
            &survey,
            &[Change::WriteMarker {
                root: tree,
                id: s("fixed-id"),
            }],
        )
        .unwrap();
    assert_eq!(world.marker().as_deref(), Some("fixed-id\n"));
}

#[test]
fn test_a_survey_reports_a_legacy_marker_beside_the_marker_and_adopts_nothing() {
    let world = World::new();
    world.write(&world.tree().join(".project-id"), "root-id\n");
    let survey = world.survey();
    assert_eq!(survey.marker, None);
    assert_eq!(survey.legacy_marker.as_deref(), Some("root-id"));
    assert_eq!(
        survey.resolved,
        Some((s("root-id"), IdSource::LegacyMarker))
    );
    assert_eq!(world.marker(), None, "a survey adopts nothing");
    world.write(&world.tree().join(".ctxloom/project-id"), "private-id\n");
    let conflicted = world.survey();
    assert_eq!(
        conflicted.legacy_marker.as_deref(),
        Some("root-id"),
        "a conflict is surveyed, not refused"
    );
}

// taskloom's data is in a directory of its own, and ctxloom keeps a directory
// per project under `~/.ctxloom/projects`: removing a project whose
// directory is gone deletes taskloom's files and never ctxloom's.
#[test]
fn test_removing_a_database_leaves_ctxlooms_directory_of_the_same_project_alone() {
    let world = World::new();
    let ctxloom = world.home().join(".ctxloom/projects/stray-id");
    world.write(&ctxloom.join("sessions/s1/home/note"), "a session");
    world.write(&ctxloom.join("locks/s1.lock"), "");
    let own = world.home().join(".taskloom");
    world.write(&own.join("projects/stray-id/state.db"), "tasks");
    world.write(&own.join("projects/stray-id/state.db.pre-9-x"), "backup");
    let environment = Environment {
        data_dir: Some(own.clone()),
        ..world.env()
    };
    let mut registry = ProjectRegistry::new(world.fs(), environment, names(&[]));
    let seen = registry.survey(None).unwrap();
    registry
        .apply(&seen, &[Change::RemoveDatabase { id: s("stray-id") }])
        .unwrap();
    assert!(!world.exists(&own.join("projects/stray-id")));
    assert!(world.exists(&ctxloom.join("sessions/s1/home/note")));
    assert!(world.exists(&ctxloom.join("locks/s1.lock")));
}
