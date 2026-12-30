//! Renaming a project's id over a filesystem of the test's own: the
//! directory and the registry move together, the old id stays an alias,
//! and a project in use is refused.

use std::fs::File;
use std::path::PathBuf;

use coded_diagnostic::{code, Diagnostic};
use file_system::Open;
use os::LockKind;
use ports::ProjectIdentity;

use crate::tests::{text, World};
use ports::{ProjectRename, RenameError, Renamed};

use crate::{index, RegistryError};

impl World {
    fn projects_dir(&self) -> PathBuf {
        self.home().join(".ctxloom/projects")
    }

    /// A project `id` registered for the tree, with a database, a session
    /// home and a lock directory.
    fn project(&self, id: &str) {
        let mut registry = self.index();
        registry.register(id, &text(&self.tree()));
        self.save(&registry);
        let dir = self.projects_dir().join(id);
        self.write(&dir.join("state.db"), "tasks");
        self.write(&dir.join("sessions/s1/home/note"), "session home");
        self.write(&dir.join("locks/s1.lock"), "");
    }

    fn rename(&self, from: &str, to: &str, apply: bool) -> Result<Renamed, RegistryError> {
        self.registry(&[]).rename_project(from, to, apply)
    }

    fn dir(&self, id: &str) -> PathBuf {
        self.projects_dir().join(id)
    }

    /// `path` locked as a live holder holds it, until the file drops.
    fn hold(&self, path: &std::path::Path, kind: LockKind) -> File {
        self.write(path, "");
        let file = self.fs.open(path, Open::Read).unwrap();
        assert!(self.fs.os().try_lock(&file, kind).unwrap());
        file
    }
}

fn aliases_of(world: &World) -> std::collections::BTreeMap<String, String> {
    world.index().aliases
}

/// The aliases a test expects, old id to new.
fn aliases(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(old, new)| (old.to_string(), new.to_string()))
        .collect()
}

fn names_of(world: &World) -> Vec<String> {
    world
        .index()
        .projects
        .iter()
        .map(|e| e.project_id.clone())
        .collect()
}

// ------------------------------------------------------------ the move

#[test]
fn test_renaming_moves_the_directory_and_the_registry_entry_and_keeps_the_old_id_as_an_alias() {
    let world = World::new();
    world.project("old-id");
    assert_eq!(world.rename("old-id", "new-id", true), Ok(Renamed::Made));
    assert_eq!(world.read(&world.dir("new-id").join("state.db")), "tasks");
    assert_eq!(
        world.read(&world.dir("new-id").join("sessions/s1/home/note")),
        "session home"
    );
    assert!(world.exists(&world.dir("new-id").join("locks/s1.lock")));
    assert!(!world.exists(&world.dir("old-id")), "nothing is left");
    assert_eq!(names_of(&world), ["new-id"]);
    assert_eq!(aliases_of(&world), aliases(&[("old-id", "new-id")]));
    assert_eq!(
        world.index().projects[0].path,
        text(&world.tree()),
        "the entry is the same project: its path and times stay"
    );
}

#[test]
fn test_after_a_rename_the_old_id_resolves_to_the_new_one() {
    let world = World::new();
    world.project("old-id");
    world.rename("old-id", "new-id", true).unwrap();
    for pinned in ["old-id", "new-id"] {
        let project = world.registry(&[]).for_read(Some(pinned)).unwrap().unwrap();
        assert_eq!(project.id, "new-id");
        assert_eq!(project.store, world.store("new-id"));
    }
    world.write(&world.tree().join(".ctxloom/project"), "old-id\n");
    let project = world.registry(&[]).for_read(None).unwrap().unwrap();
    assert_eq!(project.id, "new-id", "the marker not yet rewritten");
}

#[test]
fn test_a_rename_of_a_project_with_several_entries_renames_each() {
    let world = World::new();
    world.project("old-id");
    let mut registry = world.index();
    registry.register("old-id", "/second/tree");
    world.save(&registry);
    world.rename("old-id", "new-id", true).unwrap();
    assert_eq!(names_of(&world), ["new-id", "new-id"]);
    assert_eq!(aliases_of(&world), aliases(&[("old-id", "new-id")]));
}

