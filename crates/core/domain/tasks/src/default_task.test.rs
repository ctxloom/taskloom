//! A task on angzarr-embedded, driven through its kernel exactly as the
//! binary drives it: `Kernel::handle` over angzarr-ports' in-memory
//! store, which checks, identifies, deduplicates against the store, hands
//! the command to the generated adapter [`TaskAggregate`] (over
//! [`DefaultTask`]) through angzarr-router,
//! and commits. The task's rules, and the runtime's own: the instant is the context's `recorded_at`, and a
//! refusal is business-fatal, a key and its args, never English.
//!
//! Not ported from `lib.test.rs`: the snapshot tests and the four "before
//! L" tests, which fabricated an earlier history through a snapshot (they
//! and the rules for that history are gone): the aggregate takes no
//! snapshot, and a store starts fresh on angzarr-embedded (the owner's
//! ruling D2), so no stream holds a history today's rules could not make. The pure tests (`check`, `belongs`, a tag's target,
//! the catalog) stay where they are.

use std::collections::BTreeMap;

use angzarr_embedded::angzarr_proto::v1::AngzarrReason;
use std::convert::Infallible;

use angzarr_embedded::markup::TypedRefusal;
use angzarr_embedded::testing::{Harness, Ready, Samples};
use angzarr_embedded::v1::{CommandBook, Cover, Uuid};
use angzarr_embedded::{
    ids, pack, spec_coded, Aggregate, Answer, Any, CommandBookExt, CoverExt, Failure, Handled,
    Kernel, KernelError, OnRetryable, Payload, Recovery, Registry, Rejected, Sampled, Timestamp,
};
use coded_diagnostic::{code, Arg, Diagnostic};

use super::DefaultTask;
use crate::domain::{
    AddNoteEmits, AddNoteRefuses, AddTaskEmits, AddTaskRefuses, Context, EditNoteEmits,
    EditNoteRefuses, EditTextEmits, EditTextRefuses, Failed, PageContext, RemoveNoteEmits,
    RemoveNoteRefuses, RemoveTaskEmits, RemoveTaskRefuses, RetagEmits, RetagRefuses,
    SetStatusEmits, SetStatusRefuses,
};

use crate::{
    check, AddNote, AddTask, EditNote, EditText, Note, NoteAdded, NoteEdited, NoteRemoved,
    RemovalReason, RemoveNote, RemoveTask, Retag, Retagged, SetStatus, StatusChanged, Tag,
    TaskAdded, TaskAggregate, TaskCommand, TaskEvent, TaskRejection, TaskRemoved, TaskState,
    TextEdited, DEFERRED, TASK_DOMAIN, TO_DO,
};

const HARP: &str = "swift-amber";

/// What a diagnostic says: its key and its args, each as text, by name
/// (decision 14.37: a key and a map, never English). Args by name, as the
/// router carries them.
type Said = (String, BTreeMap<String, String>);

fn said_of(rejected: &Rejected) -> Said {
    match rejected
        .rejection::<TypedRefusal>()
        .map(TaskRejection::try_from)
    {
        Some(Ok(rejection)) => said(&rejection),
        // The runtime's own refusal, no typed one of the domain's.
        _ => said(rejected),
    }
}

fn said(diagnostic: &dyn Diagnostic) -> Said {
    let args = diagnostic
        .args()
        .into_iter()
        .map(|(name, arg)| {
            let text = match arg {
                Arg::Int(n) => n.to_string(),
                Arg::Uint(n) => n.to_string(),
                Arg::Str(s) => s,
                Arg::Nested(cause) => cause.code().to_string(),
                Arg::List(errors) => format!("[{}]", errors.len()),
            };
            (name.to_string(), text)
        })
        .collect();
    (diagnostic.code().to_string(), args)
}

/// `rejection` as a command's refusal: what [`Task::run`] answers.
fn refused(rejection: TaskRejection) -> Result<Vec<TaskEvent>, Said> {
    Err(said(&rejection))
}

/// One project's store holding one task's stream, through angzarr-embedded's
/// test support: the kernel over an in-memory store, each command one
/// second after the last (from second 101), a retryable failure not
/// retried.
struct Task {
    harness: Harness<TaskAggregate>,
}

impl Task {
    fn new() -> Task {
        let mut registry = Registry::new();
        crate::register_task(&mut registry, DefaultTask::default).unwrap();
        Task {
            harness: Harness::new(registry, cover()).with_samples(Samples::starting_at(100)),
        }
    }

    /// A task added with `text` at second 101.
    fn added(text: &str) -> Task {
        let mut task = Task::new();
        task.run(add(text)).unwrap();
        task
    }

    /// Run `command` one second after the last: the events it committed,
    /// or its refusal.
    fn run(&mut self, command: impl Into<TaskCommand>) -> Result<Vec<TaskEvent>, Said> {
        match self.harness.when(command).handled() {
            Ok(Answer::Accepted(handled)) => Ok(events(&handled.books())),
            Ok(Answer::Refused(rejected)) => Err(said_of(&rejected)),
            // The router's refusal of a command not to this stream.
            Err(Failure::Kernel(KernelError::Router(error))) if error.code == not_its_stream() => {
                Err((error.code.to_string(), error.extras.into_iter().collect()))
            }
            Err(other) => panic!("not a rejection: {other:?}"),
        }
    }

    /// Handle `book` through the kernel, one second after the last command.
    fn try_run(&mut self, book: CommandBook) -> Result<Answer, Box<Failure<Infallible>>> {
        self.harness.when_book(book).handled().map_err(Box::new)
    }

    /// Handle `book` through the kernel, sampled at `now`. A retryable
    /// failure is not retried: these tests wait on nothing.
    fn try_run_at(
        &mut self,
        book: CommandBook,
        now: Timestamp,
    ) -> Result<Answer, Box<Failure<Infallible>>> {
        let sampled = Sampled {
            now,
            command_id: Samples::command_id(0),
        };
        Kernel::new(self.harness.registry())
            .on_retryable(OnRetryable {
                max_retries: 0,
                ..OnRetryable::default()
            })
            .handle::<TaskAggregate, _>(self.harness.store(), book, &sampled)
            .ready()
            .map_err(Box::new)
    }

    /// `command`, refused: the refusal as the caller receives it. Nothing
    /// was recorded for it.
    fn refusal(&mut self, command: impl Into<TaskCommand>) -> Rejected {
        let before = self.pages().len();
        let refusal = self.harness.when(command).refused();
        assert_eq!(self.pages().len(), before, "a refusal records nothing");
        refusal
    }

    /// The task's stored pages, oldest first.
    fn pages(&self) -> Vec<angzarr_embedded::v1::EventPage> {
        self.harness.pages()
    }

    /// The task, replayed from the store as the next process would.
    fn state(&self) -> TaskState {
        self.harness.state().state().clone()
    }
}

/// The domain event `page` holds.
fn event_of(page: &angzarr_embedded::v1::EventPage) -> Any {
    match &page.body {
        Some(angzarr_embedded::v1::event_page::Body::Event(event)) => event.clone(),
        other => panic!("not a domain event: {other:?}"),
    }
}

/// The task events `books` hold, in order.
fn events(books: &[angzarr_embedded::v1::EventBook]) -> Vec<TaskEvent> {
    books
        .iter()
        .flat_map(|book| &book.pages)
        .map(|page| TaskEvent::from_any(&event_of(page)).unwrap())
        .collect()
}

/// The task's stream root, derived from its harp id.
fn root() -> Uuid {
    ids::compute_root(TASK_DOMAIN, HARP).unwrap()
}

fn cover() -> Cover {
    Cover {
        aggregate: TASK_DOMAIN.to_string(),
        root: Some(root()),
        edition: None,
    }
}

fn at(seconds: i64) -> Timestamp {
    Timestamp { seconds, nanos: 0 }
}

/// A client's command to the task's stream, with no ids of its own.
fn book(payload: Any) -> CommandBook {
    CommandBook::command(cover(), payload)
}

/// `book`, carrying the client's own command id: what a retry resends.
fn with_id(mut book: CommandBook, id: u8) -> CommandBook {
    if let Some(page) = book.page.as_mut() {
        page.command_id = Some(Uuid::from_bytes([id; 16]));
    }
    book
}

fn add(text: &str) -> AddTask {
    AddTask {
        harp_id: HARP.to_string(),
        text: text.to_string(),
        status: None,
        trigger: None,
        tags: Vec::new(),
        origin_session: Some("calm-otter".to_string()),
        defers: DEFERRED.to_string(),
        blocks: "Blocked".to_string(),
        initial: TO_DO.to_string(),
    }
}

/// A status change: each of `status` and `trigger` left out when "".
fn status(status: &str, trigger: &str) -> SetStatus {
    let given = |s: &str| (!s.is_empty()).then(|| s.to_string());
    SetStatus {
        status: given(status),
        trigger: given(trigger),
        defers: DEFERRED.to_string(),
        blocks: "Blocked".to_string(),
        initial: TO_DO.to_string(),
    }
}

/// A status change giving exactly `status` and `trigger`, "" included.
fn set(status: Option<&str>, trigger: Option<&str>) -> SetStatus {
    SetStatus {
        status: status.map(str::to_string),
        trigger: trigger.map(str::to_string),
        defers: DEFERRED.to_string(),
        blocks: "Blocked".to_string(),
        initial: TO_DO.to_string(),
    }
}

fn retag(add: &[&str], remove: &[&str]) -> Retag {
    Retag {
        add: tags(add),
        remove: tags(remove),
    }
}

/// Each of `spelled`, parsed as tagma parses a tag.
fn tags(spelled: &[&str]) -> Vec<Tag> {
    spelled
        .iter()
        .map(|s| tagma_core::Tag::parse(s).expect("a valid tag").into())
        .collect()
}

/// The single `StatusChanged` among `events`.
fn changed(events: &[TaskEvent]) -> &StatusChanged {
    match events {
        [TaskEvent::StatusChanged(changed)] => changed,
        other => panic!("one StatusChanged, not {other:?}"),
    }
}

// ------------------------------------------------- the new runtime's rules

