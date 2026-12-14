//! The merge, over angzarr-ports' in-memory stores (the target's, and the
//! source's under its own project id), run through the kernel as the binary
//! runs it over SQLite.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};

use angzarr_embedded::angzarr_ports::memory::MemoryStore;
use angzarr_embedded::v1::{CommandBook, Uuid};
use angzarr_embedded::{CommandBookExt, EventStore, Kernel, Sampled, Stream, StreamRef};
use coded_diagnostic::{Diagnostic, Report};
use ports::{Project, ProjectIdentity, Timestamp};
use tasks::{
    AddTask, EditText, RemovalReason, RemoveTask, Retag, SetStatus, TaskAggregate, TaskCommand,
    TaskState,
};

use super::{command_of, instant_of, is_path, judge, page_command_id};
use crate::fakes::{ready, FakeClock, FakeDelay, FakeNames, FakeStores};
use crate::{task_cover, AppError, MergeRequest, MergeService, Merging, Outcome, Service, Tag};

const TARGET: &str = "jolly-mute-magma";
const SOURCE: &str = "brisk-tall-oak";
const HARP: &str = "swift-amber";

fn at(seconds: i64) -> Timestamp {
    Timestamp {
        seconds: 1_770_000_000 + seconds,
        nanos: 0,
    }
}

fn tag(spelled: &str) -> Tag {
    crate::parse_tag(spelled).unwrap().unwrap()
}

// ------------------------------------------------------------ the world

/// The target, bound to the work root; the source, by its id.
struct Identity;

fn project(id: &str) -> Project {
    Project {
        id: id.to_string(),
        root: None,
        store: PathBuf::from(format!("/home/.ctxloom/projects/{id}/state.db")),
        legacy_dissent: None,
    }
}

impl ProjectIdentity for Identity {
    fn for_write(&mut self, pinned: Option<&str>) -> Result<Project, Report> {
        Ok(project(pinned.unwrap_or(TARGET)))
    }

    fn for_read(&mut self, pinned: Option<&str>) -> Result<Option<Project>, Report> {
        Ok(Some(project(pinned.unwrap_or(TARGET))))
    }

    fn every_project(&mut self) -> Result<Vec<Project>, Report> {
        Ok(Vec::new())
    }

    fn rootless_directory(&mut self) -> Result<Option<String>, Report> {
        Ok(None)
    }
}

type World = Service<Identity, FakeStores, FakeNames, FakeClock, FakeDelay>;

fn world() -> World {
    let mut stores = FakeStores::default();
    stores
        .others
        .insert(SOURCE.to_string(), crate::fakes::Flaky::default());
    Service::new(
        Identity,
        stores,
        FakeNames::default(),
        FakeClock::default(),
        FakeDelay::default(),
    )
}

fn source(world: &World) -> &MemoryStore {
    world.stores.others[SOURCE].inner()
}

fn target(world: &World) -> &MemoryStore {
    world.stores.store.inner()
}

/// `command` to `harp`'s stream in `store`, recorded at `second`, each under
/// an id of its own.
fn run(store: &MemoryStore, harp: &str, command: impl Into<TaskCommand>, second: i64) {
    static IDS: AtomicU8 = AtomicU8::new(1);
    let command: TaskCommand = command.into();
    let sampled = Sampled {
        now: at(second),
        command_id: Uuid::from_bytes([IDS.fetch_add(1, Ordering::Relaxed); 16]),
    };
    let registry = crate::registry();
    ready(
        Kernel::new(&registry)
            .on_retryable(kernel_runner::KERNEL_RETRY)
            .handle::<TaskAggregate, _>(
                store,
                CommandBook::command_of(task_cover(harp), &command),
                &sampled,
            ),
    )
    .unwrap_or_else(|failure| panic!("{failure:?}"));
}

fn add(store: &MemoryStore, harp: &str, text: &str, second: i64) {
    let add = AddTask {
        harp_id: harp.to_string(),
        text: text.to_string(),
        status: None,
        trigger: None,
        tags: Vec::new(),
        origin_session: Some("calm-otter".to_string()),
        defers: "Deferred".to_string(),
        blocks: "Blocked".to_string(),
        initial: "To Do".to_string(),
    };
    run(store, harp, add, second);
}

