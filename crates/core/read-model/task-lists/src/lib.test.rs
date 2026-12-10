//! The task list on the projector port, caught up: each command runs
//! through angzarr-embedded's kernel over angzarr-ports' in-memory store,
//! and a list kept across commands (a watch's) catches up after each of
//! them, as it sees them; a list another hand keeps does not; a fresh list
//! catches up from the store, as every read of another process does.

use angzarr_embedded::angzarr_ports::memory::MemoryStore;
use angzarr_embedded::testing::FaultyStore;
use angzarr_embedded::v1::{command_page, Command, CommandBook, CommandPage, Cover, Uuid};
use angzarr_embedded::{
    ids, Any, CatchUp, Kernel, OnRetryable, Payload, Registry, Sampled, Timestamp,
};
#[cfg(feature = "purge")]
use angzarr_embedded::{EventStore, Purge, StreamRef};
use tasks::{AddTask, RemovalReason, RemoveTask, SetStatus, TaskAggregate, TaskCommand, TaskState};

use super::{TaskList, TaskLists};

/// A list, caught up from a store as the application keeps one.
type List = CatchUp<TaskLists>;

const FIRST: &str = "swift-amber";
const SECOND: &str = "calm-otter";

/// Run a future whose every await is ready at once: the test support's.
use angzarr_embedded::testing::block_on_ready as ready;

/// One project's store, and the clock its commands are sampled at.
struct Project {
    store: MemoryStore,
    registry: Registry,
    seconds: i64,
}

impl Project {
    fn new() -> Project {
        let mut registry = Registry::new();
        registry
            .aggregate::<TaskAggregate>(TaskAggregate::default)
            .unwrap();
        Project {
            store: MemoryStore::new(),
            registry,
            seconds: 100,
        }
    }

    /// Run `command` on task `harp`'s stream, then catch `list` up: a list
    /// that sees each commit.
    fn run(&mut self, list: &mut List, harp: &str, command: impl Into<TaskCommand>) {
        self.seconds += 1;
        let sampled = Sampled {
            now: Timestamp {
                seconds: self.seconds,
                nanos: 0,
            },
            command_id: Uuid::from_bytes([self.seconds as u8; 16]),
        };
        ready(
            Kernel::new(&self.registry)
                .on_retryable(OnRetryable {
                    max_retries: 0,
                    ..OnRetryable::default()
                })
                .handle::<TaskAggregate, _>(
                    &self.store,
                    book(harp, command.into().to_any()),
                    &sampled,
                ),
        )
        .unwrap_or_else(|failure| panic!("{failure:?}"));
        self.catch_up(list);
    }

    /// Purge task `harp`'s stream: what a prune does after its removal.
    #[cfg(feature = "purge")]
    fn purge(&self, harp: &str) -> u64 {
        let cover = cover(harp);
        let stream = StreamRef::try_from(&cover).unwrap();
        let head = ready(EventStore::head(&self.store, stream)).unwrap();
        ready(Purge::purge(&self.store, stream, head.next_sequence)).unwrap()
    }

    /// Catch `list` up from the store.
    fn catch_up(&self, list: &mut List) {
        let caught = ready(list.step(&self.store, self.registry.catalog())).unwrap();
        assert!(caught.failures().is_empty(), "{:?}", caught.failures());
    }

    /// A list built afresh from the store: another process's.
    fn rebuilt(&self) -> List {
        let mut list = TaskList::catch_up();
        self.catch_up(&mut list);
        list
    }
}

fn cover(harp: &str) -> Cover {
    Cover {
        domain: tasks::TASK_DOMAIN.to_string(),
        root: Some(ids::compute_root(tasks::TASK_DOMAIN, harp).unwrap()),
        edition: None,
    }
}

fn book(harp: &str, payload: Any) -> CommandBook {
    CommandBook {
        cover: Some(cover(harp)),
        page: Some(CommandPage {
            body: Some(command_page::Body::Command(Command {
                payload: Some(payload),
                handling: None,
            })),
            ..CommandPage::default()
        }),
    }
}

