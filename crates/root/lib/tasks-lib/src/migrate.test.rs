//! Moving the lists and the registry from the older directory (`~/.ctxloom`)
//! into taskloom's own (`~/.taskloom`), over real SQLite stores on a
//! filesystem of the test's own: the older lists are written by a `Taskloom`
//! whose data directory is the older one, which is that layout
//! (`~/.ctxloom/projects/<id>/state.db`).
//!
//! All or nothing: every obstacle is named together and nothing is changed;
//! otherwise the lists, their side files and the registry are copied and
//! checked in a directory beside the new place, the old lists set aside with
//! a note directory in their place, and one rename makes the new place. A
//! run cut short after any step is shown by the files that step leaves: a
//! finished run is taken apart back to that step, and the next run finishes
//! it with no list lost or doubled.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};

use coded_diagnostic::Diagnostic;
use file_system::{Fs, Kind, Rooted};
use os::Mode;
use tasks_application::{ListQuery, NewTask, TaskService};

use std::ops::Not;

use super::*;
use crate::{Builder, Close};

fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime")
        .block_on(future)
}

fn at(path: &str) -> PathBuf {
    os::fixture(path)
}

/// An older store from before the format this build reads, and one whose
/// ledger is behind this build's migrations: written by builds that are
/// gone, kept as fixtures by the store's own crate.
const OLDER_FORMAT: &[u8] =
    include_bytes!("../../../../adapters/driven/task-store-sqlite/testdata/369f1bd.db");
const BEHIND: &[u8] =
    include_bytes!("../../../../adapters/driven/task-store-sqlite/testdata/before-0005.db");

/// The account's home and the project trees, on a filesystem of their own.
struct World {
    owner: Rooted,
}

impl World {
    fn new() -> World {
        let owner = Rooted::temp().unwrap();
        for dir in ["/home/u", "/tree-a", "/tree-b", "/tree-c"] {
            owner.create_dir_all(&at(dir), Mode::DIR).unwrap();
        }
        World { owner }
    }

    fn fs_in(&self, dir: &str) -> Arc<dyn Fs> {
        Arc::new(Rooted::new(self.owner.root(), &at(dir)).unwrap())
    }

    /// A taskloom as the older ones were: its data in `~/.ctxloom`, working
    /// in `tree`.
    fn older(&self, tree: &str) -> Taskloom {
        Builder::on(self.fs_in(tree))
            .home(at("/home/u"))
            .data_dir(at("/home/u/.ctxloom"))
            .build()
            .unwrap()
    }

    /// The taskloom of today, working in `tree`: its data in
    /// `~/.taskloom`, the older directory `~/.ctxloom`.
    fn current(&self, tree: &str) -> Taskloom {
        Builder::on(self.fs_in(tree))
            .home(at("/home/u"))
            .build()
            .unwrap()
    }

    /// A task added in `tree` through `taskloom`, whose store is closed
    /// again; the project's id.
    fn add(&self, taskloom: &Taskloom, text: &str) -> String {
        let (id, held) = self.add_held(taskloom, text);
        block_on(held.close()).unwrap();
        id
    }

    /// The same, the store left open: its lock held, its log not folded.
    fn add_held(&self, taskloom: &Taskloom, text: &str) -> (String, crate::Tasks) {
        let mut tasks = taskloom.tasks();
        let written = block_on(tasks.add(NewTask {
            text: text.to_string(),
            ..NewTask::default()
        }))
        .unwrap();
        (written.project.id, tasks)
    }

    fn texts(&self, taskloom: &Taskloom, project: &str) -> Vec<String> {
        let mut tasks = taskloom.tasks();
        let listing = block_on(tasks.list(ListQuery {
            project: Some(project.to_string()),
            ..ListQuery::default()
        }))
        .unwrap();
        let mut texts: Vec<String> = listing.tasks().map(|t| t.text.clone()).collect();
        texts.sort();
        block_on(tasks.close()).unwrap();
        texts
    }

    fn kind(&self, path: &Path) -> Option<Kind> {
        self.owner.symlink_metadata(path).ok().map(|m| m.kind)
    }

    fn names(&self, dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = self
            .owner
            .read_dir(dir)
            .map(|entries| {
                entries
                    .into_iter()
                    .map(|e| e.name.to_string_lossy().to_string())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    fn read(&self, path: &Path) -> String {
        self.owner.read_to_string(path).unwrap()
    }

    fn write(&self, path: &Path, bytes: &[u8]) {
        self.owner
            .create_dir_all(path.parent().unwrap(), Mode::DIR)
            .unwrap();
        self.owner
            .write_atomic(path, bytes, file_system::Perms::Exact(Mode::FILE))
            .unwrap();
    }

    fn rename(&self, from: &Path, to: &Path) {
        self.owner.rename(from, to).unwrap();
    }

    /// Every file under `dir` by its path from `dir`, with its bytes; a
    /// directory is an entry with none.
    fn snapshot(&self, dir: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
        let mut found = BTreeMap::new();
        self.collect(dir, dir, &mut found);
        found
    }

    fn collect(&self, root: &Path, dir: &Path, found: &mut BTreeMap<String, Option<Vec<u8>>>) {
        for entry in self.owner.read_dir(dir).unwrap_or_default() {
            let path = dir.join(&entry.name);
            let name = path.strip_prefix(root).unwrap().display().to_string();
            if entry.kind == Kind::Dir {
                found.insert(name, None);
                self.collect(root, &path, found);
            } else {
                found.insert(name, Some(self.owner.read(&path).unwrap()));
            }
        }
    }
}

const OLD: &str = "/home/u/.ctxloom";
const NEW: &str = "/home/u/.taskloom";

fn old_dir(id: &str) -> PathBuf {
    at(OLD).join("projects").join(id)
}

fn new_dir(id: &str) -> PathBuf {
    at(NEW).join("projects").join(id)
}

fn outcome<'r>(report: &'r HomeMigration, id: &str) -> &'r Outcome {
    &report
        .projects
        .iter()
        .find(|p| p.id == id)
        .unwrap_or_else(|| panic!("no {id} in {report:?}"))
        .outcome
}

/// The codes of every obstacle the run named, sorted.
fn obstacles(report: &HomeMigration) -> Vec<String> {
    let mut codes: Vec<String> = report
        .obstacles
        .iter()
        .map(|o| o.cause.code().to_string())
        .collect();
    codes.sort();
    codes
}

/// The files under `dir` but for the locks and their holders' records, which
/// a look at a list's lock may make.
fn files(world: &World, dir: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    world
        .snapshot(dir)
        .into_iter()
        .filter(|(name, _)| !name.ends_with(".lock") && !name.ends_with(".holder"))
        .collect()
}

fn moved_name(world: &World, id: &str) -> String {
    world
        .names(&old_dir(id))
        .into_iter()
        .find(|n| n.starts_with("state.db.moved-"))
        .unwrap_or_else(|| panic!("no moved file for {id}"))
}

// ------------------------------------------------------------ the move

#[test]
fn test_every_list_moves_with_its_tasks_and_the_old_path_is_a_directory_naming_the_new() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    let other = world.add(&world.older("/tree-b"), "Other");
    let current = world.current("/tree-a");

