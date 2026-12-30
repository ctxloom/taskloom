//! Moving the lists and the registry from the older directory (`~/.ctxloom`)
//! into taskloom's own (`~/.taskloom`), over real SQLite stores on a
//! filesystem of the test's own: the older lists are written by a `Taskloom`
//! whose data directory is the older one, which is that layout
//! (`~/.ctxloom/projects/<id>/state.db`).
//!
//! A run cut short after any step is shown by the files that step leaves: a
//! finished run is taken apart back to that step, and the next run finishes
//! it with no list lost or doubled.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};

use coded_diagnostic::Diagnostic;
use file_system::{Fs, Kind, Rooted};
use os::Mode;
use tasks_application::{ListQuery, NewTask, TaskService};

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

fn refusal_code(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Refused(report) => report.code().to_string(),
        other => panic!("not refused: {other:?}"),
    }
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
fn test_a_list_moves_with_its_tasks_and_the_old_path_is_a_directory_naming_the_new() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    let current = world.current("/tree-a");

    let report = current.migrate_home(None, false).expect("migrates");

    assert_eq!(outcome(&report, &id), &Outcome::Moved);
    assert_eq!(world.texts(&current, &id), ["Ship it"]);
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
    let moved = old_dir(&id).join(moved_name(&world, &id));
    assert_eq!(world.kind(&moved), Some(Kind::File), "the old file is kept");
    assert_eq!(
        world.kind(&old_dir(&id).join("state.db-wal")),
        None,
        "its log and shared memory went aside with it"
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
fn test_commits_still_in_the_log_of_a_list_are_in_the_move() {
    let world = World::new();
    let (id, held) = world.add_held(&world.older("/tree-a"), "In the log");
    // Not closed: its log holds the commit, and the lock is held.
    let refused = world.current("/tree-a").migrate_home(None, false).unwrap();
    assert_eq!(
        refusal_code(outcome(&refused, &id)),
        "task-store-sqlite-held"
    );
    block_on(held.close()).unwrap();
    let current = world.current("/tree-a");
    assert_eq!(current.migrate_home(None, false).unwrap().projects.len(), 1);
    assert_eq!(world.texts(&current, &id), ["In the log"]);
}

#[test]
fn test_the_registry_goes_over_with_its_entries_times_and_old_names() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    let older_registry = at(OLD).join("projects/index.yaml");
    let text = world.read(&older_registry);
    let aliased = format!("{text}aliases:\n  old-name: {id}\n");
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
    assert_eq!(
        world.read(&older_registry),
        aliased,
        "the older registry is left as it was"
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
fn test_a_list_in_use_is_refused_and_named_and_the_others_go_on() {
    let world = World::new();
    let (busy, held) = world.add_held(&world.older("/tree-a"), "In use");
    let free = world.add(&world.older("/tree-b"), "Free");
    let current = world.current("/tree-a");

    let preview = current.migrate_home(None, true).unwrap();
    assert_eq!(
        refusal_code(outcome(&preview, &busy)),
        "task-store-sqlite-held"
    );
    assert_eq!(outcome(&preview, &free), &Outcome::WouldMove);

    let report = current.migrate_home(None, false).unwrap();
    assert_eq!(
        refusal_code(outcome(&report, &busy)),
        "task-store-sqlite-held"
    );
    assert_eq!(outcome(&report, &free), &Outcome::Moved);
    assert_eq!(
        world.kind(&old_dir(&busy).join("state.db")),
        Some(Kind::File),
        "the list in use is where it was"
    );
    assert!(
        world.kind(&new_dir(&busy).join("state.db")).is_none(),
        "and has no copy"
    );
    assert_eq!(world.texts(&current, &free), ["Free"]);

    block_on(held.close()).unwrap();
    let again = current.migrate_home(None, false).unwrap();
    assert_eq!(outcome(&again, &busy), &Outcome::Moved, "moved once free");
    assert_eq!(outcome(&again, &free), &Outcome::AlreadyMoved);
    assert_eq!(world.texts(&current, &busy), ["In use"]);
}

#[test]
fn test_a_path_under_two_ids_is_named_and_decided_for_neither_while_their_lists_move() {
    let world = World::new();
    let a = world.add(&world.older("/tree-a"), "A");
    // The same path registered for a second project of the older registry.
    let registry = at(OLD).join("projects/index.yaml");
    let text = world.read(&registry);
    let twin = "twin-of-a-project";
    let doubled = format!(
        "{text}  - project_id: {twin}\n    path: /tree-a\n    created_at: 2026-01-01T00:00:00Z\n"
    );
    world.write(&registry, doubled.as_bytes());
    world.write(&old_dir(twin).join("state.db.pre-embedded"), b"x");

    let report = world.current("/tree-a").migrate_home(None, false).unwrap();

    assert_eq!(report.conflicts.len(), 1);
    assert_eq!(report.conflicts[0].path, "/tree-a");
    let mut ids = vec![a.clone(), twin.to_string()];
    ids.sort();
    assert_eq!(report.conflicts[0].ids, ids);
    assert_eq!(report.entries, 0, "neither entry is registered");
    assert_eq!(
        outcome(&report, &a),
        &Outcome::Moved,
        "the list moves all the same"
    );
}

#[test]
fn test_a_second_run_changes_nothing_and_says_so() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    let current = world.current("/tree-a");
    current.migrate_home(None, false).unwrap();
    let before = world.snapshot(&at("/home/u"));

    let again = current.migrate_home(None, false).unwrap();

    assert_eq!(outcome(&again, &id), &Outcome::AlreadyMoved);
    assert_eq!((again.entries, again.aliases), (0, 0));
    let after = world.snapshot(&at("/home/u"));
    let changed: Vec<_> = after
        .iter()
        .filter(|(name, bytes)| before.get(*name) != Some(bytes))
        .map(|(name, _)| name.clone())
        .collect();
    // Only the locks' records may differ: the files of a lock held and let go.
    assert!(
        changed
            .iter()
            .all(|n| n.ends_with(".lock") || n.ends_with(".holder")),
        "{changed:?}"
    );
    assert_eq!(world.texts(&current, &id), ["Ship it"]);
}

// ------------------------------------------------------------ cut short
//
// After each step of one list's move the run may end. What each step leaves
// is made by taking a finished run apart back to it; the next run finishes
// it, the list once in the new directory and once in the registry.

/// A finished move of one list, its project id, and the world.
fn finished() -> (World, String, Taskloom) {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    world.add(&world.older("/tree-b"), "Other");
    let current = world.current("/tree-a");
    current.migrate_home(None, false).unwrap();
    (world, id, current)
}

/// The run again: the list is whole, once, and the old place is a note.
fn finished_again(world: &World, id: &str, current: &Taskloom) {
    let report = current.migrate_home(None, false).unwrap();
    assert!(
        !report
            .projects
            .iter()
            .any(|p| matches!(p.outcome, Outcome::Refused(_))),
        "{report:?}"
    );
    assert_eq!(world.texts(current, id), ["Ship it"], "lost or doubled");
    assert_eq!(world.kind(&old_dir(id).join("state.db")), Some(Kind::Dir));
    assert!(world
        .read(&old_dir(id).join("state.db/README.txt"))
        .contains("moved"));
    let moved: Vec<String> = world
        .names(&old_dir(id))
        .into_iter()
        .filter(|n| n.starts_with("state.db.moved-"))
        .collect();
    assert_eq!(moved.len(), 1, "one file set aside: {moved:?}");
    let loose: Vec<String> = world
        .names(&old_dir(id))
        .into_iter()
        .filter(|n| n == "state.db-wal" || n == "state.db-shm")
        .collect();
    assert!(
        loose.is_empty(),
        "no log or shared memory left behind: {loose:?}"
    );
    let registry = world.read(&at(NEW).join("projects/index.yaml"));
    assert_eq!(registry.matches(&format!("project_id: {id}")).count(), 1);
    assert_eq!(
        world
            .names(&new_dir(id))
            .iter()
            .filter(|n| n.as_str() == "state.db")
            .count(),
        1
    );
    assert!(
        !world
            .names(&new_dir(id))
            .iter()
            .any(|n| n.contains("moving") || n.contains("copying")),
        "{:?}",
        world.names(&new_dir(id))
    );
}

/// Undo the old place's tombstone: its directory away, the file back.
fn untombstone(world: &World, id: &str) {
    let moved = old_dir(id).join(moved_name(world, id));
    world
        .owner
        .remove_dir_all(&old_dir(id).join("state.db"))
        .unwrap();
    world.rename(&moved, &old_dir(id).join("state.db"));
}

#[test]
fn test_cut_short_while_copying_a_stale_partial_copy_is_replaced() {
    let (world, id, current) = finished();
    untombstone(&world, &id);
    world
        .owner
        .remove_file(&new_dir(&id).join("state.db"))
        .unwrap();
    world.write(&new_dir(&id).join("state.db.moving"), b"half a cop");
    finished_again(&world, &id, &current);
}

#[test]
fn test_cut_short_after_the_copy_was_made_whole_but_before_it_was_put_in_place() {
    let (world, id, current) = finished();
    untombstone(&world, &id);
    world.rename(
        &new_dir(&id).join("state.db"),
        &new_dir(&id).join("state.db.moving"),
    );
    finished_again(&world, &id, &current);
}

#[test]
fn test_cut_short_after_the_copy_was_put_in_place_but_before_the_old_was_set_aside() {
    let (world, id, current) = finished();
    untombstone(&world, &id);
    let report = current.migrate_home(None, false).unwrap();
    assert_eq!(outcome(&report, &id), &Outcome::Tombstoned);
    finished_again(&world, &id, &current);
}

#[test]
fn test_cut_short_after_the_old_file_was_set_aside_but_before_its_directory_was_made() {
    let (world, id, current) = finished();
    world
        .owner
        .remove_dir_all(&old_dir(&id).join("state.db"))
        .unwrap();
    // Its log and shared memory were not yet set aside either.
    world.write(&old_dir(&id).join("state.db-wal"), b"");
    world.write(&old_dir(&id).join("state.db-shm"), b"");
    let report = current.migrate_home(None, false).unwrap();
    assert_eq!(outcome(&report, &id), &Outcome::Completed);
    finished_again(&world, &id, &current);
}

#[test]
fn test_cut_short_after_the_directory_was_made_but_before_its_note_was_written() {
    let (world, id, current) = finished();
    world
        .owner
        .remove_file(&old_dir(&id).join("state.db/README.txt"))
        .unwrap();
    let report = current.migrate_home(None, false).unwrap();
    assert_eq!(outcome(&report, &id), &Outcome::Completed);
    finished_again(&world, &id, &current);
}

#[test]
fn test_cut_short_before_the_registry_was_written_the_run_after_registers() {
    let (world, id, current) = finished();
    world
        .owner
        .remove_file(&at(NEW).join("projects/index.yaml"))
        .unwrap();
    let report = current.migrate_home(None, false).unwrap();
    assert_eq!(report.entries, 2, "both projects");
    assert_eq!(outcome(&report, &id), &Outcome::AlreadyMoved);
    finished_again(&world, &id, &current);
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
    // A second run copies nothing again and leaves what is there.
    world.write(&new_dir(&id).join("state.db.export.jsonl"), b"newer");
    let again = world.current("/tree-a").migrate_home(None, false).unwrap();
    assert_eq!(again.projects[0].copied, 0);
    assert_eq!(
        world.read(&new_dir(&id).join("state.db.export.jsonl")),
        "newer"
    );
}

#[test]
fn test_cut_short_while_copying_a_file_beside_the_list_a_stale_partial_one_is_replaced() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    let name = "state.db.pre-6-20261128T210417.576Z";
    world.write(&old_dir(&id).join(name), b"the whole backup");
    let current = world.current("/tree-a");
    current.migrate_home(None, false).unwrap();
    world.owner.remove_file(&new_dir(&id).join(name)).unwrap();
    world.write(&new_dir(&id).join(format!("{name}.copying")), b"the who");
    let report = current.migrate_home(None, false).unwrap();
    assert_eq!(report.projects[0].copied, 1);
    assert_eq!(world.read(&new_dir(&id).join(name)), "the whole backup");
    assert!(!world
        .names(&new_dir(&id))
        .iter()
        .any(|n| n.ends_with(".copying")));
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
    // A project ctxloom keeps and taskloom has no list for, and what sits in
    // the older directory itself.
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
    assert_eq!(
        world.kind(&new_dir("only-ctxloom")),
        None,
        "no directory made for it"
    );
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
    assert_eq!(world.snapshot(&at("/home/u")), before, "nothing changed");
    assert_eq!(world.texts(&at_old, &id), ["Ship it"]);
}