// The instant is the context's `recorded_at`, the one the application
// sampled and the kernel stamped: the handler reads no clock. An instant no
// clock would give (2023, to the nanosecond) is recorded exactly.
#[test]
fn an_add_on_a_fresh_stream_records_task_added_at_the_sampled_instant() {
    let sampled = Timestamp {
        seconds: 1_700_000_000,
        nanos: 123_456_789,
    };
    let mut task = Task::new();
    let handled = task
        .try_run_at(
            book(
                TaskCommand::from(AddTask {
                    trigger: Some("after the release".to_string()),
                    ..add("Write the tour")
                })
                .to_any(),
            ),
            sampled,
        )
        .unwrap_or_else(|failure| panic!("applied, not {failure:?}"));
    let Answer::Accepted(Handled::Applied(recorded)) = handled else {
        panic!("a fresh command is applied");
    };
    let events = events(recorded.books());
    let [TaskEvent::TaskAdded(added)] = events.as_slice() else {
        panic!("one TaskAdded, not {events:?}");
    };
    assert_eq!(
        added.at, None,
        "the event copies no instant: its page's recorded_at is its instant"
    );
    assert_eq!(
        added.deferred_since, None,
        "nor when it was deferred: that is its recorded_at too"
    );
    let pages = task.pages();
    assert_eq!(
        pages[0].meta.as_ref().and_then(|meta| meta.recorded_at),
        Some(sampled),
        "recorded at it"
    );
    let state = task.state();
    assert_eq!((state.created_at, state.status_set_at), (sampled, sampled));
    assert_eq!(state.deferred_since, Some(sampled), "added deferred at it");
}

// A stream with history holds a task (or held one): its harp id is taken.
// Refused as a business "no", fatal (never retried, its sender's to
// answer by minting another harp), keyed with its harp id and never
// English; a typed refusal message; nothing recorded.
#[test]
fn an_add_on_a_stream_with_history_is_refused_task_exists() {
    let mut task = Task::added("First");
    let refusal = task.refusal(add("Second"));
    assert_eq!(
        said_of(&refusal),
        said(&TaskRejection::TaskExists {
            harp_id: HARP.to_string()
        })
    );
    assert_eq!(
        refusal.code(),
        "ctxloom.tasks.v1.TaskExists",
        "on the wire a typed refusal, keyed by its type; the domain's key is read from it"
    );
    assert_eq!(
        refusal
            .rejection::<TypedRefusal>()
            .and_then(|typed| typed.object::<crate::TaskExists>()),
        Some(crate::TaskExists {
            harp_id: HARP.to_string()
        }),
        "the refusal is the typed message, with its harp id"
    );
    assert_eq!(
        Failure::Rejected(refusal).recovery(),
        Recovery::Business,
        "business-fatal"
    );
    assert_eq!(task.state().text, "First", "the task held is untouched");
}

// Deferred needs a trigger, given or held: by a status change, and by an
// add. Business-fatal, keyed with no args; nothing recorded.
#[test]
fn a_deferral_without_a_trigger_is_refused() {
    let mut task = Task::added("Revisit");
    let refusal = task.refusal(status(DEFERRED, ""));
    assert_eq!(said_of(&refusal), said(&TaskRejection::TriggerRequired));
    assert_eq!(said_of(&refusal).0, code!("trigger-required"));
    assert_eq!(task.state().status, TO_DO, "not deferred");

    let refusal = Task::new().refusal(AddTask {
        status: Some(DEFERRED.to_string()),
        trigger: None,
        ..add("Revisit")
    });
    assert_eq!(said_of(&refusal), said(&TaskRejection::TriggerRequired));
}

// A trigger defers the task, so it cannot come with a status other than
// the deferring one: by a status change, and by an add. Keyed with the
// status given and the deferring status; nothing recorded.
#[test]
fn a_trigger_on_a_non_deferred_status_is_refused() {
    let expected = said(&TaskRejection::TriggerWithStatus {
        status: "In Progress".to_string(),
        defers: DEFERRED.to_string(),
    });
    let mut task = Task::added("Revisit");
    let refusal = task.refusal(set(Some("In Progress"), Some("after v2")));
    assert_eq!(said_of(&refusal), expected);
    assert_eq!(task.state().trigger, "", "no trigger taken");

    let refusal = Task::new().refusal(AddTask {
        status: Some("In Progress".to_string()),
        trigger: Some("after v2".to_string()),
        ..add("Revisit")
    });
    assert_eq!(said_of(&refusal), expected);
}

#[test]
fn the_aggregate_is_the_tasks_domain() {
    assert_eq!(<TaskAggregate as Aggregate>::NAME, TASK_DOMAIN);
}

// ------------------------------------------------------------ usage

#[test]
fn test_add_records_the_task_with_its_creation_time() {
    let mut task = Task::new();
    let events = task.run(add("Write the tour")).unwrap();
    assert_eq!(
        events,
        vec![TaskEvent::TaskAdded(TaskAdded {
            harp_id: HARP.to_string(),
            text: "Write the tour".to_string(),
            status: TO_DO.to_string(),
            trigger: String::new(),
            tags: Vec::new(),
            origin_session: "calm-otter".to_string(),
            at: None,
            deferred_since: None,
            prior_status: String::new(),
        })]
    );
    let state = task.state();
    assert_eq!(state.harp_id, HARP);
    assert_eq!(state.text, "Write the tour");
    assert_eq!(state.status, TO_DO);
    assert_eq!(state.origin_session, "calm-otter");
    assert_eq!(state.created_at, at(101));
    assert_eq!(state.status_set_at, at(101));
    assert_eq!(state.deferred_since, None, "never deferred");
    assert!(!state.removed);
}

#[test]
fn test_add_trims_text_and_normalizes_tags() {
    let mut task = Task::new();
    task.run(AddTask {
        tags: tags(&["urgent", "release", "urgent", "\"urgent\""]),
        ..add("  Ship it \n")
    })
    .unwrap();
    assert_eq!(task.state().text, "Ship it");
    assert_eq!(task.state().tags, tags(&["release", "urgent"]));
}

// Sorted by the spelling, so a namespace or a value sorts by its
// characters, not as a component.
#[test]
fn test_tags_are_sorted_by_their_canonical_spelling() {
    let mut task = Task::new();
    task.run(AddTask {
        tags: tags(&["b", "a=\"x y\"", "a:z", "a"]),
        ..add("Ship it")
    })
    .unwrap();
    let spelled: Vec<String> = task.state().tags.iter().map(Tag::to_string).collect();
    assert_eq!(spelled, ["a", "a:z", "a=\"x y\"", "b"]);
}

// A tag and the same tag with a value, or in a namespace, are different
// tags; removing one leaves the others.
#[test]
fn test_a_retag_removes_exactly_the_tag_it_names() {
    let mut task = Task::new();
    task.run(AddTask {
        tags: tags(&["level", "level=1", "triage:level=1"]),
        ..add("Ship it")
    })
    .unwrap();
    task.run(retag(&[], &["level=1"])).unwrap();
    assert_eq!(task.state().tags, tags(&["level", "triage:level=1"]));
}

#[test]
fn test_add_deferred_with_a_trigger_records_when_it_was_deferred() {
    let mut task = Task::new();
    task.run(AddTask {
        status: Some(DEFERRED.to_string()),
        trigger: Some(" after the release ".to_string()),
        ..add("Revisit")
    })
    .unwrap();
    assert_eq!(task.state().status, DEFERRED);
    assert_eq!(task.state().trigger, "after the release");
    assert_eq!(task.state().deferred_since, Some(at(101)));
}

#[test]
fn test_set_status_moves_the_task_and_stamps_when() {
    let mut task = Task::added("Write the tour");
    let events = task.run(status("In Progress", "")).unwrap();
    assert_eq!(
        events,
        vec![TaskEvent::StatusChanged(StatusChanged {
            status: "In Progress".to_string(),
            trigger: String::new(),
            at: None,
            deferred_since: None,
            prior_status: String::new(),
        })]
    );
    assert_eq!(task.state().status, "In Progress");
    assert_eq!(task.state().status_set_at, at(102));
    assert_eq!(task.state().created_at, at(101));
}

#[test]
fn test_deferring_a_deferred_task_by_name_keeps_the_trigger_it_holds() {
    let mut task = Task::added("Revisit");
    task.run(status(DEFERRED, "after the release")).unwrap();
    let events = task.run(status(DEFERRED, "")).unwrap();
    assert_eq!(
        events,
        vec![TaskEvent::StatusChanged(StatusChanged {
            status: DEFERRED.to_string(),
            trigger: "after the release".to_string(),
            at: None,
            deferred_since: None,
            prior_status: TO_DO.to_string(),
        })],
        "the event carries the trigger held, unchanged or not, and the status to return to"
    );
    assert_eq!(task.state().trigger, "after the release");
    assert_eq!(task.state().deferred_since, Some(at(103)));
}

// A task holds a trigger exactly while it is Deferred, so deferring it
// again needs a trigger again.
#[test]
fn test_deferring_again_after_leaving_deferred_needs_a_trigger_again() {
    let mut task = Task::added("Revisit");
    task.run(status(DEFERRED, "after the release")).unwrap();
    task.run(status(TO_DO, "")).unwrap();
    assert_eq!(
        task.run(status(DEFERRED, "")),
        refused(TaskRejection::TriggerRequired)
    );
}

#[test]
fn test_leaving_deferred_clears_the_trigger_and_keeps_when_it_was_deferred() {
    let mut task = Task::added("Revisit");
    task.run(status(DEFERRED, "after the release")).unwrap();
    let events = task.run(status(TO_DO, "")).unwrap();
    assert_eq!(
        events,
        vec![TaskEvent::StatusChanged(StatusChanged {
            status: TO_DO.to_string(),
            trigger: String::new(),
            at: None,
            deferred_since: None,
            prior_status: String::new(),
        })]
    );
    assert_eq!(task.state().trigger, "");
    assert_eq!(task.state().deferred_since, Some(at(102)));
}

#[test]
fn test_a_new_trigger_replaces_the_one_held() {
    let mut task = Task::added("Revisit");
    task.run(status(DEFERRED, "after the release")).unwrap();
    task.run(status(DEFERRED, " when CI is green ")).unwrap();
    assert_eq!(task.state().trigger, "when CI is green");
}