    let report = current.migrate_home(None, false).expect("migrates");

    assert_eq!(report.obstacles, []);
    assert_eq!(outcome(&report, &id), &Outcome::Moved);
    assert_eq!(world.texts(&current, &id), ["Ship it"]);
    assert_eq!(world.texts(&current, &other), ["Other"]);
    let old = old_dir(&id).join("state.db");
    assert_eq!(
        world.kind(&old),
        Some(Kind::Dir),
        "a directory at the old path"
    );
    let readme = world.read(&old.join("README.txt"));
    assert!(
        readme.contains(&new_dir(&id).join("state.db").display().to_string()),
        "{readme}"
    );
    assert_eq!(
        world.kind(&old_dir(&id).join(moved_name(&world, &id))),
        Some(Kind::File),
        "the old file is kept"
    );
    assert_eq!(world.kind(&old_dir(&id).join("state.db-wal")), None);
    assert!(
        !world
            .names(&at(NEW))
            .iter()
            .any(|n| n.contains("preparing")),
        "the prepared directory became the new place: {:?}",
        world.names(&at(NEW))
    );
}

#[test]
fn test_the_moved_file_is_named_for_the_utc_second_it_was_set_aside() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    world.current("/tree-a").migrate_home(None, false).unwrap();
    let name = moved_name(&world, &id);
    let stamp = name.strip_prefix("state.db.moved-").unwrap();
    let (day, time) = stamp.split_once('T').expect("a T between date and time");
    let clock = time.strip_suffix('Z').expect("UTC, Z");
    assert!(day.len() == 8 && day.starts_with("20"), "{stamp}");
    assert!(day.bytes().chain(clock.bytes()).all(|b| b.is_ascii_digit()));
    assert_eq!(clock.len(), 6, "{stamp}");
}

#[test]
fn test_the_registry_goes_over_with_its_entries_times_and_old_names_and_the_old_one_stays() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    let older_registry = at(OLD).join("projects/index.yaml");
    let aliased = format!(
        "{}aliases:\n  old-name: {id}\n",
        world.read(&older_registry)
    );
    world.write(&older_registry, aliased.as_bytes());

    let report = world.current("/tree-a").migrate_home(None, false).unwrap();

    assert_eq!((report.entries, report.aliases), (1, 1));
    let registry = world.read(&at(NEW).join("projects/index.yaml"));
    assert!(
        registry.contains(&format!("project_id: {id}")),
        "{registry}"
    );
    assert!(registry.contains("path: /tree-a"), "{registry}");
    assert!(registry.contains(&format!("old-name: {id}")), "{registry}");
    let aside = world
        .names(&at(OLD).join("projects"))
        .into_iter()
        .find(|n| n.starts_with("index.yaml.moved-"))
        .unwrap();
    assert_eq!(
        world.read(&at(OLD).join("projects").join(aside)),
        aliased,
        "the older registry is as it was, set aside"
    );
}

#[test]
fn test_a_registry_with_nothing_in_it_still_makes_the_new_place() {
    let world = World::new();
    world.write(
        &at(OLD).join("projects/index.yaml"),
        b"schema_version: 2\nprojects: []\n",
    );
    world.current("/tree-a").migrate_home(None, false).unwrap();
    assert_eq!(
        world.kind(&at(NEW).join("projects/index.yaml")),
        Some(Kind::File)
    );
}

#[test]
fn test_a_preview_says_what_it_would_do_and_changes_nothing() {
    let world = World::new();
    let a = world.add(&world.older("/tree-a"), "A");
    let b = world.add(&world.older("/tree-b"), "B");
    let before = world.snapshot(&at("/home/u"));

    let report = world.current("/tree-a").migrate_home(None, true).unwrap();

    assert!(report.dry_run);
    assert_eq!(outcome(&report, &a), &Outcome::WouldMove);
    assert_eq!(outcome(&report, &b), &Outcome::WouldMove);
    assert_eq!(
        world.snapshot(&at("/home/u")),
        before,
        "not one byte or file"
    );
}

#[test]
fn test_a_second_run_changes_nothing_and_opens_no_note_directory() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    let current = world.current("/tree-a");
    current.migrate_home(None, false).unwrap();
    let before = files(&world, &at("/home/u"));
    // An old build set a note directory's mode to its file mode (0600): it
    // cannot be entered, and the next run must not need to.
    world
        .owner
        .set_permissions(&old_dir(&id).join("state.db"), Mode::from_bits(0o000))
        .unwrap();

    let again = current.migrate_home(None, false).unwrap();

    world
        .owner
        .set_permissions(&old_dir(&id).join("state.db"), Mode::from_bits(0o700))
        .unwrap();
    assert_eq!(outcome(&again, &id), &Outcome::AlreadyMoved);
    assert_eq!(again.obstacles, []);
    assert_eq!(files(&world, &at("/home/u")), before);
    assert_eq!(world.texts(&current, &id), ["Ship it"]);
}

