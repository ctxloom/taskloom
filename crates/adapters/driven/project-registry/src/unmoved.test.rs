//! taskloom's data is in `<home>/.taskloom` and the older `<home>/.ctxloom`
//! beside it still holds the registry or a project's list as they were: no
//! list is started, read as empty or given a new id in the new place while
//! the project's data lies unmoved in the old.

use coded_diagnostic::Diagnostic;
use ports::{Project, ProjectIdentity};

use crate::tests::{names, text, World};
use crate::{files, Environment, ProjectRegistry};

fn at(world: &World, data_dir: std::path::PathBuf) -> ProjectRegistry<crate::tests::Scripted> {
    let environment = Environment {
        data_dir: Some(data_dir),
        ..world.env()
    };
    ProjectRegistry::new(world.fs(), environment, names(&["minted-id"]))
}

fn taskloom(world: &World) -> ProjectRegistry<crate::tests::Scripted> {
    at(world, world.home().join(".taskloom"))
}

/// The older registry naming `id` for the tree, and the older list of `id`.
fn unmoved(world: &World, id: &str) {
    let older = world.home().join(".ctxloom/projects");
    let mut registry = crate::index::Index::default();
    registry.register(id, &text(&world.tree()));
    crate::index::save(&*world.fs, &older.join("index.yaml"), &registry).unwrap();
    world.write(&older.join(id).join("state.db"), "tasks");
}

/// The registry of the new place, as a move makes it.
fn moved_registry(world: &World) {
    files::merge(
        &*world.fs,
        &world.home().join(".taskloom/projects"),
        &[],
        &Default::default(),
    )
    .unwrap();
    world.write(
        &world.home().join(".taskloom/projects/index.yaml"),
        "schema_version: 2\nprojects: []\n",
    );
}

fn refused<T: std::fmt::Debug>(
    got: Result<T, coded_diagnostic::Report>,
    code: &str,
) -> Vec<(String, String)> {
    let report = got.expect_err("refused");
    assert_eq!(report.code(), code, "{report}");
    report
        .args()
        .iter()
        .map(|(n, a)| (n.to_string(), format!("{a:?}")))
        .collect()
}

#[test]
fn test_with_no_registry_in_the_new_place_and_one_in_the_old_nothing_resolves_or_is_named() {
    let world = World::new();
    unmoved(&world, "old-id");
    for run in 0..3 {
        let mut registry = taskloom(&world);
        let got = match run {
            0 => registry.for_write(None).map(drop),
            1 => registry.for_read(None).map(drop),
            _ => registry.for_read(Some("old-id")).map(drop),
        };
        let args = refused(got, "project-registry-registry-not-moved");
        let shown = format!("{args:?}");
        assert!(shown.contains(".ctxloom/projects/index.yaml"), "{shown}");
        assert!(shown.contains(".taskloom/projects/index.yaml"), "{shown}");
    }
    assert_eq!(world.marker(), None, "no id given");
    assert!(
        !world.exists(&world.home().join(".taskloom")),
        "nothing made"
    );
}

#[test]
fn test_a_list_still_a_file_in_the_old_place_with_none_in_the_new_is_refused_by_every_way_in() {
    let world = World::new();
    unmoved(&world, "old-id");
    moved_registry(&world);
    world.write(&world.tree().join(".ctxloom/project"), "old-id\n");
    let mut registry = taskloom(&world);
    for got in [
        registry.for_write(None).map(drop),
        registry.for_read(None).map(drop),
        registry.for_write(Some("old-id")).map(drop),
        registry.for_read(Some("old-id")).map(drop),
    ] {
        let args = refused(got, "project-registry-list-not-moved");
        let shown = format!("{args:?}");
        assert!(shown.contains("old-id"), "{shown}");
        assert!(
            shown.contains(".ctxloom/projects/old-id/state.db"),
            "{shown}"
        );
        assert!(
            shown.contains(".taskloom/projects/old-id/state.db"),
            "{shown}"
        );
    }
    assert!(
        !world.exists(&world.home().join(".taskloom/projects/old-id")),
        "no list started"
    );
}

#[test]
fn test_a_list_that_is_moved_or_never_was_in_the_old_place_is_not_refused() {
    let world = World::new();
    unmoved(&world, "old-id");
    moved_registry(&world);
    world.write(&world.tree().join(".ctxloom/project"), "old-id\n");
    // Moved: the new list is there.
    world.write(
        &world.home().join(".taskloom/projects/old-id/state.db"),
        "tasks",
    );
    assert!(taskloom(&world).for_read(None).unwrap().is_some());
    // Moved and set aside: a directory at the old path.
    let old = world.home().join(".ctxloom/projects/old-id/state.db");
    world.fs.remove_file(&old).unwrap();
    world.mkdir(&old);
    assert!(taskloom(&world).for_write(None).is_ok());
    // A project the old place never had a list for.
    let project: Project = taskloom(&world).for_write(Some("another-id")).unwrap();
    assert_eq!(project.id, "another-id");
}

#[test]
fn test_a_data_directory_that_is_no_dot_taskloom_is_not_concerned() {
    let world = World::new();
    unmoved(&world, "old-id");
    world.write(&world.tree().join(".ctxloom/project"), "old-id\n");
    for place in ["elsewhere/data", ".taskloom-here", ".ctxloom"] {
        let mut registry = at(&world, world.home().join(place));
        assert!(registry.for_read(Some("old-id")).is_ok(), "{place}");
    }
}

#[test]
fn test_a_project_without_a_marker_is_refused_not_given_a_new_id_while_the_registry_is_unmoved() {
    let world = World::new();
    unmoved(&world, "old-id");
    let got = taskloom(&world).for_write(None).map(drop);
    refused(got, "project-registry-registry-not-moved");
    assert!(!world.exists(&world.home().join(".taskloom")));
}