#[test]
fn test_edit_text_replaces_the_text_whole() {
    let mut task = Task::added("Write the tour");
    let events = task
        .run(EditText {
            text: " Write the full tour ".to_string(),
        })
        .unwrap();
    assert_eq!(
        events,
        vec![TaskEvent::TextEdited(TextEdited {
            text: "Write the full tour".to_string(),
        })]
    );
    assert_eq!(task.state().text, "Write the full tour");
}

#[test]
fn test_retag_records_the_tags_the_task_holds_after_it() {
    let mut task = Task::new();
    task.run(AddTask {
        tags: tags(&["later", "release"]),
        ..add("Ship it")
    })
    .unwrap();
    let events = task
        .run(retag(&["urgent", "release"], &["later", "absent"]))
        .unwrap();
    assert_eq!(
        events,
        vec![TaskEvent::Retagged(Retagged {
            tags: tags(&["release", "urgent"]),
        })]
    );
    assert_eq!(task.state().tags, tags(&["release", "urgent"]));
}

#[test]
fn test_retag_with_only_tags_to_add_records_them() {
    let mut task = Task::added("Ship it");
    assert_eq!(
        task.run(retag(&["urgent"], &[])).unwrap(),
        vec![TaskEvent::Retagged(Retagged {
            tags: tags(&["urgent"]),
        })]
    );
}

#[test]
fn test_retag_with_only_tags_to_remove_records_them() {
    let mut task = Task::new();
    task.run(AddTask {
        tags: tags(&["later"]),
        ..add("Ship it")
    })
    .unwrap();
    assert_eq!(
        task.run(retag(&[], &["later"])).unwrap(),
        vec![TaskEvent::Retagged(Retagged { tags: Vec::new() })]
    );
    assert_eq!(task.state().tags, Vec::<Tag>::new());
}

#[test]
fn test_retag_naming_a_tag_in_both_lists_ends_without_it() {
    let mut task = Task::added("Ship it");
    task.run(retag(&["urgent"], &["urgent"])).unwrap();
    assert_eq!(task.state().tags, Vec::<Tag>::new());
}

#[test]
fn test_retag_that_changes_nothing_records_nothing() {
    let mut task = Task::new();
    task.run(AddTask {
        tags: tags(&["urgent"]),
        ..add("Ship it")
    })
    .unwrap();
    assert_eq!(
        task.run(retag(&["urgent"], &["absent"])).unwrap(),
        Vec::new()
    );
}

#[test]
fn test_remove_marks_the_task_removed_and_keeps_its_harp_id() {
    let mut task = Task::added("Ship it");
    let events = task
        .run(RemoveTask {
            reason: RemovalReason::Pruned,
        })
        .unwrap();
    assert_eq!(
        events,
        vec![TaskEvent::TaskRemoved(TaskRemoved {
            reason: RemovalReason::Pruned,
        })]
    );
    assert!(task.state().removed);
    assert_eq!(task.state().harp_id, HARP);
}

// ------------------------------------------------------------ refusals

#[test]
fn test_add_to_a_stream_holding_a_task_is_refused() {
    let mut task = Task::added("First");
    assert_eq!(
        task.run(add("Second")),
        refused(TaskRejection::TaskExists {
            harp_id: HARP.to_string()
        })
    );
}

#[test]
fn test_add_to_a_removed_tasks_stream_is_refused() {
    let mut task = Task::added("First");
    task.run(RemoveTask {
        reason: RemovalReason::Removed,
    })
    .unwrap();
    assert_eq!(
        task.run(add("Second")),
        refused(TaskRejection::TaskExists {
            harp_id: HARP.to_string()
        })
    );
}

// Sent to the stream its blank harp id names (anywhere else it is not
// its stream's, refused before the handler runs).
#[test]
fn test_add_without_a_harp_id_is_refused() {
    let mut task = Task::new();
    let blank = TaskCommand::from(AddTask {
        harp_id: " ".to_string(),
        ..add("Ship it")
    });
    let book = CommandBook::command_of(Cover::natural(TASK_DOMAIN, " "), &blank);
    let refused = match task.try_run(book).map_err(|failure| *failure) {
        Ok(Answer::Refused(rejected)) => said_of(&rejected),
        other => panic!("refused, not {}", other.is_ok()),
    };
    assert_eq!(Err(refused), self::refused(TaskRejection::HarpIdRequired));
}

#[test]
fn test_add_naming_another_harp_than_its_stream_is_refused() {
    // The stream's root is derived from the harp id; a task under another
    // harp would take this harp id and leave its own free.
    let mut task = Task::new();
    assert_eq!(
        task.run(AddTask {
            harp_id: "other-harp".to_string(),
            ..add("Ship it")
        }),
        Err((
            not_its_stream(),
            [
                (
                    "input_type".to_string(),
                    "ctxloom.tasks.v1.AddTask".to_string()
                ),
                ("key".to_string(), "other-harp".to_string()),
                (
                    "stream".to_string(),
                    format!("tasks/{}", ids::compute_root(TASK_DOMAIN, HARP).unwrap())
                )
            ]
            .into()
        ))
    );
}

// The session an add came from is trimmed, as its text, status, trigger
// and harp id are.
#[test]
fn test_add_trims_its_origin_session() {
    let mut task = Task::new();
    let events = task
        .run(AddTask {
            origin_session: Some("  calm-otter \n".to_string()),
            ..add("Ship it")
        })
        .unwrap();
    let TaskEvent::TaskAdded(added) = &events[0] else {
        panic!("{events:?}")
    };
    assert_eq!(added.origin_session, "calm-otter");
    assert_eq!(task.state().origin_session, "calm-otter");
}

#[test]
fn test_add_without_text_is_refused() {
    assert_eq!(
        Task::new().run(add("  \n ")),
        refused(TaskRejection::TextRequired)
    );
}

#[test]
fn test_add_deferred_without_a_trigger_is_refused() {
    assert_eq!(
        Task::new().run(AddTask {
            status: Some(DEFERRED.to_string()),
            trigger: None,
            ..add("Revisit")
        }),
        refused(TaskRejection::TriggerRequired)
    );
}

#[test]
fn test_a_status_starting_with_the_class_sigil_is_refused() {
    let reserved = || {
        refused(TaskRejection::StatusReserved {
            status: "@open".to_string(),
        })
    };
    assert_eq!(
        Task::new().run(AddTask {
            status: Some("@open".to_string()),
            ..add("Ship it")
        }),
        reserved()
    );
    assert_eq!(Task::added("Ship it").run(status("@open", "")), reserved());
}

#[test]
fn test_set_status_without_a_status_is_refused() {
    assert_eq!(
        Task::added("Ship it").run(status("", "")),
        refused(TaskRejection::StatusRequired)
    );
}

#[test]
fn test_deferring_a_task_with_no_trigger_is_refused() {
    assert_eq!(
        Task::added("Ship it").run(status(DEFERRED, "")),
        refused(TaskRejection::TriggerRequired)
    );
}

#[test]
fn test_edit_text_to_nothing_is_refused() {
    assert_eq!(
        Task::added("Ship it").run(EditText {
            text: " ".to_string()
        }),
        refused(TaskRejection::TextRequired)
    );
}

#[test]
fn test_retag_without_a_tag_is_refused() {
    assert_eq!(
        Task::added("Ship it").run(retag(&[], &[])),
        refused(TaskRejection::TagRequired)
    );
}

// What the aggregate refuses of a command alone, check refuses too, before
// any stream is read; what needs the stream (a harp taken, a trigger held)
// it leaves to the aggregate.
#[test]
fn test_check_refuses_what_decide_refuses_of_a_command_alone() {
    let refused_alone: Vec<(TaskCommand, TaskRejection)> = vec![
        (add("  \n ").into(), TaskRejection::TextRequired),
        (
            AddTask {
                status: Some(DEFERRED.to_string()),
                trigger: None,
                ..add("Revisit")
            }
            .into(),
            TaskRejection::TriggerRequired,
        ),
        (
            AddTask {
                status: Some("@open".to_string()),
                ..add("Ship it")
            }
            .into(),
            TaskRejection::StatusReserved {
                status: "@open".to_string(),
            },
        ),
        (status("", "").into(), TaskRejection::StatusRequired),
        (
            status("@open", "").into(),
            TaskRejection::StatusReserved {
                status: "@open".to_string(),
            },
        ),
        (
            EditText {
                text: " ".to_string(),
            }
            .into(),
            TaskRejection::TextRequired,
        ),
        (retag(&[], &[]).into(), TaskRejection::TagRequired),
    ];
    for (command, rejection) in refused_alone {
        assert_eq!(check(&command), Err(rejection.clone()), "{command:?}");
        assert_eq!(
            Task::added("Ship it").run(command.clone()),
            refused(match command {
                TaskCommand::AddTask(_) => TaskRejection::TaskExists {
                    harp_id: HARP.to_string(),
                },
                _ => rejection.clone(),
            }),
            "the aggregate, on a task held"
        );
        if let TaskCommand::AddTask(_) = command {
            assert_eq!(
                Task::new().run(command),
                refused(rejection),
                "the aggregate, fresh"
            );
        }
    }
}

#[test]
fn test_every_command_to_a_missing_task_is_refused() {
    let commands: Vec<TaskCommand> = vec![
        status(TO_DO, "").into(),
        EditText {
            text: "x".to_string(),
        }
        .into(),
        retag(&["x"], &[]).into(),
        RemoveTask {
            reason: RemovalReason::Removed,
        }
        .into(),
    ];
    for command in commands {
        assert_eq!(Task::new().run(command), refused(TaskRejection::NoTask));
    }
}

#[test]
fn test_every_command_to_a_removed_task_is_refused() {
    let commands: Vec<TaskCommand> = vec![
        status(TO_DO, "").into(),
        EditText {
            text: "x".to_string(),
        }
        .into(),
        retag(&["x"], &[]).into(),
        RemoveTask {
            reason: RemovalReason::Removed,
        }
        .into(),
    ];
    for command in commands {
        let mut task = Task::added("Ship it");
        task.run(RemoveTask {
            reason: RemovalReason::Removed,
        })
        .unwrap();
        assert_eq!(
            task.run(command),
            refused(TaskRejection::Removed {
                harp_id: HARP.to_string()
            })
        );
    }
}