// ------------------------------------------------------------ obstacles

/// Taking everything in: a list in use, a path under two ids, a link where a
/// list is, a project directory with a name that is no name, one that cannot
/// be read, a registry this build cannot read is the other test's.
#[test]
fn test_every_obstacle_is_named_together_and_nothing_is_changed() {
    let world = World::new();
    let (busy, held) = world.add_held(&world.older("/tree-a"), "In use");
    let twin_a = world.add(&world.older("/tree-b"), "B");
    let free = world.add(&world.older("/tree-c"), "C");
    // The same path under a second id.
    let registry = at(OLD).join("projects/index.yaml");
    let doubled = format!(
        "{}  - project_id: twin-of-b\n    path: /tree-b\n    created_at: 2026-01-01T00:00:00Z\n",
        world.read(&registry)
    );
    world.write(&registry, doubled.as_bytes());
    // A link where a list is.
    world.write(&at("/elsewhere-list"), b"x");
    world
        .owner
        .create_dir_all(&old_dir("linked-id"), Mode::DIR)
        .unwrap();
    world
        .owner
        .symlink_dir(
            &at("/elsewhere-list"),
            &old_dir("linked-id").join("state.db"),
        )
        .unwrap();
    // A name that is no name, holding a list.
    world.write(&at(OLD).join("projects/not a name/state.db"), b"x");
    // A directory that cannot be read.
    world.write(&old_dir("closed-id").join("state.db"), b"x");
    let before = files(&world, &at("/home/u"));
    world
        .owner
        .set_permissions(&old_dir("closed-id"), Mode::from_bits(0o000))
        .unwrap();
    let current = world.current("/tree-a");

    let preview = current.migrate_home(None, true).unwrap();
    let report = current.migrate_home(None, false).unwrap();

    world
        .owner
        .set_permissions(&old_dir("closed-id"), Mode::from_bits(0o700))
        .unwrap();
    for run in [&preview, &report] {
        assert_eq!(
            obstacles(run),
            [
                "task-store-sqlite-held",
                "tasks-lib-migrate-bad-name",
                "tasks-lib-migrate-conflict",
                "tasks-lib-migrate-link",
                "tasks-lib-migrate-unreadable",
            ],
            "all at once"
        );
        assert!(
            matches!(outcome(run, &free), Outcome::Waiting),
            "{:?}",
            outcome(run, &free)
        );
        assert!(matches!(outcome(run, &busy), Outcome::Blocked(_)));
    }
    assert_eq!(files(&world, &at("/home/u")), before, "nothing changed");
    assert_eq!(world.kind(&at(NEW).join("projects")), None, "no new place");
    // The old state goes on working.
    assert_eq!(world.texts(&world.older("/tree-b"), &twin_a), ["B"]);
    block_on(held.close()).unwrap();
}

#[test]
fn test_a_list_in_use_stops_the_move_whole_and_the_run_after_moves_all_with_no_stores_differing() {
    let world = World::new();
    let (busy, held) = world.add_held(&world.older("/tree-a"), "In use");
    let free = world.add(&world.older("/tree-b"), "Free");
    let current = world.current("/tree-a");

    let first = current.migrate_home(None, false).unwrap();
    assert_eq!(obstacles(&first), ["task-store-sqlite-held"]);
    assert_eq!(
        world.kind(&old_dir(&free).join("state.db")),
        Some(Kind::File),
        "the free one too"
    );

    // A taskloom of today, started between, is refused, and starts nothing.
    let mut tasks = current.tasks();
    let refused = block_on(tasks.add(NewTask {
        text: "Into an empty list".to_string(),
        ..NewTask::default()
    }))
    .expect_err("refused");
    assert!(
        format!("{refused:?}").contains("project-registry-not-moved"),
        "{refused:?}"
    );
    block_on(tasks.close()).unwrap();
    assert_eq!(
        world.kind(&at(NEW)),
        None,
        "nothing was made in the new place"
    );

    block_on(held.close()).unwrap();
    let second = current.migrate_home(None, false).unwrap();
    assert_eq!(second.obstacles, []);
    assert_eq!(outcome(&second, &busy), &Outcome::Moved);
    assert_eq!(outcome(&second, &free), &Outcome::Moved);
    assert_eq!(world.texts(&current, &busy), ["In use"]);
    assert_eq!(world.texts(&current, &free), ["Free"]);
}

#[test]
fn test_a_link_for_a_list_or_a_project_or_the_new_place_is_an_obstacle_never_skipped() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    let current = world.current("/tree-a");
    // The project directory is a link.
    world
        .owner
        .rename(&old_dir(&id), &at("/real-project"))
        .unwrap();
    world
        .owner
        .symlink_dir(&at("/real-project"), &old_dir(&id))
        .unwrap();
    assert_eq!(
        obstacles(&current.migrate_home(None, false).unwrap()),
        ["tasks-lib-migrate-link"]
    );
    world.owner.remove_file(&old_dir(&id)).unwrap();
    world
        .owner
        .rename(&at("/real-project"), &old_dir(&id))
        .unwrap();
    // The new place is a link to the old.
    world.owner.create_dir_all(&at(NEW), Mode::DIR).unwrap();
    world
        .owner
        .symlink_dir(&at(OLD).join("projects"), &at(NEW).join("projects"))
        .unwrap();
    assert!(
        obstacles(&current.migrate_home(None, false).unwrap())
            .contains(&"tasks-lib-migrate-new-place-exists".to_string()),
        "something already in the new place"
    );
    assert_eq!(world.kind(&old_dir(&id).join("state.db")), Some(Kind::File));
}