#[test]
fn test_a_rename_without_applying_changes_nothing_and_says_it_would() {
    let world = World::new();
    world.project("old-id");
    let before = world.read(&index::path(&world.home().join(".ctxloom")));
    assert_eq!(
        world.rename("old-id", "new-id", false),
        Ok(Renamed::Planned)
    );
    assert!(world.exists(&world.dir("old-id").join("state.db")));
    assert!(!world.exists(&world.dir("new-id")));
    assert_eq!(
        world.read(&index::path(&world.home().join(".ctxloom"))),
        before
    );
}

#[test]
fn test_renaming_back_to_an_alias_drops_it_and_aliases_the_id_left() {
    let world = World::new();
    world.project("old-id");
    world.rename("old-id", "new-id", true).unwrap();
    assert_eq!(world.rename("new-id", "old-id", true), Ok(Renamed::Made));
    assert_eq!(names_of(&world), ["old-id"]);
    assert_eq!(aliases_of(&world), aliases(&[("new-id", "old-id")]));
    assert!(world.exists(&world.dir("old-id").join("state.db")));
    assert!(!world.exists(&world.dir("new-id")));
}

#[test]
fn test_a_rename_of_a_registered_project_with_no_store_yet_renames_the_entry_only() {
    let world = World::new();
    let mut registry = world.index();
    registry.register("old-id", &text(&world.tree()));
    world.save(&registry);
    assert_eq!(world.rename("old-id", "new-id", true), Ok(Renamed::Made));
    assert_eq!(names_of(&world), ["new-id"]);
    assert!(!world.exists(&world.dir("new-id")), "no store is made");
}

#[test]
fn test_a_rename_carries_a_version_one_registry_up_keeping_its_bytes_beside() {
    let world = World::new();
    world.project("old-id");
    let file = index::path(&world.home().join(".ctxloom"));
    let v1 = format!(
        "schema_version: 1\nprojects:\n- project_id: old-id\n  path: {}\n  created_at: 2026-06-10T02:35:20.837009562Z\n",
        text(&world.tree())
    );
    world.write(&file, &v1);
    world.rename("old-id", "new-id", true).unwrap();
    assert_eq!(world.read(&file.with_file_name("index.yaml.pre-1")), v1);
    assert_eq!(aliases_of(&world), aliases(&[("old-id", "new-id")]));
}

// The ctxloom case: a project with a directory and no registry entry (its
// marker alone binds it) is renamed, and its old id resolves all the same.
#[test]
fn test_a_project_with_a_directory_and_no_entry_keeps_its_old_id_as_an_alias() {
    let world = World::new();
    world.write(&world.dir("old-id").join("state.db"), "tasks");
    assert_eq!(world.rename("old-id", "new-id", true), Ok(Renamed::Made));
    assert!(!world.exists(&world.dir("old-id")));
    assert_eq!(aliases_of(&world), aliases(&[("old-id", "new-id")]));
    let project = world
        .registry(&[])
        .for_read(Some("old-id"))
        .unwrap()
        .unwrap();
    assert_eq!(project.store, world.store("new-id"));
}

// A rename of a rename: every earlier id resolves to the latest.
#[test]
fn test_renaming_again_points_every_earlier_alias_at_the_latest_id() {
    let world = World::new();
    world.project("first-id");
    world.rename("first-id", "second-id", true).unwrap();
    world.rename("second-id", "third-id", true).unwrap();
    assert_eq!(
        aliases_of(&world),
        aliases(&[("first-id", "third-id"), ("second-id", "third-id")])
    );
    assert_eq!(names_of(&world), ["third-id"]);
}

// ------------------------------------------------------------ refusals