// ------------------------------------------------------------ the wire

// A payload that is no domain value is malformed input: a bug the router
// answers PAYLOAD_UNDECODABLE, never a refusal (decision 14.37).
#[test]
fn test_a_removal_without_a_reason_is_undecodable_a_bug_not_a_refusal() {
    let mut task = Task::added("Ship it");
    let unspecified = pack(&tasks_proto::v1::RemoveTask { reason: 0 });
    let failure = match task.try_run(book(unspecified)) {
        Err(failure) => *failure,
        Ok(_) => panic!("an unspecified reason is no domain value: not applied"),
    };
    assert_eq!(failure.recovery(), Recovery::Bug);
    let Failure::Kernel(KernelError::Router(error)) = failure else {
        panic!("the router's: {failure:?}");
    };
    assert_eq!(error.code, AngzarrReason::PayloadUndecodable.as_str_name());
    assert!(!task.state().removed);
}

#[test]
fn test_a_retried_command_is_answered_with_its_first_events() {
    let mut task = Task::new();
    let first = with_id(book(TaskCommand::from(add("Ship it")).to_any()), 7);
    let Ok(Answer::Accepted(Handled::Applied(_))) = task.try_run(first.clone()) else {
        panic!("the first send applies");
    };
    let Ok(Answer::Accepted(Handled::Duplicate(original, _))) = task.try_run(first) else {
        panic!("the retry is a duplicate");
    };
    assert_eq!(original.pages.len(), 1);
    assert_eq!(task.pages().len(), 1, "nothing was appended twice");
}

// ------------------------------------------- L: a trigger defers the task
//
// Fix queue L (passthrough-os-review.plan.md), with the human's rulings of
// 2026-10-27: setting a trigger MAKES the task Deferred, overriding its
// status, which is kept and restored when the trigger is cleared; leaving
// Deferred by a status clears the trigger, so a task holds one exactly
// while it is Deferred; a trigger with another status is refused. The
// wire's fields are optional, so a status change tells a trigger left out
// (keep it) from one given empty (clear it); a field given blank is
// refused.

#[test]
fn test_a_trigger_given_alone_defers_the_task_keeping_its_status_to_return_to() {
    let mut task = Task::added("Revisit");
    task.run(status("In Progress", "")).unwrap();
    let events = task.run(set(None, Some(" after v2 "))).unwrap();
    assert_eq!(
        events,
        vec![TaskEvent::StatusChanged(StatusChanged {
            status: DEFERRED.to_string(),
            trigger: "after v2".to_string(),
            at: None,
            deferred_since: None,
            prior_status: "In Progress".to_string(),
        })]
    );
    let state = task.state();
    assert_eq!(state.deferred_since, Some(at(103)), "its recorded_at");
    assert_eq!(
        (state.status.as_str(), state.prior_status.as_str()),
        (DEFERRED, "In Progress")
    );
}

#[test]
fn test_clearing_the_trigger_returns_the_task_to_the_status_it_was_deferred_from() {
    let mut task = Task::added("Revisit");
    task.run(status("In Progress", "")).unwrap();
    task.run(set(None, Some("after v2"))).unwrap();
    let events = task.run(set(None, Some(""))).unwrap();
    assert_eq!(
        events,
        vec![TaskEvent::StatusChanged(StatusChanged {
            status: "In Progress".to_string(),
            trigger: String::new(),
            at: None,
            deferred_since: None,
            prior_status: String::new(),
        })],
        "the trigger and the status to return to are gone"
    );
    assert_eq!(task.state().status, "In Progress");
    assert_eq!(
        task.state().deferred_since,
        Some(at(103)),
        "when it was deferred is kept"
    );
}

#[test]
fn test_deferring_by_name_keeps_the_status_to_return_to_too() {
    let mut task = Task::added("Revisit");
    task.run(status("In Progress", "")).unwrap();
    let events = task.run(status(DEFERRED, "after v2")).unwrap();
    assert_eq!(changed(&events).prior_status, "In Progress");
    task.run(set(None, Some(""))).unwrap();
    assert_eq!(task.state().status, "In Progress");
}

#[test]
fn test_a_trigger_given_with_another_status_is_refused() {
    let refusal = TaskRejection::TriggerWithStatus {
        status: "In Progress".to_string(),
        defers: DEFERRED.to_string(),
    };
    let commands: Vec<TaskCommand> = vec![
        set(Some("In Progress"), Some("after CI is green")).into(),
        set(Some(" In Progress "), Some("after CI is green")).into(),
        AddTask {
            status: Some("In Progress".to_string()),
            trigger: Some("after CI is green".to_string()),
            ..add("Revisit")
        }
        .into(),
    ];
    for command in commands {
        assert_eq!(check(&command), Err(refusal.clone()), "check {command:?}");
        let mut task = match command {
            TaskCommand::AddTask(_) => Task::new(),
            _ => Task::added("Revisit"),
        };
        assert_eq!(
            task.run(command.clone()),
            refused(refusal.clone()),
            "the aggregate {command:?}"
        );
    }
}

#[test]
fn test_a_trigger_given_with_the_deferring_status_defers_the_task() {
    let mut task = Task::added("Revisit");
    task.run(status("In Progress", "")).unwrap();
    let events = task
        .run(set(Some(DEFERRED), Some("after CI is green")))
        .unwrap();
    let changed = changed(&events);
    assert_eq!(
        (changed.status.as_str(), changed.trigger.as_str()),
        (DEFERRED, "after CI is green")
    );
    assert_eq!(changed.prior_status, "In Progress");
}

#[test]
fn test_a_new_trigger_on_a_deferred_task_keeps_the_status_to_return_to() {
    let mut task = Task::added("Revisit");
    task.run(status("In Progress", "")).unwrap();
    task.run(set(None, Some("after v2"))).unwrap();
    task.run(set(None, Some("after v3"))).unwrap();
    let state = task.state();
    assert_eq!(state.trigger, "after v3");
    assert_eq!(state.prior_status, "In Progress", "not Deferred");
}

#[test]
fn test_clearing_the_trigger_with_a_status_moves_the_task_to_that_status() {
    let mut task = Task::added("Revisit");
    task.run(set(None, Some("after v2"))).unwrap();
    let events = task.run(set(Some("Done"), Some(""))).unwrap();
    let changed = changed(&events);
    assert_eq!(
        (changed.status.as_str(), changed.trigger.as_str()),
        ("Done", "")
    );
    assert_eq!(changed.prior_status, "");
}

#[test]
fn test_leaving_deferred_by_status_drops_the_status_to_return_to() {
    let mut task = Task::added("Revisit");
    task.run(status("In Progress", "")).unwrap();
    task.run(set(None, Some("after v2"))).unwrap();
    let events = task.run(status("Done", "")).unwrap();
    let changed = changed(&events);
    assert_eq!(
        changed.trigger, "",
        "cleared: only a Deferred task holds one"
    );
    assert_eq!(changed.prior_status, "");
}

#[test]
fn test_clearing_a_trigger_the_task_does_not_hold_changes_nothing() {
    let mut task = Task::added("Revisit");
    assert_eq!(task.run(set(None, Some(""))), Ok(Vec::new()));
}

#[test]
fn test_deferring_while_clearing_the_trigger_is_refused() {
    let mut task = Task::added("Revisit");
    task.run(set(None, Some("after v2"))).unwrap();
    assert_eq!(
        task.run(set(Some(DEFERRED), Some(""))),
        refused(TaskRejection::TriggerRequired)
    );
}

#[test]
fn test_a_task_added_with_a_trigger_is_added_deferred() {
    let mut task = Task::new();
    let events = task
        .run(AddTask {
            trigger: Some("after v2".to_string()),
            ..add("Revisit")
        })
        .unwrap();
    let [TaskEvent::TaskAdded(added)] = events.as_slice() else {
        panic!("{events:?}")
    };
    assert_eq!(added.status, DEFERRED);
    assert_eq!(added.deferred_since, None, "an add copies no instant");
    assert_eq!(added.prior_status, TO_DO, "the status it returns to");
    assert_eq!(task.state().deferred_since, Some(at(101)));
}

#[test]
fn test_a_task_added_deferred_by_name_returns_to_to_do() {
    let mut task = Task::new();
    task.run(AddTask {
        status: Some(DEFERRED.to_string()),
        trigger: Some("after v2".to_string()),
        ..add("Revisit")
    })
    .unwrap();
    assert_eq!(task.state().prior_status, TO_DO);
}

#[test]
fn test_a_task_added_without_a_trigger_has_no_status_to_return_to() {
    let mut task = Task::added("Ship it");
    assert_eq!(task.state().prior_status, "");
    let events = task.run(status("Done", "")).unwrap();
    assert_eq!(changed(&events).prior_status, "");
}

#[test]
fn test_a_field_given_blank_is_refused_never_read_as_left_out() {
    let blank = |field: &str| TaskRejection::Blank {
        field: field.to_string(),
    };
    let commands: Vec<(TaskCommand, TaskRejection)> = vec![
        (
            AddTask {
                status: Some(" ".to_string()),
                ..add("Ship it")
            }
            .into(),
            blank("status"),
        ),
        (
            AddTask {
                trigger: Some("".to_string()),
                ..add("Ship it")
            }
            .into(),
            blank("trigger"),
        ),
        (
            AddTask {
                origin_session: Some(" \n".to_string()),
                ..add("Ship it")
            }
            .into(),
            blank("origin_session"),
        ),
        (set(Some(""), None).into(), blank("status")),
        (set(Some(" "), Some("after v2")).into(), blank("status")),
        // A trigger given blank but not empty is no clearing: refused.
        (set(None, Some("  ")).into(), blank("trigger")),
    ];
    for (command, rejection) in commands {
        assert_eq!(check(&command), Err(rejection.clone()), "check {command:?}");
        let mut task = match command {
            TaskCommand::AddTask(_) => Task::new(),
            _ => Task::added("Ship it"),
        };
        assert_eq!(
            task.run(command.clone()),
            refused(rejection),
            "the aggregate {command:?}"
        );
    }
}