fn add(harp: &str, text: &str) -> AddTask {
    AddTask {
        harp_id: harp.to_string(),
        text: text.to_string(),
        status: None,
        trigger: None,
        tags: Vec::new(),
        origin_session: None,
        defers: tasks::DEFERRED.to_string(),
        blocks: "Blocked".to_string(),
        initial: tasks::TO_DO.to_string(),
    }
}

fn status(status: &str, trigger: &str) -> SetStatus {
    let given = |s: &str| (!s.is_empty()).then(|| s.to_string());
    SetStatus {
        status: given(status),
        trigger: given(trigger),
        defers: tasks::DEFERRED.to_string(),
        blocks: "Blocked".to_string(),
        initial: tasks::TO_DO.to_string(),
    }
}

fn pruned() -> RemoveTask {
    RemoveTask {
        reason: RemovalReason::Pruned,
    }
}

fn removed() -> RemoveTask {
    RemoveTask {
        reason: RemovalReason::Removed,
    }
}

fn every_task() -> List {
    TaskList::catch_up()
}

/// The listed tasks, by harp id.
fn entries(list: &List) -> Vec<TaskState> {
    let list = list.projector().list();
    list.entries().into_iter().cloned().collect()
}

/// The unpurged tasks, by harp id.
fn unpurged_tasks(list: &List) -> Vec<TaskState> {
    let list = list.projector().list();
    list.unpurged().into_iter().cloned().collect()
}

fn harps(list: &List) -> Vec<String> {
    entries(list).into_iter().map(|t| t.harp_id).collect()
}

fn texts(list: &List) -> Vec<String> {
    entries(list).into_iter().map(|t| t.text).collect()
}

fn unpurged(list: &List) -> Vec<String> {
    unpurged_tasks(list)
        .into_iter()
        .map(|t| t.harp_id)
        .collect()
}

// ------------------------------------------------------------ the list

#[test]
fn test_a_list_holds_each_live_task() {
    let mut project = Project::new();
    let mut list = every_task();
    project.run(&mut list, FIRST, add(FIRST, "First"));
    project.run(&mut list, SECOND, add(SECOND, "Second"));
    assert_eq!(harps(&list), [SECOND, FIRST], "by harp id");
}

#[test]
fn test_a_listed_task_is_held_as_it_is_after_its_last_event() {
    let mut project = Project::new();
    let mut list = every_task();
    project.run(&mut list, FIRST, add(FIRST, "First"));
    project.run(&mut list, FIRST, status("In Progress", ""));
    assert_eq!(entries(&list)[0].status, "In Progress");
}

#[test]
fn test_a_removed_task_leaves_the_list() {
    let mut project = Project::new();
    let mut list = every_task();
    project.run(&mut list, FIRST, add(FIRST, "First"));
    project.run(&mut list, FIRST, removed());
    assert!(entries(&list).is_empty());
}

// ------------------------------------------------------------ catch-up

#[test]
fn test_a_list_caught_up_from_the_store_holds_what_the_live_list_holds() {
    let mut project = Project::new();
    let mut live = every_task();
    project.run(&mut live, FIRST, add(FIRST, "First"));
    project.run(&mut live, SECOND, add(SECOND, "Second"));
    project.run(&mut live, FIRST, removed());

    let rebuilt = project.rebuilt();
    assert_eq!(entries(&rebuilt), entries(&live));
    assert_eq!(harps(&rebuilt), [SECOND]);
}

#[test]
fn test_a_redelivered_event_changes_nothing() {
    let mut project = Project::new();
    let mut list = every_task();
    project.run(&mut list, FIRST, add(FIRST, "First"));
    project.run(&mut list, SECOND, add(SECOND, "Second"));
    project.catch_up(&mut list);
    assert_eq!(
        texts(&list),
        ["Second", "First"],
        "the store's events were already projected"
    );
}