#[test]
fn test_a_rename_onto_an_existing_directory_or_a_taken_id_is_refused_changing_nothing() {
    let world = World::new();
    world.project("old-id");
    world.write(&world.dir("dir-only").join("state.db"), "other");
    assert!(matches!(
        world.rename("old-id", "dir-only", true),
        Err(RegistryError::RenameTargetTaken { id }) if id == "dir-only"
    ));
    let mut registry = world.index();
    registry.register("listed-id", "/elsewhere");
    registry.register("holder-id", "/elsewhere2");
    registry
        .aliases
        .insert("aliased-id".to_string(), "holder-id".to_string());
    world.save(&registry);
    for taken in ["listed-id", "aliased-id"] {
        assert!(matches!(
            world.rename("old-id", taken, true),
            Err(RegistryError::RenameTargetTaken { id }) if id == taken
        ));
    }
    assert!(world.exists(&world.dir("old-id").join("state.db")));
    assert_eq!(names_of(&world), ["old-id", "listed-id", "holder-id"]);
}

#[test]
fn test_renaming_a_project_nothing_holds_is_refused() {
    let world = World::new();
    assert!(matches!(
        world.rename("no-such", "new-id", true),
        Err(RegistryError::RenameUnknown { id }) if id == "no-such"
    ));
}

#[test]
fn test_a_rename_refuses_an_id_that_is_no_path_segment() {
    let world = World::new();
    world.project("old-id");
    for bad in ["../x", "", "a/b"] {
        assert_eq!(
            world.rename("old-id", bad, true).unwrap_err().code(),
            code!("invalid-id")
        );
        assert_eq!(
            world.rename(bad, "new-id", true).unwrap_err().code(),
            code!("invalid-id")
        );
    }
}

#[test]
fn test_a_store_held_open_refuses_the_rename_naming_its_holder() {
    let world = World::new();
    world.project("old-id");
    let lock = world.dir("old-id").join("state.db.lock");
    let _held = world.hold(&lock, LockKind::Shared);
    world.write(
        &world.dir("old-id").join("state.db.holder"),
        "4242\t2026-12-09T00:00:00Z\ttaskloom tasks add\n",
    );
    let refused = world.rename("old-id", "new-id", true).unwrap_err();
    assert!(matches!(
        &refused,
        RegistryError::RenameHeld { id, lock: l, holder }
            if id == "old-id" && *l == text(&lock) && holder == "4242 taskloom tasks add"
    ));
    assert!(world.exists(&world.dir("old-id").join("state.db")));
    assert!(!world.exists(&world.dir("new-id")));
}

#[test]
fn test_a_held_store_with_no_holder_record_is_refused_naming_unknown() {
    let world = World::new();
    world.project("old-id");
    let _held = world.hold(&world.dir("old-id").join("state.db.lock"), LockKind::Shared);
    assert!(matches!(
        world.rename("old-id", "new-id", true),
        Err(RegistryError::RenameHeld { holder, .. }) if holder == "unknown"
    ));
}

#[test]
fn test_a_live_session_lock_refuses_the_rename_naming_it() {
    let world = World::new();
    world.project("old-id");
    let lock = world.dir("old-id").join("locks/live-one.lock");
    let _held = world.hold(&lock, LockKind::Exclusive);
    let refused = world.rename("old-id", "new-id", true).unwrap_err();
    assert!(matches!(
        &refused,
        RegistryError::RenameHeld { id, lock: l, holder }
            if id == "old-id" && *l == text(&lock) && holder == "a session"
    ));
    assert!(!world.exists(&world.dir("new-id")));
    assert_eq!(names_of(&world), ["old-id"]);
}

#[test]
fn test_a_preview_names_the_holder_that_would_refuse_it() {
    let world = World::new();
    world.project("old-id");
    let _held = world.hold(
        &world.dir("old-id").join("locks/live-one.lock"),
        LockKind::Exclusive,
    );
    assert!(matches!(
        world.rename("old-id", "new-id", false),
        Err(RegistryError::RenameHeld { .. })
    ));
}

// A liveness probe that takes a session's lock exclusively races a session
// taking it at once: the probe takes it shared, and lets go.
#[test]
fn test_probing_leaves_no_lock_held_and_never_blocks_another_prober() {
    let world = World::new();
    world.project("old-id");
    let lock = world.dir("old-id").join("locks/s1.lock");
    let other = world.fs.open(&lock, Open::Read).unwrap();
    assert!(world.fs.os().try_lock(&other, LockKind::Shared).unwrap());
    world
        .rename("old-id", "new-id", true)
        .expect("a shared reader is no session");
    drop(other);
    let moved = world.dir("new-id").join("locks/s1.lock");
    let file = world.fs.open(&moved, Open::Read).unwrap();
    assert!(
        world.fs.os().try_lock(&file, LockKind::Exclusive).unwrap(),
        "the rename left nothing locked"
    );
}