#[test]
fn test_an_add_leaving_its_fields_out_is_to_do_with_no_trigger_or_session() {
    let mut task = Task::new();
    task.run(AddTask {
        origin_session: None,
        ..add("Ship it")
    })
    .unwrap();
    let state = task.state();
    assert_eq!(
        (
            state.status.as_str(),
            state.trigger.as_str(),
            state.origin_session.as_str()
        ),
        (TO_DO, "", "")
    );
}

#[test]
fn test_a_status_change_giving_neither_a_status_nor_a_trigger_is_refused() {
    assert_eq!(
        Task::added("Ship it").run(set(None, None)),
        refused(TaskRejection::StatusRequired)
    );
}

// ------------------------------------- the statuses the command carries
//
// The domain names no status: which one a trigger defers a task to, and
// which one a task starts in, are the command's, resolved by the
// application from the configured taxonomy.

/// An add under a taxonomy whose deferring status is Parked and whose
/// initial one is Backlog.
fn add_parked(text: &str) -> AddTask {
    AddTask {
        defers: "Parked".to_string(),
        blocks: "Obstructed".to_string(),
        initial: "Backlog".to_string(),
        ..add(text)
    }
}

/// A status change under the same taxonomy.
fn set_parked(status: Option<&str>, trigger: Option<&str>) -> SetStatus {
    SetStatus {
        defers: "Parked".to_string(),
        blocks: "Obstructed".to_string(),
        initial: "Backlog".to_string(),
        ..set(status, trigger)
    }
}

#[test]
fn test_an_add_takes_its_initial_and_deferring_statuses_from_the_command() {
    let mut task = Task::new();
    task.run(add_parked("Ship it")).unwrap();
    assert_eq!(task.state().status, "Backlog");
    let mut task = Task::new();
    let events = task
        .run(AddTask {
            trigger: Some("after v2".to_string()),
            ..add_parked("Revisit")
        })
        .unwrap();
    let [TaskEvent::TaskAdded(added)] = events.as_slice() else {
        panic!("{events:?}")
    };
    assert_eq!(
        (added.status.as_str(), added.prior_status.as_str()),
        ("Parked", "Backlog")
    );
    assert_eq!(added.deferred_since, None, "an add copies no instant");
    assert_eq!(task.state().deferred_since, Some(at(101)));
}

#[test]
fn test_a_status_change_defers_to_and_needs_a_trigger_for_the_commands_deferring_status() {
    let mut task = Task::new();
    task.run(add_parked("Revisit")).unwrap();
    assert_eq!(
        task.run(set_parked(Some("Parked"), None)),
        refused(TaskRejection::TriggerRequired)
    );
    let events = task.run(set_parked(Some(DEFERRED), None)).unwrap();
    assert_eq!(
        changed(&events).deferred_since,
        None,
        "Deferred is an ordinary status here"
    );
    let events = task.run(set_parked(None, Some("after v2"))).unwrap();
    let changed = changed(&events);
    assert_eq!(
        (changed.status.as_str(), changed.prior_status.as_str()),
        ("Parked", DEFERRED)
    );
    assert_eq!(
        changed.deferred_since, None,
        "a status change copies no instant"
    );
    assert_eq!(task.state().deferred_since, Some(at(104)));
    assert_eq!(
        task.run(set_parked(Some(DEFERRED), Some("after v3"))),
        refused(TaskRejection::TriggerWithStatus {
            status: DEFERRED.to_string(),
            defers: "Parked".to_string(),
        })
    );
}

#[test]
fn test_a_command_without_its_statuses_is_refused() {
    let unresolved = |field: &str| TaskRejection::Unresolved {
        field: field.to_string(),
    };
    let commands: Vec<(TaskCommand, TaskRejection)> = vec![
        (
            AddTask {
                defers: String::new(),
                blocks: String::new(),
                ..add("Ship it")
            }
            .into(),
            unresolved("defers"),
        ),
        (
            AddTask {
                initial: " ".to_string(),
                ..add("Ship it")
            }
            .into(),
            unresolved("initial"),
        ),
        (
            SetStatus {
                defers: String::new(),
                blocks: String::new(),
                ..status("Done", "")
            }
            .into(),
            unresolved("defers"),
        ),
        (
            SetStatus {
                initial: String::new(),
                ..status("Done", "")
            }
            .into(),
            unresolved("initial"),
        ),
    ];
    for (command, rejection) in commands {
        assert_eq!(check(&command), Err(rejection.clone()), "check {command:?}");
        let mut task = match command {
            TaskCommand::AddTask(_) => Task::new(),
            _ => Task::added("Ship it"),
        };
        assert_eq!(
            task.run(command.clone()),
            refused(rejection),
            "the aggregate {command:?}"
        );
    }
}

// ------------------------------------------------------------ notes
//
// A note is a remark on a task, kept apart from its text: numbered within
// its task from 1 (decide assigns the id; one removed is never given
// again), saying which session added it and when, and which last edited it
// and when. Each note event carries its one note; its instants are its
// page's `recorded_at`.

/// A note of `text`, added in the session calm-otter.
fn note(text: &str) -> AddNote {
    AddNote {
        text: text.to_string(),
        origin_session: Some("calm-otter".to_string()),
    }
}

/// Note `id`'s text replaced by `text`, in the session brisk-heron.
fn edit_note(id: u32, text: &str) -> EditNote {
    EditNote {
        id,
        text: text.to_string(),
        session: Some("brisk-heron".to_string()),
    }
}

/// The ids of the notes the task holds, in order.
fn note_ids(task: &Task) -> Vec<u32> {
    task.state().notes.iter().map(|note| note.id).collect()
}

#[test]
fn test_a_note_added_is_note_1_with_its_session_created_at_its_recorded_at() {
    let mut task = Task::added("Ship it");
    let events = task
        .run(AddNote {
            text: " Checked the lock file ".to_string(),
            origin_session: Some(" calm-otter ".to_string()),
        })
        .unwrap();
    assert_eq!(
        events,
        vec![TaskEvent::NoteAdded(NoteAdded {
            id: 1,
            text: "Checked the lock file".to_string(),
            origin_session: "calm-otter".to_string(),
        })]
    );
    let state = task.state();
    assert_eq!(
        state.notes,
        vec![Note {
            id: 1,
            text: "Checked the lock file".to_string(),
            origin_session: "calm-otter".to_string(),
            created_at: at(102),
            edited_at: None,
            edited_session: String::new(),
        }]
    );
    assert_eq!(state.last_note_id, 1);
    assert_eq!(state.text, "Ship it", "the task's text is untouched");
}

#[test]
fn test_each_note_added_is_given_the_next_id() {
    let mut task = Task::added("Ship it");
    task.run(note("First")).unwrap();
    let events = task.run(note("Second")).unwrap();
    assert_eq!(
        events,
        vec![TaskEvent::NoteAdded(NoteAdded {
            id: 2,
            text: "Second".to_string(),
            origin_session: "calm-otter".to_string(),
        })]
    );
    assert_eq!(note_ids(&task), [1, 2]);
}

#[test]
fn test_a_note_added_with_no_session_names_none() {
    let mut task = Task::added("Ship it");
    task.run(AddNote {
        origin_session: None,
        ..note("First")
    })
    .unwrap();
    assert_eq!(task.state().notes[0].origin_session, "");
}

#[test]
fn test_an_edit_replaces_a_notes_text_and_records_when_and_by_whom() {
    let mut task = Task::added("Ship it");
    task.run(note("First")).unwrap();
    task.run(note("Second")).unwrap();
    let events = task.run(edit_note(1, " First, revised ")).unwrap();
    assert_eq!(
        events,
        vec![TaskEvent::NoteEdited(NoteEdited {
            id: 1,
            text: "First, revised".to_string(),
            session: "brisk-heron".to_string(),
        })]
    );
    let notes = task.state().notes;
    assert_eq!(
        notes[0],
        Note {
            id: 1,
            text: "First, revised".to_string(),
            origin_session: "calm-otter".to_string(),
            created_at: at(102),
            edited_at: Some(at(104)),
            edited_session: "brisk-heron".to_string(),
        },
        "its author and creation kept"
    );
    assert_eq!(notes[1].text, "Second", "the other note untouched");
    assert_eq!(notes[1].edited_at, None);
}

#[test]
fn test_an_edit_naming_no_session_records_when_and_no_editor() {
    let mut task = Task::added("Ship it");
    task.run(note("First")).unwrap();
    task.run(edit_note(1, "First, by someone")).unwrap();
    task.run(EditNote {
        session: None,
        ..edit_note(1, "First, by no one")
    })
    .unwrap();
    let edited = &task.state().notes[0];
    assert_eq!(edited.edited_at, Some(at(104)));
    assert_eq!(edited.edited_session, "", "the last edit named none");
}

// An edit leaving a note's text as it is (once trimmed) records nothing,
// as a retag that changes nothing does: the note keeps its last edit,
// whatever session the edit names. What it refuses it still refuses.
#[test]
fn test_an_edit_leaving_a_notes_text_as_it_is_records_nothing() {
    let mut task = Task::added("Ship it");
    task.run(note("First")).unwrap();
    assert_eq!(task.run(edit_note(1, " First ")).unwrap(), Vec::new());
    let unedited = &task.state().notes[0];
    assert_eq!(
        (unedited.edited_at, unedited.edited_session.as_str()),
        (None, ""),
        "never edited"
    );
    task.run(edit_note(1, "First, revised")).unwrap();
    let again = EditNote {
        session: Some("quiet-wren".to_string()),
        ..edit_note(1, "First, revised")
    };
    assert_eq!(task.run(again).unwrap(), Vec::new());
    let edited = &task.state().notes[0];
    assert_eq!(
        (edited.edited_at, edited.edited_session.as_str()),
        (Some(at(104)), "brisk-heron"),
        "the last edit that changed it"
    );
    assert_eq!(
        task.run(EditNote {
            session: Some(" ".to_string()),
            ..edit_note(1, "First, revised")
        }),
        refused(TaskRejection::Blank {
            field: "session".to_string()
        })
    );
    task.run(RemoveTask {
        reason: RemovalReason::Removed,
    })
    .unwrap();
    assert_eq!(
        task.run(edit_note(1, "First, revised")),
        refused(TaskRejection::Removed {
            harp_id: HARP.to_string()
        })
    );
}