#[test]
fn test_an_older_registry_this_build_cannot_read_is_an_obstacle_and_nothing_moves() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    world.write(
        &at(OLD).join("projects/index.yaml"),
        b"schema_version: 99\nprojects: []\n",
    );
    let before = files(&world, &at("/home/u"));
    let report = world.current("/tree-a").migrate_home(None, false).unwrap();
    assert_eq!(obstacles(&report), ["tidemark-files-migrate"]);
    assert_eq!(files(&world, &at("/home/u")), before);
    assert_eq!(world.kind(&old_dir(&id).join("state.db")), Some(Kind::File));
}

// ------------------------------------------------------------ cut short
//
// After each step the run may be killed. What each step leaves is made by
// taking a finished run apart back to it. The next run takes as the source of
// a list its `state.db` where that is still a file, else the file set aside,
// builds the prepared directory afresh and goes on: only the new place is
// ever valid, so no list can differ between two valid places.

fn finished() -> (World, String, Taskloom) {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    let other = world.add(&world.older("/tree-b"), "Other");
    let current = world.current("/tree-a");
    current.migrate_home(None, false).unwrap();
    let _ = other;
    (world, id, current)
}

fn prepared() -> PathBuf {
    at(NEW).join(".projects.preparing")
}

/// The one rename undone: the new place is the prepared directory again.
fn undo_the_rename(world: &World) {
    world.rename(&at(NEW).join("projects"), &prepared());
}

/// The registry put back as it was: a build of the old kind can resolve
/// projects again.
fn restore_registry(world: &World) {
    let projects = at(OLD).join("projects");
    let aside = world
        .names(&projects)
        .into_iter()
        .find(|n| n.starts_with("index.yaml.moved-"))
        .unwrap();
    world
        .owner
        .remove_dir_all(&projects.join("index.yaml"))
        .unwrap();
    world.rename(&projects.join(aside), &projects.join("index.yaml"));
}

/// A list put back as it was before it was set aside.
fn unaside(world: &World, id: &str) {
    let moved = old_dir(id).join(moved_name(world, id));
    world
        .owner
        .remove_dir_all(&old_dir(id).join("state.db"))
        .unwrap();
    world.rename(&moved, &old_dir(id).join("state.db"));
}

/// Run again: whole, once, in the new place only.
fn finished_again(world: &World, id: &str, current: &Taskloom) {
    let report = current.migrate_home(None, false).unwrap();
    assert_eq!(report.obstacles, [], "{report:?}");
    assert_eq!(world.kind(&at(NEW).join("projects")), Some(Kind::Dir));
    assert_eq!(world.kind(&prepared()), None);
    assert_eq!(world.texts(current, id), ["Ship it"], "lost or doubled");
    {
        assert_eq!(world.kind(&old_dir(id).join("state.db")), Some(Kind::Dir));
        let aside: Vec<String> = world
            .names(&old_dir(id))
            .into_iter()
            .filter(|n| n.starts_with("state.db.moved-"))
            .collect();
        assert_eq!(aside.len(), 1, "one file set aside: {aside:?}");
        let loose: Vec<String> = world
            .names(&old_dir(id))
            .into_iter()
            .filter(|n| n == "state.db-wal" || n == "state.db-shm")
            .collect();
        assert!(loose.is_empty(), "{loose:?}");
    }
    let registry = world.read(&at(NEW).join("projects/index.yaml"));
    assert_eq!(registry.matches(&format!("project_id: {id}")).count(), 1);
}

#[test]
fn test_cut_short_while_preparing_a_partial_directory_and_a_stale_creating_file_are_started_afresh()
{
    let (world, id, current) = finished();
    undo_the_rename(&world);
    unaside(&world, &id);
    // What a kill leaves: half a copy, and the registry's file being created.
    world.write(&prepared().join(&id).join("state.db"), b"half a cop");
    world.write(
        &prepared().join(".index.yaml.creating"),
        b"schema_version: 2\npro",
    );
    finished_again(&world, &id, &current);
}

#[test]
fn test_cut_short_after_some_lists_were_set_aside_the_run_after_takes_each_from_where_it_is() {
    let (world, id, current) = finished();
    undo_the_rename(&world);
    // The other list, put back: it is still a file, set aside by no one.
    let other = world
        .names(&at(OLD).join("projects"))
        .into_iter()
        .find(|n| *n != id && world.kind(&old_dir(n).join("state.db")).is_some())
        .unwrap();
    unaside(&world, &other);
    finished_again(&world, &id, &current);
    assert_eq!(
        world.kind(&old_dir(&other).join("state.db")),
        Some(Kind::Dir)
    );
}

#[test]
fn test_an_old_taskloom_that_writes_to_a_list_not_yet_set_aside_is_in_the_list_that_moves() {
    let (world, id, current) = finished();
    undo_the_rename(&world);
    unaside(&world, &id);
    restore_registry(&world);
    // The killed run had copied it; an old taskloom adds a task before the
    // next run. Only the new place is valid, and it is made from the file as
    // it is now.
    world.add(&world.older("/tree-a"), "Added by an old build");
    let report = current.migrate_home(None, false).unwrap();
    assert_eq!(report.obstacles, []);
    assert_eq!(
        world.texts(&current, &id),
        ["Added by an old build", "Ship it"]
    );
}

#[test]
fn test_cut_short_after_the_file_was_set_aside_before_its_note_the_aside_is_the_source() {
    let (world, id, current) = finished();
    undo_the_rename(&world);
    world
        .owner
        .remove_dir_all(&old_dir(&id).join("state.db"))
        .unwrap();
    world.write(&old_dir(&id).join("state.db-wal"), b"");
    world.write(&old_dir(&id).join("state.db-shm"), b"");
    finished_again(&world, &id, &current);
}