// ------------------------------------------------------------ a crash

#[test]
fn test_a_rename_that_stopped_after_the_directory_moved_is_finished_by_running_it_again() {
    let world = World::new();
    world.project("old-id");
    world
        .fs
        .rename(&world.dir("old-id"), &world.dir("new-id"))
        .unwrap();
    assert_eq!(world.rename("old-id", "new-id", true), Ok(Renamed::Made));
    assert_eq!(names_of(&world), ["new-id"]);
    assert_eq!(aliases_of(&world), aliases(&[("old-id", "new-id")]));
    assert_eq!(world.read(&world.dir("new-id").join("state.db")), "tasks");
}

#[test]
fn test_running_a_finished_rename_again_changes_nothing() {
    let world = World::new();
    world.project("old-id");
    world.rename("old-id", "new-id", true).unwrap();
    let file = index::path(&world.home().join(".ctxloom"));
    let before = world.read(&file);
    assert_eq!(world.rename("old-id", "new-id", true), Ok(Renamed::Nothing));
    assert_eq!(world.read(&file), before);
}

#[test]
fn test_renaming_a_project_to_its_own_id_is_nothing() {
    let world = World::new();
    world.project("old-id");
    assert_eq!(world.rename("old-id", "old-id", true), Ok(Renamed::Nothing));
}

// The registry write fails after the directory moved (a directory sits
// where the version-1 backup is to be copied): the directory goes back and
// the registry is as it was.
#[test]
fn test_a_registry_that_cannot_be_written_puts_the_directory_back() {
    let world = World::new();
    world.project("old-id");
    let file = index::path(&world.home().join(".ctxloom"));
    let v1 = format!(
        "schema_version: 1\nprojects:\n- project_id: old-id\n  path: {}\n  created_at: 2026-06-10T02:35:20.837009562Z\n",
        text(&world.tree())
    );
    world.write(&file, &v1);
    world.mkdir(&file.with_file_name("index.yaml.pre-1"));
    let refused = world.rename("old-id", "new-id", true).unwrap_err();
    assert!(
        !matches!(refused, RegistryError::RenameStranded { .. }),
        "{refused}"
    );
    assert!(world.exists(&world.dir("old-id").join("state.db")));
    assert!(!world.exists(&world.dir("new-id")));
    assert_eq!(world.read(&file), v1);
}

// ------------------------------------------------------------ the port

#[test]
fn test_the_port_sorts_a_refusal_from_a_failure() {
    let world = World::new();
    world.project("old-id");
    let mut registry = world.registry(&[]);
    assert!(matches!(
        registry.rename("no-such", "new-id", true),
        Err(RenameError::Refused(_))
    ));
    assert!(matches!(
        registry.rename("../x", "new-id", true),
        Err(RenameError::Refused(_))
    ));
    world.write(&index::path(&world.home().join(".ctxloom")), "projects: [");
    assert!(matches!(
        registry.rename("old-id", "new-id", true),
        Err(RenameError::Failed(_))
    ));
}

#[test]
fn test_the_port_renames() {
    let world = World::new();
    world.project("old-id");
    assert_eq!(
        world.registry(&[]).rename("old-id", "new-id", false),
        Ok(Renamed::Planned)
    );
    assert_eq!(
        world.registry(&[]).rename("old-id", "new-id", true),
        Ok(Renamed::Made)
    );
}

// The ctxloom case, interrupted: the directory of a project with no entry
// sits at the new id and nothing records the alias.
#[test]
fn test_an_interrupted_rename_of_a_project_with_no_entry_is_finished_by_running_it_again() {
    let world = World::new();
    world.write(&world.dir("new-id").join("state.db"), "tasks");
    assert_eq!(world.rename("old-id", "new-id", true), Ok(Renamed::Made));
    assert_eq!(aliases_of(&world), aliases(&[("old-id", "new-id")]));
}

