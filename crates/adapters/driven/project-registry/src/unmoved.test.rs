//! taskloom's data is in `<home>/.taskloom` and the older `<home>/.ctxloom`
//! beside it still holds the registry or lists: until the move has made
//! `<home>/.taskloom/projects`, no command resolves a project, writes the
//! registry, binds an id or starts a list; nothing is made.

use coded_diagnostic::Diagnostic;
use ports::{ProjectAdmin, ProjectIdentity, ProjectRename};

use crate::tests::{names, text, Scripted, World};
use crate::{index, Environment, ProjectRegistry};

fn at(world: &World, data_dir: std::path::PathBuf) -> ProjectRegistry<Scripted> {
    let environment = Environment {
        data_dir: Some(data_dir),
        ..world.env()
    };
    ProjectRegistry::new(world.fs(), environment, names(&["minted-id"]))
}

fn taskloom(world: &World) -> ProjectRegistry<Scripted> {
    at(world, world.home().join(".taskloom"))
}

fn older(world: &World) -> std::path::PathBuf {
    world.home().join(".ctxloom/projects")
}

/// The older registry naming `id` for the tree, and the older list of `id`.
fn unmoved(world: &World, id: &str) {
    let mut registry = index::Index::default();
    registry.register(id, &text(&world.tree()));
    index::save(&*world.fs, &older(world).join("index.yaml"), &registry).unwrap();
    world.write(&older(world).join(id).join("state.db"), "tasks");
}

fn refused(report: coded_diagnostic::Report) -> String {
    assert_eq!(report.code(), "project-registry-not-moved", "{report}");
    let shown = report.to_string();
    assert!(shown.contains(".ctxloom/projects"), "{shown}");
    assert!(shown.contains(".taskloom/projects"), "{shown}");
    shown
}

fn nothing_made(world: &World) {
    assert!(
        !world.exists(&world.home().join(".taskloom")),
        "nothing made"
    );
    assert_eq!(world.marker(), None, "no id given");
}

#[test]
fn test_every_way_in_is_refused_while_the_older_place_holds_the_registry_and_the_new_has_none() {
    let world = World::new();
    unmoved(&world, "old-id");
    let mut r = taskloom(&world);
    refused(r.for_write(None).map(drop).unwrap_err());
    refused(r.for_read(None).map(drop).unwrap_err());
    refused(r.for_read(Some("old-id")).map(drop).unwrap_err());
    refused(r.for_write(Some("old-id")).map(drop).unwrap_err());
    refused(r.every_project().map(drop).unwrap_err());
    refused(r.survey(None).map(drop).unwrap_err());
    match r.rename("old-id", "new-id", true).unwrap_err() {
        ports::RenameError::Refused(report) | ports::RenameError::Failed(report) => {
            refused(report);
        }
    }
    // The registry's lock and write, which every writer takes: heal,
    // repoint, unbind and the rest are changes applied under them.
    let file = world.home().join(".taskloom/projects/index.yaml");
    refused(Report::of(
        &index::lock_within(&*world.fs, &file, std::time::Duration::ZERO)
            .map(drop)
            .unwrap_err(),
    ));
    refused(Report::of(
        &index::save(&*world.fs, &file, &index::Index::default()).unwrap_err(),
    ));
    nothing_made(&world);
}

use coded_diagnostic::Report;

#[test]
fn test_a_list_alone_in_the_older_place_is_enough_a_link_counts_and_a_note_directory_too() {
    for how in ["file", "link", "dir"] {
        let world = World::new();
        let state = older(&world).join("old-id/state.db");
        match how {
            "file" => world.write(&state, "tasks"),
            "link" => {
                world.write(&world.home().join("elsewhere"), "tasks");
                world.mkdir(state.parent().unwrap());
                world.link(&world.home().join("elsewhere"), &state);
            }
            _ => world.mkdir(&state),
        }
        let got = taskloom(&world).for_write(None).map(drop).unwrap_err();
        refused(got);
        nothing_made(&world);
    }
}

#[test]
fn test_an_older_directory_that_cannot_be_read_is_refused_not_read_as_empty() {
    let world = World::new();
    unmoved(&world, "old-id");
    world.chmod(&older(&world), 0o000);
    let got = taskloom(&world).for_read(None).map(drop);
    world.chmod(&older(&world), 0o700);
    if world.fs.os().flavor() == os::Flavor::Unix && !is_root() {
        refused(got.unwrap_err());
    }
}

fn is_root() -> bool {
    std::env::var("USER").is_ok_and(|u| u == "root")
}

#[test]
fn test_the_new_place_made_by_the_move_ends_every_refusal() {
    let world = World::new();
    unmoved(&world, "old-id");
    world.write(&world.tree().join(".ctxloom/project"), "old-id\n");
    world.mkdir(&world.home().join(".taskloom/projects"));
    let project = taskloom(&world).for_write(None).unwrap();
    assert_eq!(project.id, "old-id");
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
fn test_an_older_place_with_only_ctxlooms_own_directories_or_none_is_not_concerned() {
    let world = World::new();
    assert!(
        taskloom(&world).for_read(Some("x-id")).is_ok(),
        "no older place"
    );
    world.write(&older(&world).join("some-id/sessions/s1/note"), "a session");
    assert!(
        taskloom(&world).for_read(Some("x-id")).is_ok(),
        "ctxloom's alone"
    );
}

#[test]
fn test_the_older_directory_is_refused_by_name_once_the_new_place_exists_whatever_taskloom_home_says(
) {
    let world = World::new();
    unmoved(&world, "old-id");
    world.write(&world.tree().join(".ctxloom/project"), "old-id\n");
    world.mkdir(&world.home().join(".taskloom/projects"));
    let mut registry = at(&world, world.home().join(".ctxloom"));
    for got in [
        registry.for_read(Some("old-id")).map(drop),
        registry.for_write(None).map(drop),
        registry.every_project().map(drop),
    ] {
        let report = got.unwrap_err();
        assert_eq!(report.code(), "project-registry-moved-away", "{report}");
        let shown = report.to_string();
        assert!(
            shown.contains(".ctxloom/projects") && shown.contains(".taskloom/projects"),
            "{shown}"
        );
    }
    let file = world.home().join(".ctxloom/projects/index.yaml");
    let locked = index::lock_within(&*world.fs, &file, std::time::Duration::ZERO);
    assert_eq!(
        Report::of(&locked.map(drop).unwrap_err()).code(),
        "project-registry-moved-away"
    );
}