fn set_status(store: &MemoryStore, harp: &str, status: &str, second: i64) {
    let set = SetStatus {
        status: Some(status.to_string()),
        trigger: None,
        defers: "Deferred".to_string(),
        blocks: "Blocked".to_string(),
        initial: "To Do".to_string(),
    };
    run(store, harp, set, second);
}

fn defer(store: &MemoryStore, harp: &str, trigger: &str, second: i64) {
    let set = SetStatus {
        status: None,
        trigger: Some(trigger.to_string()),
        defers: "Deferred".to_string(),
        blocks: "Blocked".to_string(),
        initial: "To Do".to_string(),
    };
    run(store, harp, set, second);
}

fn edit(store: &MemoryStore, harp: &str, text: &str, second: i64) {
    run(
        store,
        harp,
        EditText {
            text: text.to_string(),
        },
        second,
    );
}

fn retag(store: &MemoryStore, harp: &str, add: &[&str], remove: &[&str], second: i64) {
    let retag = Retag {
        add: add.iter().map(|t| tag(t)).collect(),
        remove: remove.iter().map(|t| tag(t)).collect(),
    };
    run(store, harp, retag, second);
}

/// The task `harp` as `store`'s stream folds it, and how many pages it has.
fn task(store: &MemoryStore, harp: &str) -> Option<(TaskState, usize)> {
    let cover = task_cover(harp);
    let stream = StreamRef::try_from(&cover).unwrap();
    let slice = ready(store.read(stream, 0, None)).unwrap();
    if slice.pages.is_empty() {
        return None;
    }
    let folded = ready(Stream::<TaskAggregate>::replay(
        cover,
        &slice.pages,
        &crate::registry(),
    ))
    .unwrap();
    Some((folded.state().state().clone(), slice.pages.len()))
}

fn merge(world: &mut World, apply: bool) -> Merging {
    ready(world.merge(MergeRequest {
        project: None,
        source: SOURCE.to_string(),
        apply,
    }))
    .unwrap()
}

fn outcomes(merging: &Merging) -> Vec<(&str, Outcome)> {
    merging
        .tasks
        .iter()
        .map(|t| (t.harp_id.as_str(), t.outcome))
        .collect()
}

// ------------------------------------------------------------ the table

fn state(status: &str, trigger: &str, prior: &str) -> TaskState {
    TaskState {
        harp_id: HARP.to_string(),
        text: "Write".to_string(),
        status: status.to_string(),
        trigger: trigger.to_string(),
        prior_status: prior.to_string(),
        origin_session: "calm-otter".to_string(),
        created_at: at(0),
        status_set_at: at(0),
        ..TaskState::default()
    }
}

#[test]
fn test_an_add_maps_to_an_add_with_its_session_and_a_deferred_one_to_a_trigger() {
    let TaskCommand::AddTask(add) = command_of(None, &state("To Do", "", "")) else {
        panic!("an add")
    };
    assert_eq!(add.status.as_deref(), Some("To Do"));
    assert_eq!(add.trigger, None);
    assert_eq!(add.origin_session.as_deref(), Some("calm-otter"));

    let TaskCommand::AddTask(deferred) =
        command_of(None, &state("Deferred", "when it ships", "In Progress"))
    else {
        panic!("an add")
    };
    assert_eq!(deferred.status.as_deref(), Some("Deferred"));
    assert_eq!(deferred.trigger.as_deref(), Some("when it ships"));
    assert_eq!(deferred.initial, "In Progress", "and what it returns to");

    let mut bare = state("To Do", "", "");
    bare.origin_session.clear();
    let TaskCommand::AddTask(bare) = command_of(None, &bare) else {
        panic!("an add")
    };
    assert_eq!(bare.origin_session, None, "an empty session is left out");
}