// A resumed rename whose registry write fails puts the directory back too.
#[test]
fn test_a_resumed_rename_whose_registry_write_fails_puts_the_directory_back() {
    let world = World::new();
    world.project("old-id");
    let file = index::path(&world.home().join(".ctxloom"));
    let v1 = format!(
        "schema_version: 1\nprojects:\n- project_id: old-id\n  path: {}\n  created_at: 2026-06-10T02:35:20.837009562Z\n",
        text(&world.tree())
    );
    world.write(&file, &v1);
    world.mkdir(&file.with_file_name("index.yaml.pre-1"));
    world
        .fs
        .rename(&world.dir("old-id"), &world.dir("new-id"))
        .unwrap();
    assert!(world.rename("old-id", "new-id", true).is_err());
    assert!(world.exists(&world.dir("old-id").join("state.db")));
    assert!(!world.exists(&world.dir("new-id")));
}

// A registered project with no directory has nothing to put back: the
// registry's own failure is what is reported.
#[test]
fn test_a_registry_write_failing_for_a_project_with_no_directory_reports_that_failure() {
    let world = World::new();
    let file = index::path(&world.home().join(".ctxloom"));
    let v1 = format!(
        "schema_version: 1\nprojects:\n- project_id: old-id\n  path: {}\n  created_at: 2026-06-10T02:35:20.837009562Z\n",
        text(&world.tree())
    );
    world.write(&file, &v1);
    world.mkdir(&file.with_file_name("index.yaml.pre-1"));
    let refused = world.rename("old-id", "new-id", true).unwrap_err();
    assert!(
        !matches!(refused, RegistryError::RenameStranded { .. }),
        "{refused}"
    );
}

// A lock directory that cannot be listed, or a lock that cannot be opened,
// is a failure, not "no locks".
#[test]
fn test_a_lock_directory_that_cannot_be_listed_fails_the_rename() {
    let world = World::new();
    world.project("old-id");
    let locks = world.dir("old-id").join("locks");
    world.fs.remove_dir_all(&locks).unwrap();
    world.write(&locks, "not a directory");
    assert!(matches!(
        world.rename("old-id", "new-id", true),
        Err(RegistryError::Io { .. })
    ));
    assert!(world.exists(&world.dir("old-id")));
}

#[test]
fn test_a_lock_that_cannot_be_opened_fails_the_rename() {
    let world = World::new();
    world.project("old-id");
    let lock = world.dir("old-id").join("locks/s1.lock");
    world.chmod(&lock, 0o000);
    if world.fs.open(&lock, Open::Read).is_ok() {
        return;
    }
    assert!(matches!(
        world.rename("old-id", "new-id", true),
        Err(RegistryError::Io { .. })
    ));
    assert!(world.exists(&world.dir("old-id")));
}

// taskloom's directory is its own: a rename moves it and its registry, and
// the project's directory under `~/.ctxloom/projects` (ctxloom's sessions,
// locks and worktrees) stays, for ctxloom to move itself.
#[test]
fn test_renaming_moves_tasklooms_directory_only_and_never_ctxloom_s_of_the_same_id() {
    let world = World::new();
    let ctxloom = world.home().join(".ctxloom/projects/old-id");
    world.write(&ctxloom.join("sessions/s1/home/note"), "a session");
    world.write(&ctxloom.join("locks/s1.lock"), "");
    let own = world.home().join(".taskloom");
    world.write(&own.join("projects/old-id/state.db"), "tasks");
    let environment = crate::Environment {
        data_dir: Some(own.clone()),
        ..world.env()
    };
    let registry = crate::ProjectRegistry::new(world.fs(), environment, crate::tests::names(&[]));
    assert_eq!(
        registry.rename_project("old-id", "new-id", true),
        Ok(Renamed::Made)
    );
    assert_eq!(world.read(&own.join("projects/new-id/state.db")), "tasks");
    assert!(!world.exists(&own.join("projects/old-id")));
    assert!(
        world.exists(&ctxloom.join("sessions/s1/home/note")),
        "ctxloom's is its own to move"
    );
    assert!(!world.exists(&world.home().join(".ctxloom/projects/new-id")));
}