#[test]
fn test_a_removal_drops_the_note_and_keeps_the_rest() {
    let mut task = Task::added("Ship it");
    for text in ["First", "Second", "Third"] {
        task.run(note(text)).unwrap();
    }
    let events = task.run(RemoveNote { id: 2 }).unwrap();
    assert_eq!(events, vec![TaskEvent::NoteRemoved(NoteRemoved { id: 2 })]);
    assert_eq!(note_ids(&task), [1, 3]);
}

#[test]
fn test_a_removed_notes_id_is_never_given_again() {
    let mut task = Task::added("Ship it");
    task.run(note("First")).unwrap();
    task.run(note("Second")).unwrap();
    task.run(RemoveNote { id: 2 }).unwrap();
    task.run(note("Third")).unwrap();
    assert_eq!(note_ids(&task), [1, 3]);
    assert_eq!(task.state().last_note_id, 3);
}

#[test]
fn test_an_edit_or_removal_of_a_note_the_task_does_not_hold_is_refused() {
    let mut task = Task::added("Ship it");
    task.run(note("First")).unwrap();
    task.run(RemoveNote { id: 1 }).unwrap();
    // Never given (0 never is), given and removed, not given yet.
    for id in [0, 1, 2] {
        assert_eq!(
            task.run(edit_note(id, "x")),
            refused(TaskRejection::NoNote { id })
        );
        assert_eq!(
            task.run(RemoveNote { id }),
            refused(TaskRejection::NoNote { id })
        );
    }
}

#[test]
fn test_a_note_without_text_is_refused_added_or_edited() {
    let mut task = Task::added("Ship it");
    assert_eq!(task.run(note(" \n ")), refused(TaskRejection::TextRequired));
    task.run(note("First")).unwrap();
    assert_eq!(
        task.run(edit_note(1, " ")),
        refused(TaskRejection::TextRequired)
    );
}

#[test]
fn test_a_note_session_given_blank_is_refused_never_read_as_left_out() {
    let blank = |field: &str| TaskRejection::Blank {
        field: field.to_string(),
    };
    let mut task = Task::added("Ship it");
    assert_eq!(
        task.run(AddNote {
            origin_session: Some(" ".to_string()),
            ..note("First")
        }),
        refused(blank("origin_session"))
    );
    task.run(note("First")).unwrap();
    assert_eq!(
        task.run(EditNote {
            session: Some(String::new()),
            ..edit_note(1, "x")
        }),
        refused(blank("session"))
    );
}

#[test]
fn test_every_note_command_to_a_missing_task_is_refused() {
    let commands: Vec<TaskCommand> = vec![
        note("x").into(),
        edit_note(1, "x").into(),
        RemoveNote { id: 1 }.into(),
    ];
    for command in commands {
        assert_eq!(Task::new().run(command), refused(TaskRejection::NoTask));
    }
}

#[test]
fn test_every_note_command_to_a_removed_task_is_refused() {
    let commands: Vec<TaskCommand> = vec![
        note("x").into(),
        edit_note(1, "x").into(),
        RemoveNote { id: 1 }.into(),
    ];
    for command in commands {
        let mut task = Task::added("Ship it");
        task.run(note("First")).unwrap();
        task.run(RemoveTask {
            reason: RemovalReason::Removed,
        })
        .unwrap();
        assert_eq!(
            task.run(command),
            refused(TaskRejection::Removed {
                harp_id: HARP.to_string()
            })
        );
    }
}

// What a note command carries alone (its text, its session) check refuses
// too; whether the note exists is the stream's to say.
#[test]
fn test_check_refuses_what_decide_refuses_of_a_note_command_alone() {
    let refused_alone: Vec<(TaskCommand, TaskRejection)> = vec![
        (note(" ").into(), TaskRejection::TextRequired),
        (edit_note(1, " ").into(), TaskRejection::TextRequired),
        (
            AddNote {
                origin_session: Some(" ".to_string()),
                ..note("x")
            }
            .into(),
            TaskRejection::Blank {
                field: "origin_session".to_string(),
            },
        ),
        (
            EditNote {
                session: Some(" ".to_string()),
                ..edit_note(1, "x")
            }
            .into(),
            TaskRejection::Blank {
                field: "session".to_string(),
            },
        ),
    ];
    for (command, rejection) in refused_alone {
        assert_eq!(check(&command), Err(rejection), "{command:?}");
    }
    for command in [
        TaskCommand::from(note("x")),
        edit_note(7, "x").into(),
        RemoveNote { id: 7 }.into(),
    ] {
        assert_eq!(check(&command), Ok(()), "{command:?}");
    }
}

// ------------------------------------------------ the event's instant
//
// An event's instant is its page's `recorded_at` (the owner's ruling,
// 2026-11-01): a new event copies none into its payload. An event written
// before the ruling carries its `at`, read in preference. At decide time
// the kernel hands an applier the metadata it stamps the decision's own
// events with, so the task decided is the task replayed, for old events
// and new ones alike.

/// An implementation of the task's interface deciding with the task's own
/// rules and folding with its own appliers, each decision's continuation
/// keeping the task it decided ([`DECIDED`]): the task as the kernel folds
/// it at decide time. It takes an add, a status change and a text edit.
#[derive(Clone, Debug, Default, PartialEq)]
struct Probe {
    task: DefaultTask,
}