#[test]
fn test_a_status_page_maps_to_a_status_a_deferral_to_a_trigger_and_a_revival_to_the_status() {
    let todo = state("To Do", "", "");
    let done = state("Done", "", "");
    let TaskCommand::SetStatus(set) = command_of(Some(&todo), &done) else {
        panic!("a status")
    };
    assert_eq!((set.status.as_deref(), set.trigger), (Some("Done"), None));

    let deferred = state("Deferred", "later", "To Do");
    let TaskCommand::SetStatus(set) = command_of(Some(&todo), &deferred) else {
        panic!("a status")
    };
    assert_eq!(
        (set.status, set.trigger.as_deref()),
        (Some("Deferred".to_string()), Some("later")),
        "a parked status is given with its trigger"
    );

    let blocked = state("Blocked", "the review", "To Do");
    let TaskCommand::SetStatus(set) = command_of(Some(&todo), &blocked) else {
        panic!("a status")
    };
    assert_eq!(
        (set.status.as_deref(), set.trigger.as_deref()),
        (Some("Blocked"), Some("the review")),
        "a blocker keeps Blocked, never Deferred"
    );

    let TaskCommand::SetStatus(set) = command_of(Some(&deferred), &todo) else {
        panic!("a status")
    };
    assert_eq!(
        (set.status.as_deref(), set.trigger),
        (Some("To Do"), None),
        "another status clears the trigger"
    );
}

#[test]
fn test_a_text_a_tag_and_a_removal_page_map_to_their_commands() {
    let before = state("To Do", "", "");
    let mut edited = before.clone();
    edited.text = "Rewritten".to_string();
    let TaskCommand::EditText(edit) = command_of(Some(&before), &edited) else {
        panic!("an edit")
    };
    assert_eq!(edit.text, "Rewritten");

    let TaskCommand::EditText(same) = command_of(Some(&before), &before) else {
        panic!("a page that changes nothing is an edit to the text it has")
    };
    assert_eq!(same.text, "Write");

    let mut tagged = before.clone();
    tagged.tags = vec![tag("area:cli"), tag("urgent")];
    let TaskCommand::Retag(retag) = command_of(Some(&before), &tagged) else {
        panic!("a retag")
    };
    assert_eq!((retag.add.len(), retag.remove.len()), (2, 0));
    let TaskCommand::Retag(retag) = command_of(Some(&tagged), &before) else {
        panic!("a retag")
    };
    assert_eq!((retag.add.len(), retag.remove.len()), (0, 2));

    let mut removed = before.clone();
    removed.removed = true;
    let TaskCommand::RemoveTask(remove) = command_of(Some(&before), &removed) else {
        panic!("a removal")
    };
    assert_eq!(remove.reason, RemovalReason::Removed);
}

#[test]
fn test_a_page_is_replayed_at_its_tasks_own_instant_where_that_is_what_it_set() {
    let page = angzarr_embedded::v1::EventPage {
        meta: Some(angzarr_embedded::v1::EventMeta {
            recorded_at: Some(at(500)),
            ..angzarr_embedded::v1::EventMeta::default()
        }),
        ..angzarr_embedded::v1::EventPage::default()
    };
    // A page written before the instant rulings carries its own `at`, which
    // the folded task holds as its created time: the add replays at it.
    let mut legacy = state("To Do", "", "");
    legacy.created_at = at(100);
    legacy.status_set_at = at(100);
    assert_eq!(
        instant_of(&page, None, &legacy, Timestamp::default()),
        at(100)
    );
    // A text page replays at its recorded instant.
    let mut edited = legacy.clone();
    edited.text = "x".to_string();
    assert_eq!(
        instant_of(&page, Some(&legacy), &edited, Timestamp::default()),
        at(500)
    );
    // And never before the page before.
    assert_eq!(instant_of(&page, None, &legacy, at(900)), at(900));
}

#[test]
fn test_a_command_id_is_stable_and_names_the_source_the_task_and_the_page() {
    let id = page_command_id(SOURCE, HARP, 3);
    assert_eq!(id, page_command_id(SOURCE, HARP, 3));
    assert_ne!(id, page_command_id(SOURCE, HARP, 4));
    assert_ne!(id, page_command_id("calm-low-owl", HARP, 3));
    assert_ne!(id, page_command_id(SOURCE, "calm-otter", 3));
}

#[test]
fn test_a_source_is_a_path_when_it_has_a_separator_or_ends_db() {
    assert!(is_path("/home/.ctxloom/projects/x/state.db"));
    assert!(is_path("state.db"));
    assert!(is_path("copies\\x"));
    assert!(!is_path("brisk-tall-oak"));
}