#[test]
fn test_cut_short_before_the_one_rename_the_prepared_directory_is_rebuilt_and_put_in_place() {
    let (world, id, current) = finished();
    undo_the_rename(&world);
    finished_again(&world, &id, &current);
}

#[test]
fn test_an_old_taskloom_that_started_an_empty_list_in_the_gap_is_named_and_nothing_is_decided() {
    let (world, id, current) = finished();
    undo_the_rename(&world);
    world
        .owner
        .remove_dir_all(&old_dir(&id).join("state.db"))
        .unwrap();
    restore_registry(&world);
    // The gap of a kill between the file's setting aside and its note: an old
    // build opened `state.db` and made a list of its own.
    world.add(&world.older("/tree-a"), "In the gap");
    let before = files(&world, &at("/home/u"));
    let report = current.migrate_home(None, false).unwrap();
    assert_eq!(obstacles(&report), ["tasks-lib-migrate-both-lists"]);
    assert_eq!(
        files(&world, &at("/home/u")),
        before,
        "nothing decided or changed"
    );
    assert_eq!(world.kind(&at(NEW).join("projects")), None);
}

// ------------------------------------------------------------ what is beside

#[test]
fn test_what_sits_beside_a_list_that_is_taskloom_s_goes_over_by_copy_and_stays() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    let beside = [
        "state.db.pre-6-20261128T210417.576Z",
        "state.db.pre-crossing",
        "state.db.pre-crossing-wal",
        "state.db.export.jsonl",
        "state.db.digest.jsonl",
    ];
    for name in beside {
        world.write(&old_dir(&id).join(name), name.as_bytes());
    }
    world.write(&old_dir(&id).join("state.db.holder"), b"1\t2\tx");
    let report = world.current("/tree-a").migrate_home(None, false).unwrap();
    assert_eq!(report.projects[0].copied, beside.len());
    for name in beside {
        assert_eq!(world.read(&new_dir(&id).join(name)), name, "copied: {name}");
        assert_eq!(world.read(&old_dir(&id).join(name)), name, "kept: {name}");
    }
    let new_names = world.names(&new_dir(&id));
    for stays in [
        "state.db.holder",
        "state.db.lock",
        "state.db-wal",
        "state.db-shm",
    ] {
        assert!(
            !new_names.iter().any(|n| n == stays),
            "{stays}: {new_names:?}"
        );
    }
}

// ------------------------------------------------------------ not ours

#[test]
fn test_ctxlooms_own_directories_are_never_touched_listed_or_made_over() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    let ctxloom = |path: &str| old_dir(&id).join(path);
    world.write(&ctxloom("sessions/s1/home/note"), b"a session");
    world.write(&ctxloom("locks/s1.lock"), b"");
    world.write(&ctxloom("worktrees/s1/x"), b"a checkout");
    world.write(&old_dir("only-ctxloom").join("sessions/s/home"), b"s");
    world.write(&at(OLD).join("keys/k"), b"key");
    world.write(&at(OLD).join("seal.key"), b"seal");
    let ours = ["sessions", "locks", "worktrees"];
    let theirs = |world: &World| -> BTreeMap<String, Option<Vec<u8>>> {
        let mut found = BTreeMap::new();
        for name in ours {
            found.extend(
                world
                    .snapshot(&old_dir(&id).join(name))
                    .into_iter()
                    .map(|(k, v)| (format!("{name}/{k}"), v)),
            );
        }
        found.extend(world.snapshot(&old_dir("only-ctxloom")));
        found.extend(world.snapshot(&at(OLD).join("keys")));
        found.insert(
            "seal.key".into(),
            Some(world.read(&at(OLD).join("seal.key")).into_bytes()),
        );
        found
    };
    let before = theirs(&world);

    let report = world.current("/tree-a").migrate_home(None, false).unwrap();

    assert_eq!(report.obstacles, []);
    assert_eq!(theirs(&world), before, "not one byte, file or directory");
    assert_eq!(
        report.projects.len(),
        1,
        "{report:?}: only the list is listed"
    );
    assert!(!world
        .names(&new_dir(&id))
        .iter()
        .any(|n| ours.contains(&n.as_str())));
    assert_eq!(world.kind(&new_dir("only-ctxloom")), None);
}

// ------------------------------------------------------------ the old place

#[test]
fn test_with_taskloom_home_still_at_the_older_place_the_move_refuses_naming_it() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    let before = world.snapshot(&at("/home/u"));
    let at_old = world.older("/tree-a");
    let refused = at_old.migrate_home(None, false).unwrap_err();
    assert_eq!(refused.code(), "tasks-lib-migrate-same-place");
    assert!(refused.to_string().contains(OLD), "{refused}");
    assert_eq!(world.snapshot(&at("/home/u")), before);
    assert_eq!(world.texts(&at_old, &id), ["Ship it"]);
}

#[test]
fn test_an_option_names_the_older_directory_when_it_is_another() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    world.rename(&at(OLD), &at("/elsewhere-old"));
    let current = world.current("/tree-a");
    let report = current.migrate_home(None, false).unwrap();
    assert!(
        report.projects.is_empty(),
        "nothing at ~/.ctxloom: {report:?}"
    );
    let report = current
        .migrate_home(Some(&at("/elsewhere-old")), false)
        .unwrap();
    assert_eq!(report.projects.len(), 1);
    assert_eq!(world.texts(&current, &id), ["Ship it"]);
}

#[test]
fn test_a_source_named_that_is_not_there_is_an_error_and_the_default_not_there_is_nothing() {
    let world = World::new();
    let current = world.current("/tree-a");
    let none = current.migrate_home(None, false).unwrap();
    assert_eq!(
        (none.projects, none.obstacles, none.source),
        (vec![], vec![], at(OLD).join("projects")),
        "the default: nothing to move, and where it looked"
    );
    for named in [at("/not/there"), at("/home/u")] {
        let refused = current.migrate_home(Some(&named), false).unwrap_err();
        assert_eq!(refused.code(), "tasks-lib-migrate-no-source", "{named:?}");
    }
    assert_eq!(world.kind(&at(NEW)), None);
}