#[test]
fn test_a_redelivered_event_past_the_first_changes_nothing() {
    // Read back, the stream's middle event's state is not the task's now:
    // projected again, it would list the task as it was.
    let mut project = Project::new();
    let mut list = every_task();
    project.run(&mut list, FIRST, add(FIRST, "First"));
    project.run(&mut list, FIRST, status("In Progress", ""));
    project.run(&mut list, FIRST, status("Done", ""));
    project.catch_up(&mut list);
    assert_eq!(entries(&list)[0].status, "Done");
}

#[test]
fn test_an_append_seen_at_a_catch_up_is_no_restart() {
    // The stream read back from its start: its first event is the one
    // already seen, so only the new event is projected.
    let mut project = Project::new();
    let mut list = every_task();
    project.run(&mut list, FIRST, add(FIRST, "First"));
    let mut elsewhere = every_task();
    project.run(&mut elsewhere, FIRST, status("In Progress", ""));
    project.catch_up(&mut list);
    assert_eq!(texts(&list), ["First"]);
    assert_eq!(entries(&list)[0].status, "In Progress");
}

// ------------------------------------------------------------ pruning

#[cfg(feature = "purge")]
#[test]
fn test_a_task_minted_on_a_pruned_harp_is_listed_after_the_tombstone() {
    // Prune records the removal, then purges the stream, which keeps a
    // tombstone; a new task minted on the freed harp continues after it,
    // and the list resets at the tombstone.
    let mut project = Project::new();
    let mut list = every_task();
    project.run(&mut list, FIRST, add(FIRST, "First"));
    project.run(&mut list, FIRST, status("Done", ""));
    project.run(&mut list, FIRST, pruned());
    assert!(entries(&list).is_empty(), "the removal drops it at once");
    assert_eq!(project.purge(FIRST), 3);

    project.run(&mut list, FIRST, add(FIRST, "Again"));
    assert_eq!(texts(&list), ["Again"], "the new task, not the pruned one");
}

#[cfg(feature = "purge")]
#[test]
fn test_a_list_caught_up_after_a_prune_holds_the_task_minted_since() {
    let mut project = Project::new();
    let mut list = every_task();
    project.run(&mut list, FIRST, add(FIRST, "First"));
    project.run(&mut list, FIRST, pruned());
    project.purge(FIRST);
    let mut other = every_task();
    project.run(&mut other, FIRST, add(FIRST, "Again"));
    project.catch_up(&mut list);
    assert_eq!(texts(&list), ["Again"]);
}

#[cfg(feature = "purge")]
#[test]
fn test_a_task_pruned_and_purged_unseen_leaves_the_list_at_the_next_catch_up() {
    // A long-lived list (a watch's) catching up after a prune landed whole
    // between two of its reads: it never saw the removal, and the stream
    // is closed, so only its tombstone says the task went.
    let mut project = Project::new();
    let mut list = every_task();
    project.run(&mut list, FIRST, add(FIRST, "First"));
    project.run(&mut list, SECOND, add(SECOND, "Second"));
    let mut elsewhere = every_task();
    project.run(&mut elsewhere, FIRST, pruned());
    project.purge(FIRST);

    project.catch_up(&mut list);
    assert_eq!(harps(&list), [SECOND]);
    assert!(unpurged(&list).is_empty(), "its stream is closed");
    project.catch_up(&mut list);
    assert_eq!(harps(&list), [SECOND], "closed once");

    // The freed harp minted again: its stream continues after the
    // tombstone, and is seen.
    project.run(&mut elsewhere, FIRST, add(FIRST, "Again"));
    project.catch_up(&mut list);
    assert_eq!(texts(&list), ["Second", "Again"], "by harp");
}

#[cfg(feature = "purge")]
#[test]
fn test_a_task_the_list_does_not_hold_leaves_no_entry_when_its_stream_is_closed() {
    let mut project = Project::new();
    let mut list = every_task();
    project.run(&mut list, FIRST, add(FIRST, "First"));
    project.run(&mut list, FIRST, pruned());
    project.purge(FIRST);
    project.catch_up(&mut list);
    assert!(entries(&list).is_empty(), "nothing listed left");
    assert!(unpurged(&list).is_empty(), "its stream closed");
}