// ------------------------------------------------------------ the outcomes

#[test]
fn test_the_six_outcomes_are_judged_page_by_page() {
    let (mut shared, mut longer) = (state("To Do", "", ""), state("To Do", "", ""));
    longer.text = "More".to_string();
    shared.text = "Write".to_string();
    let a = vec![shared.clone()];
    let ab = vec![shared.clone(), longer.clone()];
    let mut other = shared.clone();
    other.text = "Other".to_string();
    let ac = vec![shared.clone(), other];
    let removed = {
        let mut gone = shared.clone();
        gone.removed = true;
        vec![shared.clone(), gone]
    };

    assert_eq!(judge(&a, &[]), (Outcome::Added, 0, vec![]));
    assert_eq!(judge(&a, &a), (Outcome::Already, 1, vec![]));
    assert_eq!(judge(&ab, &a), (Outcome::Extended, 1, vec![]));
    assert_eq!(judge(&a, &ab), (Outcome::Ahead, 1, vec![]));
    assert_eq!(judge(&ab, &ac), (Outcome::Conflict, 2, vec!["text"]));
    assert_eq!(judge(&removed, &[]).0, Outcome::Removed);
    // Removed in the source and held by the target: followed.
    assert_eq!(judge(&removed, &a).0, Outcome::Extended);
    // Sharing no page at all is a conflict too.
    let alone = vec![other_task()];
    assert_eq!(judge(&a, &alone).0, Outcome::Conflict);
}

fn other_task() -> TaskState {
    let mut task = state("Done", "", "");
    task.text = "Elsewhere".to_string();
    task
}

#[test]
fn test_the_outcomes_over_two_stores_and_a_report_writes_nothing() {
    let mut world = world();
    let (from, to) = (source(&world).clone(), target(&world).clone());
    add(&from, "added-task", "New", 1);
    add(&from, "already-task", "Same", 2);
    add(&to, "already-task", "Same", 2);
    add(&from, "extended-task", "Grows", 3);
    add(&to, "extended-task", "Grows", 3);
    set_status(&from, "extended-task", "Done", 10);
    add(&from, "ahead-task", "Behind", 4);
    add(&to, "ahead-task", "Behind", 4);
    set_status(&to, "ahead-task", "Done", 11);
    add(&from, "conflict-task", "Both", 5);
    add(&to, "conflict-task", "Both", 5);
    set_status(&from, "conflict-task", "Done", 12);
    edit(&to, "conflict-task", "Edited here", 13);
    add(&from, "removed-task", "Gone", 6);
    run(
        &from,
        "removed-task",
        RemoveTask {
            reason: RemovalReason::Removed,
        },
        14,
    );

    let report = merge(&mut world, false);
    assert!(!report.applied);
    assert_eq!(
        outcomes(&report),
        [
            ("added-task", Outcome::Added),
            ("ahead-task", Outcome::Ahead),
            ("already-task", Outcome::Already),
            ("conflict-task", Outcome::Conflict),
            ("extended-task", Outcome::Extended),
            ("removed-task", Outcome::Removed),
        ]
    );
    assert_eq!(
        report.events(),
        2,
        "the added task's page, the extended one's"
    );
    assert!(task(&to, "added-task").is_none(), "a report writes nothing");
    assert_eq!(task(&to, "extended-task").unwrap().1, 1);

    let applied = merge(&mut world, true);
    assert!(applied.applied);
    assert_eq!(outcomes(&applied), outcomes(&report));
    let conflict = applied
        .tasks
        .iter()
        .find(|t| t.harp_id == "conflict-task")
        .unwrap();
    assert_eq!(conflict.differs, ["status", "text"]);
    assert_eq!(task(&to, "added-task").unwrap().0.text, "New");
    assert_eq!(task(&to, "extended-task").unwrap().0.status, "Done");
    assert_eq!(task(&to, "ahead-task").unwrap().0.status, "Done");
    assert_eq!(task(&to, "conflict-task").unwrap().0.text, "Edited here");
    assert_eq!(task(&to, "conflict-task").unwrap().0.status, "To Do");
    assert!(
        task(&to, "removed-task").is_none(),
        "removed tasks come over never"
    );

    // Again: nothing is left to bring.
    let again = merge(&mut world, true);
    assert_eq!(again.events(), 0);
    assert_eq!(again.count(Outcome::Already), 3);
    assert!(!again.would_change());
}