// ------------------------------------------------------------ their format

#[test]
fn test_lists_of_an_older_format_or_behind_in_their_migrations_are_copied_as_they_are() {
    for (name, bytes) in [("older format", OLDER_FORMAT), ("behind", BEHIND)] {
        let world = World::new();
        let id = "jolly-mute-magma";
        world.write(
            &at(OLD).join("projects/index.yaml"),
            b"schema_version: 2\nprojects: []\n",
        );
        world.write(&old_dir(id).join("state.db"), bytes);
        let current = world.current("/tree-a");

        let report = current.migrate_home(None, false).unwrap();

        assert_eq!(outcome(&report, id), &Outcome::Moved, "{name}");
        assert_eq!(
            world.owner.read(&new_dir(id).join("state.db")).unwrap(),
            bytes,
            "{name}"
        );
        let moved = old_dir(id).join(moved_name(&world, id));
        assert_eq!(
            world.owner.read(&moved).unwrap(),
            bytes,
            "{name}: the old one untouched"
        );
        let backups: Vec<String> = world
            .names(&old_dir(id))
            .into_iter()
            .chain(world.names(&new_dir(id)))
            .filter(|n| n.starts_with("state.db.pre-"))
            .collect();
        assert!(
            backups.is_empty(),
            "{name}: never migrated, so never backed up: {backups:?}"
        );
    }
}

#[test]
fn test_the_report_says_how_each_list_was_checked_so_no_more_is_believed_than_was_done() {
    let world = World::new();
    let current_format = world.add(&world.older("/tree-a"), "Ship it");
    let behind = "jolly-mute-magma";
    world.write(&old_dir(behind).join("state.db"), BEHIND);
    let report = world.current("/tree-a").migrate_home(None, false).unwrap();
    let checked = |id: &str| report.projects.iter().find(|p| p.id == id).unwrap().checked;
    assert_eq!(
        checked(&current_format),
        Some(Check::BytesIntegrityAndExport)
    );
    assert_eq!(checked(behind), Some(Check::BytesAndIntegrity));
}

// ------------------------------------------------------------ the second read

/// The stamp of the file set aside in `id`'s directory.
fn stamp_of(world: &World, id: &str) -> String {
    moved_name(world, id)
        .strip_prefix("state.db.moved-")
        .unwrap()
        .to_string()
}

/// A move taken apart to where a kill leaves it before the one rename, with
/// the log SQLite makes beside a file set aside when something opens it.
fn with_sqlite_log_of_the_aside(world: &World, id: &str) {
    let stamp = stamp_of(world, id);
    for suffix in ["wal", "shm"] {
        world.write(
            &old_dir(id).join(format!("state.db.moved-{stamp}-{suffix}")),
            b"",
        );
    }
}

#[test]
fn test_a_log_sqlite_made_beside_the_file_set_aside_is_never_taken_for_the_list() {
    let (world, id, current) = finished();
    undo_the_rename(&world);
    with_sqlite_log_of_the_aside(&world, &id);
    let report = current.migrate_home(None, false).unwrap();
    assert_eq!(report.obstacles, []);
    assert_eq!(world.texts(&current, &id), ["Ship it"], "not an empty list");
    let project = report.projects.iter().find(|p| p.id == id).unwrap();
    assert!(project.records.unwrap() > 0, "{project:?}");
}

#[test]
fn test_two_interruptions_with_sqlite_opening_the_file_set_aside_between_end_whole() {
    let (world, id, current) = finished();
    undo_the_rename(&world);
    // The first run killed; SQLite opens the file set aside and leaves its
    // log; the second killed while copying (a partial prepared directory);
    // the third finishes.
    with_sqlite_log_of_the_aside(&world, &id);
    world.write(&prepared().join(&id).join("state.db"), b"");
    finished_again(&world, &id, &current);
}

#[test]
fn test_more_than_one_file_set_aside_an_empty_one_and_one_no_whole_database_are_named_obstacles() {
    let (world, id, current) = finished();
    undo_the_rename(&world);
    let aside = old_dir(&id).join(moved_name(&world, &id));
    // Two.
    let second = old_dir(&id).join("state.db.moved-20200101T000000Z");
    world.write(&second, &world.owner.read(&aside).unwrap());
    let before = files(&world, &at("/home/u"));
    let report = current.migrate_home(None, false).unwrap();
    assert_eq!(obstacles(&report), ["tasks-lib-migrate-several-lists"]);
    assert_eq!(files(&world, &at("/home/u")), before);
    world.owner.remove_file(&second).unwrap();
    // One of no bytes, then one that is no database.
    let whole = world.owner.read(&aside).unwrap();
    for bytes in [&b""[..], &b"not a database at all, but not nothing"[..]] {
        world.write(&aside, bytes);
        let report = current.migrate_home(None, false).unwrap();
        assert_eq!(
            obstacles(&report),
            ["tasks-lib-migrate-not-whole"],
            "{bytes:?}"
        );
        assert_eq!(world.kind(&at(NEW).join("projects")), None);
    }
    world.write(&aside, &whole);
    assert_eq!(current.migrate_home(None, false).unwrap().obstacles, []);
    assert_eq!(world.texts(&current, &id), ["Ship it"]);
}

#[test]
fn test_a_list_of_no_bytes_or_with_no_ledger_is_not_moved_as_a_list() {
    for bytes in [&b""[..], &b"junk"[..]] {
        let world = World::new();
        world.write(
            &at(OLD).join("projects/index.yaml"),
            b"schema_version: 2\nprojects: []\n",
        );
        world.write(&old_dir("jolly-mute-magma").join("state.db"), bytes);
        let report = world.current("/tree-a").migrate_home(None, false).unwrap();
        assert_eq!(
            obstacles(&report),
            ["tasks-lib-migrate-not-whole"],
            "{bytes:?}"
        );
        assert_eq!(world.kind(&at(NEW).join("projects")), None);
    }
}