#[test]
fn test_a_task_pruned_but_not_yet_purged_is_held_as_unpurged() {
    // A prune whose purge failed after its removal landed leaves the
    // stream behind, its harp taken: the list names it, for a prune to
    // finish.
    let mut project = Project::new();
    let mut list = every_task();
    project.run(&mut list, FIRST, add(FIRST, "First"));
    project.run(&mut list, FIRST, status("Done", ""));
    project.run(&mut list, SECOND, add(SECOND, "Second"));
    assert!(unpurged(&list).is_empty(), "nothing pruned yet");
    project.run(&mut list, FIRST, pruned());
    project.run(&mut list, SECOND, removed());
    assert_eq!(unpurged(&list), [FIRST], "a removal by name is no prune's");
    assert!(entries(&list).is_empty());
    assert_eq!(unpurged_tasks(&list)[0].status, "Done", "as it was pruned");

    let mut fresh = project.rebuilt();
    assert_eq!(unpurged(&fresh), [FIRST], "read back from the store");
    project.catch_up(&mut fresh);
    assert_eq!(unpurged(&fresh), [FIRST], "read again, still once");
}

#[test]
fn test_a_pruned_stream_read_again_before_its_purge_changes_nothing() {
    // A long-lived list that saw the prune's removal reads the stream
    // again before the purge lands: the same stream, already projected.
    let mut project = Project::new();
    let mut list = every_task();
    project.run(&mut list, FIRST, add(FIRST, "First"));
    project.run(&mut list, FIRST, pruned());
    project.catch_up(&mut list);
    assert!(entries(&list).is_empty(), "nothing projected again");
    assert_eq!(unpurged(&list), [FIRST], "still pruned, not purged");
}

#[cfg(feature = "purge")]
#[test]
fn test_a_harp_minted_again_after_its_purge_is_no_longer_unpurged() {
    let mut project = Project::new();
    let mut list = every_task();
    project.run(&mut list, FIRST, add(FIRST, "First"));
    project.run(&mut list, FIRST, pruned());
    project.purge(FIRST);
    project.run(&mut list, FIRST, add(FIRST, "Again"));
    assert!(unpurged(&list).is_empty(), "the stream holds a new task");
    assert_eq!(harps(&list), [FIRST]);
}

#[test]
fn test_a_stream_that_replays_to_no_events_is_never_a_blank_task() {
    let mut project = Project::new();
    let mut live = every_task();
    project.run(&mut live, FIRST, add(FIRST, "First"));
    // Every stream read back empty: what a stream purged between a
    // listing's `covers` and its read can look like.
    let store = FaultyStore::new(std::mem::take(&mut project.store));
    store.hollow(true);

    let mut list = every_task();
    ready(list.step(&store, project.registry.catalog())).unwrap();
    assert!(entries(&list).is_empty(), "{:?}", entries(&list));
    assert!(unpurged(&list).is_empty(), "no stream seen");
}

// ------------------------------------------------------------ closed and minted again

/// A prune's removal, its purge and a task minted again on the freed harp,
/// all by another hand, in the store: what a long-lived list (a watch's)
/// can miss whole between two catch-ups.
#[cfg(feature = "purge")]
fn prune_purge_and_mint_again(project: &mut Project, harp: &str, text: &str) {
    let mut elsewhere = every_task();
    project.run(&mut elsewhere, harp, pruned());
    project.purge(harp);
    project.run(&mut elsewhere, harp, add(harp, text));
}