#[test]
fn test_a_replay_folds_to_the_task_the_source_holds_every_instant_included() {
    let mut world = world();
    let (from, to) = (source(&world).clone(), target(&world).clone());
    add(&from, HARP, "Write the spec", 1);
    retag(&from, HARP, &["area:cli", "urgent"], &[], 2);
    defer(&from, HARP, "when the review is in", 30);
    edit(&from, HARP, "Write the spec, twice", 40);
    set_status(&from, HARP, "In Progress", 50);
    retag(&from, HARP, &[], &["urgent"], 60);
    set_status(&from, HARP, "Done", 70);

    let applied = merge(&mut world, true);
    assert_eq!(applied.count(Outcome::Added), 1);
    let (theirs, pages) = task(&to, HARP).unwrap();
    let (ours, expected) = task(&from, HARP).unwrap();
    assert_eq!(pages, expected, "one page for each");
    assert_eq!(
        theirs, ours,
        "the same task: status_set_at and deferred_since too"
    );
    assert_eq!(theirs.created_at, at(1));
    assert_eq!(theirs.deferred_since, Some(at(30)));
    assert_eq!(theirs.status_set_at, at(70));
}

#[test]
fn test_a_forked_copy_merges_as_already_and_what_the_source_did_since_extends_it() {
    let mut world = world();
    let (from, to) = (source(&world).clone(), target(&world).clone());
    // The copy shares the original's history: the same commands, the same
    // instants, other command ids.
    for store in [&from, &to] {
        add(store, HARP, "Shared", 1);
        defer(store, HARP, "later", 5);
    }
    let first = merge(&mut world, true);
    assert_eq!(outcomes(&first), [(HARP, Outcome::Already)]);
    assert_eq!(first.events(), 0);

    set_status(&from, HARP, "Done", 9);
    let next = merge(&mut world, true);
    assert_eq!(outcomes(&next), [(HARP, Outcome::Extended)]);
    assert_eq!(task(&to, HARP).unwrap().0.status, "Done");
}

#[test]
fn test_the_source_is_the_projects_own_store_or_none_at_all() {
    let mut world = world();
    let same = ready(world.merge(MergeRequest {
        project: None,
        source: TARGET.to_string(),
        apply: true,
    }));
    assert_eq!(
        same.unwrap_err(),
        AppError::ImportSameProject {
            project: TARGET.to_string()
        }
    );

    // A store file named by path is a source as its project's id is.
    let by_path = ready(world.merge(MergeRequest {
        project: None,
        source: format!("/home/.ctxloom/projects/{SOURCE}/state.db"),
        apply: false,
    }))
    .unwrap();
    assert_eq!(by_path.source.id, SOURCE, "named by its directory");

    // A source with no store.
    world.stores.others.remove(SOURCE);
    world.stores.absent = true;
    let none = ready(world.merge(MergeRequest {
        project: None,
        source: SOURCE.to_string(),
        apply: false,
    }));
    let refusal = AppError::ImportNoSource {
        source: SOURCE.to_string(),
    };
    assert_eq!(none.unwrap_err(), refusal);
    assert!(refusal.code().ends_with("import-no-source"));
}

#[test]
fn test_a_blocked_task_replays_blocked_with_its_blocker_and_what_it_returns_to() {
    let mut world = world();
    let (from, to) = (source(&world).clone(), target(&world).clone());
    add(&from, HARP, "Wait on review", 1);
    set_status(&from, HARP, "In Progress", 2);
    let block = SetStatus {
        status: Some("Blocked".to_string()),
        trigger: Some("the review".to_string()),
        defers: "Deferred".to_string(),
        blocks: "Blocked".to_string(),
        initial: "To Do".to_string(),
    };
    run(&from, HARP, block, 3);

    merge(&mut world, true);
    let (theirs, _) = task(&to, HARP).unwrap();
    assert_eq!(theirs, task(&from, HARP).unwrap().0);
    assert_eq!(theirs.status, "Blocked");
    assert_eq!(theirs.prior_status, "In Progress");
}