#[test]
fn test_an_option_names_the_older_directory_when_it_is_another() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    // The older place is somewhere else: copy the directory there.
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
fn test_with_no_older_directory_there_is_nothing_to_move_and_nothing_is_made() {
    let world = World::new();
    let report = world.current("/tree-a").migrate_home(None, false).unwrap();
    assert_eq!(report, HomeMigration::default());
    assert_eq!(world.kind(&at(NEW)), None);
}

#[test]
fn test_an_older_registry_this_build_cannot_read_stops_the_run_before_any_list_moves() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Ship it");
    world.write(
        &at(OLD).join("projects/index.yaml"),
        b"schema_version: 99\nprojects: []\n",
    );
    let before = world.snapshot(&at("/home/u"));
    let refused = world
        .current("/tree-a")
        .migrate_home(None, false)
        .unwrap_err();
    assert_eq!(refused.code(), "tidemark-files-migrate");
    let after = world.snapshot(&at("/home/u"));
    let files = |all: &BTreeMap<String, Option<Vec<u8>>>| {
        all.iter()
            .filter(|(k, v)| v.is_some() && !k.ends_with(".lock"))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(files(&after), files(&before), "no file made or changed");
    assert_eq!(world.kind(&old_dir(&id).join("state.db")), Some(Kind::File));
}