#[test]
fn test_the_report_says_how_many_records_each_list_had_for_every_format() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    world.write(&old_dir("jolly-mute-magma").join("state.db"), OLDER_FORMAT);
    let report = world.current("/tree-a").migrate_home(None, false).unwrap();
    for p in &report.projects {
        assert!(p.records.unwrap() > 0, "{p:?}");
    }
    assert!(report.projects.iter().any(|p| p.id == id));
}

#[test]
fn test_the_advice_for_both_lists_is_followed_literally_and_loses_nothing() {
    let (world, id, current) = finished();
    undo_the_rename(&world);
    world
        .owner
        .remove_dir_all(&old_dir(&id).join("state.db"))
        .unwrap();
    restore_registry(&world);
    // An old build made a list in the gap and was killed with its log full.
    let (_, stray) = world.add_held(&world.older("/tree-a"), "In the gap");
    std::mem::forget(stray);
    assert!(world
        .owner
        .read(&old_dir(&id).join("state.db-wal"))
        .unwrap()
        .is_empty()
        .not());

    let report = current.migrate_home(None, false).unwrap();
    let obstacle = report
        .obstacles
        .iter()
        .find(|o| o.project.as_deref() == Some(&id))
        .unwrap();
    let args: BTreeMap<String, String> = obstacle
        .cause
        .args()
        .iter()
        .map(|(k, v)| match v {
            coded_diagnostic::Arg::Str(text) => (k.to_string(), text.clone()),
            other => (k.to_string(), format!("{other:?}")),
        })
        .collect();
    let message = args["files"].clone();
    for name in [
        "state.db",
        "state.db-wal",
        "state.db-shm",
        "state.db.moved-",
    ] {
        assert!(
            message.contains(name),
            "every file is named: {name} in {message}"
        );
    }
    assert!(
        message.contains("bytes") && message.contains("records"),
        "{message}"
    );

    // The advice: move all three into the directory it names; run again.
    let into = PathBuf::from(&args["move_to"]);
    world.owner.create_dir_all(&into, Mode::DIR).unwrap();
    for name in ["state.db", "state.db-wal", "state.db-shm"] {
        if world.kind(&old_dir(&id).join(name)).is_some() {
            world.rename(&old_dir(&id).join(name), &into.join(name));
        }
    }
    // The note that went in the gap's place is not there: the move makes it.
    let after = current.migrate_home(None, false).unwrap();
    assert_eq!(after.obstacles, [], "{after:?}");
    assert_eq!(
        world.texts(&current, &id),
        ["Ship it"],
        "all records, none of the stray"
    );
}

#[test]
fn test_the_old_registry_is_set_aside_with_a_note_so_an_old_build_fails_everywhere() {
    let world = World::new();
    world.add(&world.older("/tree-a"), "Ship it");
    world.current("/tree-a").migrate_home(None, false).unwrap();
    let registry = at(OLD).join("projects/index.yaml");
    assert_eq!(world.kind(&registry), Some(Kind::Dir), "a note directory");
    assert!(world
        .names(&at(OLD).join("projects"))
        .iter()
        .any(|n| n.starts_with("index.yaml.moved-")));
    // An old build, in a directory without a list, can make nothing.
    let before = files(&world, &at(OLD));
    let mut tasks = world.older("/tree-c").tasks();
    let refused = block_on(tasks.add(NewTask {
        text: "Where nothing was".to_string(),
        ..NewTask::default()
    }))
    .expect_err("refused");
    assert!(!format!("{refused:?}").is_empty());
    block_on(tasks.close()).unwrap();
    assert_eq!(
        files(&world, &at(OLD)),
        before,
        "nothing created or emptied in the old place"
    );
}

#[test]
fn test_a_taskloom_whose_taskloom_home_is_still_the_older_directory_is_refused_by_name_after_the_move(
) {
    let world = World::new();
    world.add(&world.older("/tree-a"), "Ship it");
    world.current("/tree-a").migrate_home(None, false).unwrap();
    let before = files(&world, &at(OLD));
    let mut tasks = world.older("/tree-c").tasks();
    let refused = block_on(tasks.add(NewTask {
        text: "Where nothing was".to_string(),
        ..NewTask::default()
    }))
    .expect_err("refused");
    assert!(
        format!("{refused:?}").contains("project-registry-moved-away"),
        "{refused:?}"
    );
    block_on(tasks.close()).unwrap();
    assert_eq!(files(&world, &at(OLD)), before);
}

#[test]
fn test_a_list_made_in_the_older_place_after_the_move_is_named_with_the_way_to_carry_it_over() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    let current = world.current("/tree-a");
    current.migrate_home(None, false).unwrap();
    // A stray list where the note is.
    let state = old_dir(&id).join("state.db");
    world.owner.remove_dir_all(&state).unwrap();
    world.write(&state, b"x");
    let report = current.migrate_home(None, false).unwrap();
    assert_eq!(obstacles(&report), ["tasks-lib-migrate-stray-list"]);
    let said = report.obstacles[0].cause.to_string();
    assert!(said.contains(&state.display().to_string()), "{said}");
}