#[cfg(feature = "purge")]
#[test]
fn test_a_stream_pruned_purged_and_minted_again_between_catch_ups_resets_at_its_tombstone() {
    let mut project = Project::new();
    let mut list = every_task();
    project.run(&mut list, FIRST, add(FIRST, "First"));
    project.run(&mut list, FIRST, status("Done", ""));
    project.catch_up(&mut list);

    // The tombstone is past the list's position: it resets there, and the
    // new task follows it.
    prune_purge_and_mint_again(&mut project, FIRST, "Again");
    project.catch_up(&mut list);
    assert_eq!(texts(&list), ["Again"], "the new task, not the pruned one");
    assert_eq!(entries(&list)[0].status, "To Do", "not the old Done");
    project.catch_up(&mut list);
    assert_eq!(
        texts(&list),
        ["Again"],
        "the new stream is now the one seen"
    );
}

#[cfg(feature = "purge")]
#[test]
fn test_a_purge_unseen_beside_another_streams_change_lists_both_as_they_are() {
    // The list's position on the closed stream is below its tombstone,
    // which the catch-up hands in order with the other stream's change.
    let mut project = Project::new();
    let mut list = every_task();
    project.run(&mut list, FIRST, add(FIRST, "First"));
    project.run(&mut list, SECOND, add(SECOND, "Second"));
    prune_purge_and_mint_again(&mut project, FIRST, "Again");
    project.run(&mut list, SECOND, status("Done", ""));
    project.catch_up(&mut list);

    let whole: Vec<(String, String, String)> = entries(&list)
        .into_iter()
        .map(|t| (t.harp_id, t.text, t.status))
        .collect();
    assert_eq!(
        whole,
        [(SECOND, "Second", "Done"), (FIRST, "Again", "To Do")].map(|(h, t, s)| (
            h.to_string(),
            t.to_string(),
            s.to_string()
        )),
        "by harp id"
    );
}

#[cfg(feature = "purge")]
#[test]
fn test_a_stream_closed_and_written_again_read_by_another_process_is_the_new_task() {
    let mut project = Project::new();
    let mut list = every_task();
    project.run(&mut list, FIRST, add(FIRST, "First"));
    prune_purge_and_mint_again(&mut project, FIRST, "Again");
    let elsewhere = project.rebuilt();
    assert_eq!(texts(&elsewhere), ["Again"]);
}

// ------------------------------------------------------------ the port

/// The list on the projector port answers each book with its projection:
/// the stream, its length, and the list's name.
#[test]
fn test_the_list_answers_each_book_with_its_projection() {
    use angzarr_embedded::angzarr_router::hpb::ProjectRequest;
    use angzarr_embedded::ProjectorHandler;
    let book = angzarr_embedded::v1::EventBook {
        cover: Some(cover(FIRST)),
        next_sequence: 0,
        ..angzarr_embedded::v1::EventBook::default()
    };
    let request = ProjectRequest { events: Some(book) };
    let answered = ready(TaskLists::default().dispatch(&request)).unwrap();
    assert_eq!(ProjectorHandler::name(&TaskLists::default()), "task-list");
    assert_eq!(answered.projection, None, "the list keeps its own state");
}

/// An event the tasks domain cannot read fails its book as a bug naming
/// the type it could not read; the list keeps nothing of it.
#[test]
fn test_an_unreadable_event_is_the_lists_bug_naming_its_type() {
    use angzarr_embedded::angzarr_router::hpb::ProjectRequest;
    use angzarr_embedded::ProjectorHandler;
    let unknown = "/toy.v9.Unknown";
    let book = angzarr_embedded::v1::EventBook {
        cover: Some(cover(FIRST)),
        pages: vec![angzarr_embedded::v1::EventPage {
            sequence: 0,
            body: Some(angzarr_embedded::v1::event_page::Body::Event(Any {
                type_url: unknown.to_string(),
                value: Vec::new(),
            })),
            meta: None,
        }],
        next_sequence: 1,
        snapshot: None,
        notices: Vec::new(),
    };
    let list = TaskLists::default();
    let error = ready(list.dispatch(&ProjectRequest { events: Some(book) })).unwrap_err();
    assert_eq!(
        error.extras.get("cause.type_url").map(String::as_str),
        Some(unknown),
        "{error:?}"
    );
    assert!(list.list().entries().is_empty());
}