// ------------------------------------------------------------ their format

#[test]
fn test_lists_of_an_older_format_or_behind_in_their_migrations_are_copied_as_they_are() {
    for (name, bytes) in [("older format", OLDER_FORMAT), ("behind", BEHIND)] {
        let world = World::new();
        let id = "jolly-mute-magma";
        world.write(&old_dir(id).join("state.db"), bytes);
        let current = world.current("/tree-a");

        let report = current.migrate_home(None, false).unwrap();

        assert_eq!(outcome(&report, id), &Outcome::Moved, "{name}");
        assert_eq!(
            world.owner.read(&new_dir(id).join("state.db")).unwrap(),
            bytes,
            "{name}: byte for byte"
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
fn test_two_different_lists_for_one_project_are_named_and_neither_is_changed() {
    let world = World::new();
    let id = world.add(&world.older("/tree-a"), "Old one");
    let current = world.current("/tree-a");
    // Another list at the new place, as if a taskloom of today had started one.
    world.write(&new_dir(&id).join("state.db"), BEHIND);
    let new_before = world.owner.read(&new_dir(&id).join("state.db")).unwrap();

    let report = current.migrate_home(None, false).unwrap();

    assert_eq!(
        refusal_code(outcome(&report, &id)),
        "tasks-lib-migrate-stores-differ"
    );
    assert_eq!(world.kind(&old_dir(&id).join("state.db")), Some(Kind::File));
    assert_eq!(
        world.owner.read(&new_dir(&id).join("state.db")).unwrap(),
        new_before
    );
    assert!(!world
        .names(&new_dir(&id))
        .iter()
        .any(|n| n.contains("moving")));
}

// ------------------------------------------------------------ not before the move

#[test]
fn test_a_list_refused_for_use_and_moved_the_next_run_never_meets_stores_differ() {
    let world = World::new();
    let (busy, held) = world.add_held(&world.older("/tree-a"), "In use");
    world.add(&world.older("/tree-b"), "Free");
    let current = world.current("/tree-a");

    let first = current.migrate_home(None, false).unwrap();
    assert_eq!(
        refusal_code(outcome(&first, &busy)),
        "task-store-sqlite-held"
    );

    // A taskloom of today, started before the second run, in the busy
    // project's tree: its list is still unmoved, so it is refused, and
    // starts no list in the new place.
    let mut tasks = current.tasks();
    let refused = block_on(tasks.add(NewTask {
        text: "Into an empty list".to_string(),
        ..NewTask::default()
    }))
    .expect_err("refused");
    assert!(
        format!("{refused:?}").contains("project-registry-list-not-moved"),
        "{refused:?}"
    );
    block_on(tasks.close()).unwrap();
    assert_eq!(
        world.kind(&new_dir(&busy).join("state.db")),
        None,
        "no list there"
    );

    block_on(held.close()).unwrap();
    let second = current.migrate_home(None, false).unwrap();
    assert_eq!(outcome(&second, &busy), &Outcome::Moved, "{second:?}");
    assert_eq!(world.texts(&current, &busy), ["In use"]);
}

#[test]
fn test_a_registry_with_nothing_in_it_still_leaves_one_in_the_new_place() {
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

// ------------------------------------------------------------ what was checked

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
    assert_eq!(
        checked(behind),
        Some(Check::BytesAndIntegrity),
        "its ledger is not this build's: it cannot be exported, so not compared so"
    );
}