#[test]
fn test_what_is_left_of_a_list_without_a_list_is_named_not_skipped() {
    // Backups and no list.
    let world = World::new();
    world.write(
        &old_dir("jolly-mute-magma").join("state.db.pre-5-20261101T020958.150Z"),
        b"x",
    );
    let report = world.current("/tree-a").migrate_home(None, false).unwrap();
    assert_eq!(obstacles(&report), ["tasks-lib-migrate-no-list"]);
    // A note and no file set aside.
    let world = World::new();
    world
        .owner
        .create_dir_all(&old_dir("jolly-mute-magma").join("state.db"), Mode::DIR)
        .unwrap();
    let report = world.current("/tree-a").migrate_home(None, false).unwrap();
    assert_eq!(obstacles(&report), ["tasks-lib-migrate-no-list"]);
    // A file set aside that is a link.
    let (world, id, current) = finished();
    undo_the_rename(&world);
    let aside = old_dir(&id).join(moved_name(&world, &id));
    world.rename(&aside, &at("/the-real-aside"));
    world
        .owner
        .symlink_dir(&at("/the-real-aside"), &aside)
        .unwrap();
    assert_eq!(
        obstacles(&current.migrate_home(None, false).unwrap()),
        ["tasks-lib-migrate-link"]
    );
}

#[test]
fn test_the_answer_names_the_source_it_looked_in_even_when_it_is_not_there() {
    let world = World::new();
    let report = world.current("/tree-a").migrate_home(None, false).unwrap();
    assert_eq!(report.source, at(OLD).join("projects"));
}

// ------------------------------------------------------------ the third read

/// The registry as the interrupted gap leaves it: `index.yaml` is gone and
/// its set-aside file is there, no note yet.
fn registry_gap(world: &World) -> (PathBuf, PathBuf) {
    restore_registry(world);
    let projects = at(OLD).join("projects");
    let file = projects.join("index.yaml");
    let aside = projects.join("index.yaml.moved-20261230T000000Z");
    world.rename(&file, &aside);
    (file, aside)
}

#[test]
fn test_two_registries_where_the_new_one_adds_nothing_the_move_goes_on_by_itself() {
    let (world, id, current) = finished();
    undo_the_rename(&world);
    let (file, _) = registry_gap(&world);
    // An old build, in the gap, made a registry and registered nothing the
    // set-aside one lacks: a subset (here: an empty one).
    world.write(&file, b"schema_version: 2\nprojects: []\n");
    let report = current.migrate_home(None, false).unwrap();
    assert_eq!(report.obstacles, [], "{report:?}");
    assert_eq!(world.texts(&current, &id), ["Ship it"]);
    let registry = world.read(&at(NEW).join("projects/index.yaml"));
    assert!(
        registry.contains(&format!("project_id: {id}")),
        "{registry}"
    );
    // The stray is kept, under a name that is no registry's.
    assert!(world
        .names(&at(OLD).join("projects"))
        .iter()
        .any(|n| n.starts_with("index.yaml.stray-")));
    assert_eq!(
        world.kind(&file),
        Some(Kind::Dir),
        "the note is in its place"
    );
}

#[test]
fn test_two_registries_that_differ_name_the_entries_and_the_advice_is_followed_literally() {
    let (world, id, current) = finished();
    undo_the_rename(&world);
    let (file, _) = registry_gap(&world);
    // An old build, in the gap, made a registry of its own and registered a
    // new directory in it.
    let stray = "schema_version: 2\nprojects:\n  - project_id: made-in-the-gap\n    path: /tree-c\n    created_at: 2026-12-30T00:00:00Z\n";
    world.write(&file, stray.as_bytes());
    let before = files(&world, &at("/home/u"));

    let report = current.migrate_home(None, false).unwrap();

    assert_eq!(obstacles(&report), ["tasks-lib-migrate-both-registries"]);
    assert_eq!(
        files(&world, &at("/home/u")),
        before,
        "nothing decided or changed"
    );
    let cause = &report.obstacles[0].cause;
    let args: BTreeMap<String, String> = cause
        .args()
        .iter()
        .map(|(k, v)| match v {
            coded_diagnostic::Arg::Str(text) => (k.to_string(), text.clone()),
            other => (k.to_string(), format!("{other:?}")),
        })
        .collect();
    let said = cause.to_string();
    assert!(args["file"].ends_with("index.yaml"), "{args:?}");
    assert!(args["aside"].contains("index.yaml.moved-"), "{args:?}");
    assert!(args["differing"].contains("made-in-the-gap"), "{args:?}");
    assert!(
        !said.contains("state.db"),
        "the registry's own words: {said}"
    );

    // The advice: move the new index.yaml into the directory it names, run
    // again; the set-aside registry is the one that goes over.
    let into = PathBuf::from(&args["move_to"]);
    world.owner.create_dir_all(&into, Mode::DIR).unwrap();
    world.rename(&file, &into.join("index.yaml"));
    let after = current.migrate_home(None, false).unwrap();
    assert_eq!(after.obstacles, [], "{after:?}");
    assert_eq!(world.texts(&current, &id), ["Ship it"]);
    let registry = world.read(&at(NEW).join("projects/index.yaml"));
    assert!(
        registry.contains(&format!("project_id: {id}")) && !registry.contains("made-in-the-gap")
    );
}

#[test]
fn test_lists_with_no_registry_at_all_are_an_obstacle_by_name_never_nothing_registered() {
    let world = World::new();
    world.write(&old_dir("jolly-mute-magma").join("state.db"), BEHIND);
    let report = world.current("/tree-a").migrate_home(None, false).unwrap();
    assert_eq!(obstacles(&report), ["tasks-lib-migrate-no-registry"]);
    assert_eq!(world.kind(&at(NEW).join("projects")), None);
    let preview = world.current("/tree-a").migrate_home(None, true).unwrap();
    assert_eq!(obstacles(&preview), ["tasks-lib-migrate-no-registry"]);
}

#[test]
fn test_the_report_counts_tasks_beside_records_where_the_build_can_read_the_list() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    let report = world.current("/tree-a").migrate_home(None, false).unwrap();
    let project = report.projects.iter().find(|p| p.id == id).unwrap();
    assert_eq!(project.tasks, Some(1));
    assert!(
        project.records.unwrap() > project.tasks.unwrap(),
        "rows are not tasks"
    );
}