std::thread_local! {
    /// Each task a probe's decision left, its events folded at decide time.
    static DECIDED: std::cell::RefCell<Vec<TaskState>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Keep `probe`'s task as the decision left it.
fn keep(probe: &Probe) {
    DECIDED.with(|decided| decided.borrow_mut().push(probe.task.state().clone()));
}

/// What a probe is sent beyond an add, a status change and a text edit.
const PROBED: &str = "the probe takes an add, a status change and a text edit";

impl crate::domain::Task for Probe {
    fn add_task(
        &self,
        cmd: &AddTask,
        ctx: &Context,
    ) -> Result<AddTaskEmits<Self>, Failed<AddTaskRefuses>> {
        let added = crate::task_added(self.task.state(), ctx.command.had_prior_events, cmd)
            .unwrap_or_else(|_| panic!("the probe's commands are accepted"));
        Ok(
            AddTaskEmits::from(added).then(|probe: &Probe, _: &Context| {
                keep(probe);
                Ok(AddTaskEmits::none())
            }),
        )
    }

    fn set_status(
        &self,
        cmd: &SetStatus,
        _ctx: &Context,
    ) -> Result<SetStatusEmits<Self>, Failed<SetStatusRefuses>> {
        let changed = crate::status_changed(self.task.state(), cmd)
            .unwrap_or_else(|_| panic!("the probe's commands are accepted"));
        Ok(changed.map_or_else(SetStatusEmits::none, Into::into).then(
            |probe: &Probe, _: &Context| {
                keep(probe);
                Ok(SetStatusEmits::none())
            },
        ))
    }

    fn edit_text(
        &self,
        cmd: &EditText,
        _ctx: &Context,
    ) -> Result<EditTextEmits<Self>, Failed<EditTextRefuses>> {
        let edited = crate::text_edited(self.task.state(), cmd)
            .unwrap_or_else(|_| panic!("the probe's commands are accepted"));
        Ok(
            EditTextEmits::from(edited).then(|probe: &Probe, _: &Context| {
                keep(probe);
                Ok(EditTextEmits::none())
            }),
        )
    }

    fn retag(&self, _: &Retag, _: &Context) -> Result<RetagEmits<Self>, Failed<RetagRefuses>> {
        unreachable!("{PROBED}")
    }

    fn remove_task(
        &self,
        _: &RemoveTask,
        _: &Context,
    ) -> Result<RemoveTaskEmits<Self>, Failed<RemoveTaskRefuses>> {
        unreachable!("{PROBED}")
    }

    fn add_note(
        &self,
        _: &AddNote,
        _: &Context,
    ) -> Result<AddNoteEmits<Self>, Failed<AddNoteRefuses>> {
        unreachable!("{PROBED}")
    }

    fn edit_note(
        &self,
        _: &EditNote,
        _: &Context,
    ) -> Result<EditNoteEmits<Self>, Failed<EditNoteRefuses>> {
        unreachable!("{PROBED}")
    }

    fn remove_note(
        &self,
        _: &RemoveNote,
        _: &Context,
    ) -> Result<RemoveNoteEmits<Self>, Failed<RemoveNoteRefuses>> {
        unreachable!("{PROBED}")
    }

    fn apply_task_added(state: &mut Self, event: &TaskAdded, page: &PageContext<'_>) {
        DefaultTask::apply_task_added(&mut state.task, event, page);
    }

    fn apply_status_changed(state: &mut Self, event: &StatusChanged, page: &PageContext<'_>) {
        DefaultTask::apply_status_changed(&mut state.task, event, page);
    }

    fn apply_text_edited(state: &mut Self, event: &TextEdited, page: &PageContext<'_>) {
        DefaultTask::apply_text_edited(&mut state.task, event, page);
    }

    fn apply_retagged(state: &mut Self, event: &Retagged, page: &PageContext<'_>) {
        DefaultTask::apply_retagged(&mut state.task, event, page);
    }

    fn apply_task_removed(state: &mut Self, event: &TaskRemoved, page: &PageContext<'_>) {
        DefaultTask::apply_task_removed(&mut state.task, event, page);
    }

    fn apply_note_added(state: &mut Self, event: &NoteAdded, page: &PageContext<'_>) {
        DefaultTask::apply_note_added(&mut state.task, event, page);
    }

    fn apply_note_edited(state: &mut Self, event: &NoteEdited, page: &PageContext<'_>) {
        DefaultTask::apply_note_edited(&mut state.task, event, page);
    }

    fn apply_note_removed(state: &mut Self, event: &NoteRemoved, page: &PageContext<'_>) {
        DefaultTask::apply_note_removed(&mut state.task, event, page);
    }

    fn snapshot(&self) -> Option<crate::domain::TaskState> {
        self.task.snapshot()
    }

    fn restore(
        &mut self,
        anchor: crate::domain::TaskState,
    ) -> Result<(), coded_diagnostic::Report> {
        self.task.restore(anchor)
    }
}

/// The task's stream, decided by a [`Probe`]: each command one second
/// after the last (from second 101), as [`Task`]'s.
fn probe() -> Harness<crate::adapters::Task<Probe>> {
    let mut registry = Registry::new();
    crate::register_task(&mut registry, Probe::default).unwrap();
    Harness::new(registry, cover()).with_samples(Samples::starting_at(100))
}

/// `command` decided on `probe`'s stream: the task its decision left, its
/// events folded at decide time, and the task replayed from the store
/// after.
fn decided_and_replayed(
    probe: &mut Harness<crate::adapters::Task<Probe>>,
    command: impl Into<TaskCommand>,
) -> (TaskState, TaskState) {
    DECIDED.with(|decided| decided.borrow_mut().clear());
    probe.when(command).events();
    let decided = DECIDED.with(|decided| decided.take());
    let [decided] = <[TaskState; 1]>::try_from(decided).expect("one decision");
    (decided, probe.state().task.state().clone())
}

/// The `recorded_at` of `probe`'s stored page at `sequence`.
fn recorded_at(probe: &Harness<crate::adapters::Task<Probe>>, sequence: usize) -> Timestamp {
    probe.pages()[sequence]
        .meta
        .as_ref()
        .and_then(|meta| meta.recorded_at)
        .expect("a stored page is stamped")
}

// A new event copies no instant: the task's times are its page's
// recorded_at, at decide time as at replay.
#[test]
fn new_events_carry_no_instant_and_are_folded_at_their_recorded_at() {
    let mut task = probe();
    let (decided, replayed) = decided_and_replayed(&mut task, add("Write the tour"));
    assert_eq!(decided, replayed, "the task decided is the task replayed");
    assert_eq!(
        (replayed.created_at, replayed.status_set_at),
        (recorded_at(&task, 0), recorded_at(&task, 0))
    );
    let (decided, replayed) =
        decided_and_replayed(&mut task, status(DEFERRED, "after the release"));
    assert_eq!(decided, replayed, "the task decided is the task replayed");
    assert_eq!(replayed.status_set_at, recorded_at(&task, 1));
    assert_eq!(
        replayed.deferred_since,
        Some(replayed.status_set_at),
        "deferred at the instant its status was set"
    );
    assert_eq!(replayed.created_at, recorded_at(&task, 0));
    for page in task.pages() {
        match TaskEvent::from_any(&event_of(&page)).unwrap() {
            TaskEvent::TaskAdded(added) => assert_eq!(added.at, None),
            TaskEvent::StatusChanged(changed) => assert_eq!(changed.at, None),
            other => panic!("an add and a status change, not {other:?}"),
        }
    }
}

// An event written before the ruling carries its instant, read in
// preference to its page's (here a later one, so the two are told apart);
// a new decision on such a stream decides the task it replays.
#[test]
fn old_events_are_folded_at_the_instant_they_carry() {
    let mut task = probe();
    task.given([
        TaskAdded {
            harp_id: HARP.to_string(),
            text: "Revisit".to_string(),
            status: TO_DO.to_string(),
            trigger: String::new(),
            tags: Vec::new(),
            origin_session: "calm-otter".to_string(),
            at: Some(at(7)),
            deferred_since: None,
            prior_status: String::new(),
        }
        .into(),
        StatusChanged {
            status: DEFERRED.to_string(),
            trigger: "after the release".to_string(),
            at: Some(at(9)),
            deferred_since: Some(at(9)),
            prior_status: TO_DO.to_string(),
        }
        .into(),
    ]);
    assert_ne!(
        recorded_at(&task, 0),
        at(7),
        "the page's instant is another"
    );
    let held = task.state().task.state().clone();
    assert_eq!(
        (held.created_at, held.status_set_at, held.deferred_since),
        (at(7), at(9), Some(at(9))),
        "the instants the events carry"
    );
    let (decided, replayed) = decided_and_replayed(
        &mut task,
        EditText {
            text: "Revisit soon".to_string(),
        },
    );
    assert_eq!(decided, replayed, "the task decided is the task replayed");
    assert_eq!(
        (replayed.created_at, replayed.status_set_at),
        (at(7), at(9))
    );
    let (decided, replayed) = decided_and_replayed(&mut task, status("In Progress", ""));
    assert_eq!(decided, replayed, "the task decided is the task replayed");
    assert_eq!(replayed.created_at, at(7), "the old add's instant");
    assert_eq!(
        replayed.status_set_at,
        recorded_at(&task, 3),
        "the new change's"
    );
    assert_eq!(
        replayed.deferred_since,
        Some(at(9)),
        "kept on leaving Deferred"
    );
}

// A status change copies no deferred_since (ruling R4, 2026-11-01): the
// task's is derived from event time, the recorded_at of the change that
// last deferred it, at decide time as at replay.
#[test]
fn new_status_changes_carry_no_deferred_since_and_derive_it_from_their_recorded_at() {
    let mut task = probe();
    decided_and_replayed(&mut task, add("Revisit"));
    let (decided, replayed) =
        decided_and_replayed(&mut task, status(DEFERRED, "after the release"));
    assert_eq!(decided, replayed, "the task decided is the task replayed");
    assert_eq!(
        replayed.deferred_since,
        Some(recorded_at(&task, 1)),
        "deferred at the change's"
    );
    let (decided, replayed) = decided_and_replayed(&mut task, status(DEFERRED, "when CI is green"));
    assert_eq!(decided, replayed, "the task decided is the task replayed");
    assert_eq!(
        replayed.deferred_since,
        Some(recorded_at(&task, 2)),
        "deferred again: the newer change's"
    );
    let (decided, replayed) = decided_and_replayed(&mut task, status(TO_DO, ""));
    assert_eq!(decided, replayed, "the task decided is the task replayed");
    assert_eq!(
        replayed.deferred_since,
        Some(recorded_at(&task, 2)),
        "kept on leaving Deferred"
    );
    let (decided, replayed) = decided_and_replayed(&mut task, status("In Progress", ""));
    assert_eq!(decided, replayed, "the task decided is the task replayed");
    assert_eq!(
        replayed.deferred_since,
        Some(recorded_at(&task, 2)),
        "kept while it stays out of Deferred"
    );
    for page in task.pages() {
        if let TaskEvent::StatusChanged(changed) = TaskEvent::from_any(&event_of(&page)).unwrap() {
            assert_eq!(changed.deferred_since, None, "{changed:?} copies none");
        }
    }
}

// A status change written before ruling R4 carries its deferred_since,
// read in preference (here earlier than its page's recorded_at, so the
// two are told apart), entering Deferred or leaving it; a new change on
// such a stream derives its own, and decides the task it replays.
#[test]
fn old_status_changes_are_read_at_the_deferred_since_they_carry() {
    let mut task = probe();
    let old_change = |status: &str, trigger: &str, seconds: i64, prior: &str| StatusChanged {
        status: status.to_string(),
        trigger: trigger.to_string(),
        at: Some(at(seconds)),
        deferred_since: Some(at(9)),
        prior_status: prior.to_string(),
    };
    task.given([
        TaskAdded {
            harp_id: HARP.to_string(),
            text: "Revisit".to_string(),
            status: TO_DO.to_string(),
            trigger: String::new(),
            tags: Vec::new(),
            origin_session: "calm-otter".to_string(),
            at: Some(at(7)),
            deferred_since: None,
            prior_status: String::new(),
        }
        .into(),
        old_change(DEFERRED, "after the release", 9, TO_DO).into(),
        old_change(TO_DO, "", 11, "").into(),
    ]);
    assert_ne!(
        recorded_at(&task, 1),
        at(9),
        "the page's instant is another"
    );
    assert_eq!(
        task.state().task.state().deferred_since,
        Some(at(9)),
        "the instant the old events carry"
    );
    let (decided, replayed) = decided_and_replayed(&mut task, status("In Progress", ""));
    assert_eq!(decided, replayed, "the task decided is the task replayed");
    assert_eq!(replayed.deferred_since, Some(at(9)), "kept out of Deferred");
    let (decided, replayed) = decided_and_replayed(&mut task, status(DEFERRED, "after v2"));
    assert_eq!(decided, replayed, "the task decided is the task replayed");
    assert_eq!(
        replayed.deferred_since,
        Some(recorded_at(&task, 4)),
        "deferred anew: the new change's recorded_at"
    );
}

// An add copies no deferred_since either (owner ruling 25): a task added
// Deferred (holding a trigger) is deferred at the add's recorded_at, at
// decide time as at replay, and one added otherwise has never been.
#[test]
fn new_adds_carry_no_deferred_since_and_derive_it_from_their_recorded_at() {
    let mut deferred = probe();
    let (decided, replayed) = decided_and_replayed(
        &mut deferred,
        AddTask {
            trigger: Some("after v2".to_string()),
            ..add("Revisit")
        },
    );
    assert_eq!(decided, replayed, "the task decided is the task replayed");
    assert_eq!(replayed.status, DEFERRED);
    assert_eq!(
        replayed.deferred_since,
        Some(recorded_at(&deferred, 0)),
        "deferred at the add's"
    );
    let mut open = probe();
    let (decided, replayed) = decided_and_replayed(&mut open, add("Write the tour"));
    assert_eq!(decided, replayed, "the task decided is the task replayed");
    assert_eq!(replayed.deferred_since, None, "never deferred");
    for page in deferred.pages().into_iter().chain(open.pages()) {
        let TaskEvent::TaskAdded(added) = TaskEvent::from_any(&event_of(&page)).unwrap() else {
            panic!("an add")
        };
        assert_eq!(added.deferred_since, None, "{added:?} copies none");
    }
}

// An add written before ruling 25 carries its deferred_since, read in
// preference (here earlier than both its own `at` and its page's
// recorded_at, so the three are told apart); a new change on such a stream
// keeps it, and decides the task it replays.
#[test]
fn old_adds_are_read_at_the_deferred_since_they_carry() {
    let mut task = probe();
    task.given([TaskAdded {
        harp_id: HARP.to_string(),
        text: "Revisit".to_string(),
        status: DEFERRED.to_string(),
        trigger: "after the release".to_string(),
        tags: Vec::new(),
        origin_session: "calm-otter".to_string(),
        at: Some(at(7)),
        deferred_since: Some(at(6)),
        prior_status: TO_DO.to_string(),
    }
    .into()]);
    assert_ne!(
        recorded_at(&task, 0),
        at(7),
        "the page's instant is another"
    );
    assert_eq!(
        task.state().task.state().deferred_since,
        Some(at(6)),
        "the deferred_since the old add carries"
    );
    let (decided, replayed) = decided_and_replayed(&mut task, status(TO_DO, ""));
    assert_eq!(decided, replayed, "the task decided is the task replayed");
    assert_eq!(
        replayed.deferred_since,
        Some(at(6)),
        "kept on leaving Deferred"
    );
}

// An import decides each record on a clock stopped at the record's
// instant: its events are recorded at it, carry none of it, and the task
// decided is the task replayed.
#[test]
fn an_import_on_a_clock_pinned_at_the_records_instant_folds_at_it() {
    let task = probe();
    let pinned = |seconds: i64, command: TaskCommand| {
        let sampled = Sampled {
            now: at(seconds),
            command_id: Samples::command_id(u32::try_from(seconds).unwrap()),
        };
        (sampled, CommandBook::command_of(cover(), &command))
    };
    let records = [
        pinned(1, add("Revisit").into()),
        pinned(5, status(DEFERRED, "after the release").into()),
        pinned(9, status("In Progress", "").into()),
    ];
    for (sampled, book) in records {
        DECIDED.with(|decided| decided.borrow_mut().clear());
        Kernel::new(task.registry())
            .handle::<crate::adapters::Task<Probe>, _>(task.store(), book, &sampled)
            .ready()
            .unwrap_or_else(|failure| panic!("applied, not {failure:?}"));
        let decided = DECIDED.with(|decided| decided.take());
        assert_eq!(
            decided,
            [task.state().task.state().clone()],
            "the task decided is the task replayed"
        );
    }
    let replayed = task.state().task.state().clone();
    assert_eq!(
        (
            replayed.created_at,
            replayed.status_set_at,
            replayed.deferred_since
        ),
        (at(1), at(9), Some(at(5))),
        "the records' instants"
    );
    assert_eq!(
        (
            recorded_at(&task, 0),
            recorded_at(&task, 1),
            recorded_at(&task, 2)
        ),
        (at(1), at(5), at(9))
    );
    for page in task.pages() {
        match TaskEvent::from_any(&event_of(&page)).unwrap() {
            TaskEvent::TaskAdded(added) => assert_eq!(added.at, None),
            TaskEvent::StatusChanged(changed) => assert_eq!(changed.at, None),
            other => panic!("an add and status changes, not {other:?}"),
        }
    }
}

/// angzarr-embedded's refusal of a command naming another stream: its code.
fn not_its_stream() -> String {
    spec_coded(AngzarrReason::NotItsStream, []).code.to_string()
}

// ---------------------------------------------------------------- Blocked
//
// `blocks` is a second status entered only with a trigger (the blocker),
// the trigger riding the same field as a revive condition does.

const BLOCKED: &str = "Blocked";

#[test]
fn test_blocking_without_a_blocker_is_refused_by_a_set_and_by_an_add() {
    let mut task = Task::added("Ship it");
    let refusal = task.refusal(status(BLOCKED, ""));
    assert_eq!(said_of(&refusal), said(&TaskRejection::BlockerRequired));
    assert_eq!(said_of(&refusal).0, code!("blocker-required"));
    assert_eq!(task.state().status, TO_DO);

    let refusal = Task::new().refusal(AddTask {
        status: Some(BLOCKED.to_string()),
        ..add("Ship it")
    });
    assert_eq!(said_of(&refusal), said(&TaskRejection::BlockerRequired));
}

#[test]
fn test_blocking_with_a_blocker_records_it_and_the_status_to_return_to() {
    let mut task = Task::added("Ship it");
    let events = task.run(status(BLOCKED, " waiting on legal ")).unwrap();
    assert_eq!(
        events,
        vec![TaskEvent::StatusChanged(StatusChanged {
            status: BLOCKED.to_string(),
            trigger: "waiting on legal".to_string(),
            at: None,
            deferred_since: None,
            prior_status: TO_DO.to_string(),
        })]
    );
    let events = Task::new()
        .run(AddTask {
            status: Some(BLOCKED.to_string()),
            trigger: Some("waiting on legal".to_string()),
            ..add("Ship it")
        })
        .unwrap();
    let TaskEvent::TaskAdded(added) = &events[0] else {
        panic!("{events:?}")
    };
    assert_eq!(added.status, BLOCKED);
    assert_eq!(added.trigger, "waiting on legal");
    assert_eq!(added.prior_status, TO_DO);
}

#[test]
fn test_clearing_the_blocker_returns_to_the_status_blocked_from() {
    let mut task = Task::added("Ship it");
    task.run(status("In Progress", "")).unwrap();
    task.run(status(BLOCKED, "waiting on legal")).unwrap();
    task.run(set(None, Some(""))).unwrap();
    assert_eq!(task.state().status, "In Progress");
    assert_eq!(task.state().trigger, "");
    assert_eq!(
        task.run(set(Some(BLOCKED), Some(""))),
        refused(TaskRejection::BlockerRequired),
        "a clear beside Blocked names no blocker"
    );
}

#[test]
fn test_blocking_again_by_name_keeps_the_blocker_held() {
    let mut task = Task::added("Ship it");
    task.run(status(BLOCKED, "waiting on legal")).unwrap();
    task.run(status(BLOCKED, "")).unwrap();
    assert_eq!(task.state().trigger, "waiting on legal");
}

#[test]
fn test_a_trigger_alone_replaces_the_blocker_of_a_blocked_task_and_defers_any_other() {
    let mut task = Task::added("Ship it");
    task.run(status(BLOCKED, "waiting on legal")).unwrap();
    task.run(set(None, Some("the vendor"))).unwrap();
    assert_eq!(task.state().status, BLOCKED);
    assert_eq!(task.state().trigger, "the vendor");
    assert_eq!(task.state().prior_status, TO_DO);

    let mut other = Task::added("Revisit");
    other.run(set(None, Some("the release"))).unwrap();
    assert_eq!(other.state().status, DEFERRED);
}

#[test]
fn test_moving_between_blocked_and_deferred_needs_a_trigger_given_and_keeps_the_return_status() {
    let mut task = Task::added("Ship it");
    task.run(status(BLOCKED, "waiting on legal")).unwrap();
    assert_eq!(
        task.run(status(DEFERRED, "")),
        refused(TaskRejection::TriggerRequired),
        "the blocker is not carried over as a revive condition"
    );
    task.run(status(DEFERRED, "the release")).unwrap();
    assert_eq!(task.state().prior_status, TO_DO);
    assert_eq!(
        task.run(status(BLOCKED, "")),
        refused(TaskRejection::BlockerRequired)
    );
    task.run(set(None, Some(""))).unwrap();
    assert_eq!(task.state().status, TO_DO);
}

#[test]
fn test_leaving_blocked_by_a_status_clears_the_blocker() {
    let mut task = Task::added("Ship it");
    task.run(status(BLOCKED, "waiting on legal")).unwrap();
    task.run(status("Done", "")).unwrap();
    assert_eq!(task.state().status, "Done");
    assert_eq!(task.state().trigger, "");
}

#[test]
fn test_a_command_naming_no_blocks_status_is_unresolved() {
    let refusal = Task::new().refusal(AddTask {
        blocks: String::new(),
        ..add("Ship it")
    });
    assert_eq!(
        said_of(&refusal),
        said(&TaskRejection::Unresolved {
            field: "blocks".to_string()
        })
    );
}

#[test]
fn test_a_trigger_with_a_status_that_parks_nothing_is_still_refused_naming_defers() {
    let mut task = Task::added("Ship it");
    assert_eq!(
        task.run(set(Some("Done"), Some("later"))),
        refused(TaskRejection::TriggerWithStatus {
            status: "Done".to_string(),
            defers: DEFERRED.to_string(),
        })
    );
}

impl Task {
    /// The store's fold digest of the task streams: what two builds
    /// compare after a store has crossed.
    fn digest(&self) -> Vec<angzarr_embedded::Folded> {
        Kernel::new(self.harness.registry())
            .fold_digest::<TaskAggregate, _>(self.harness.store())
            .ready()
            .expect("the task streams fold")
    }
}

#[test]
fn test_a_task_stream_digest_carries_the_folded_state() {
    let digest = Task::added("Write the tour").digest();
    let [folded] = digest.as_slice() else {
        panic!("one stream, got {digest:?}");
    };
    assert!(folded.state.is_some(), "a digest that carries no state");
}

#[test]
fn test_task_digests_differ_when_the_folded_states_differ() {
    let written = Task::added("Write the tour").digest();
    let rewritten = Task::added("Write the full tour").digest();
    assert_eq!(written[0].head, rewritten[0].head, "the heads are equal");
    assert_ne!(written[0].state, rewritten[0].state);
}

#[test]
fn test_task_digests_of_the_same_events_replayed_are_equal() {
    let edit = || EditText {
        text: "Write the full tour".to_string(),
    };
    let mut first = Task::added("Write the tour");
    first.run(edit()).unwrap();
    let mut second = Task::added("Write the tour");
    second.run(edit()).unwrap();
    assert_eq!(first.digest(), second.digest());
}

#[test]
fn test_a_task_restored_from_its_snapshot_is_the_task_the_fold_made() {
    use crate::domain::Task as _;
    let task = Task::added("Write the tour");
    let folded = task.state();
    let mut restored = DefaultTask::default();
    restored.restore(folded.clone().into()).unwrap();
    assert_eq!(restored.state(), &folded);
    assert_ne!(restored, DefaultTask::default());
}
