//! The use cases, over fake ports and angzarr-ports' in-memory store, run through
//! the kernel as the binary runs them over SQLite.

use crate::english::English;
use crate::fakes::{read_from, At};
use angzarr_embedded::angzarr_ports::memory::MemoryStore;
use angzarr_embedded::v1::event_meta::Causation;
use angzarr_embedded::v1::CommandBook;
use angzarr_embedded::{CommandBookExt, Payload};
use coded_diagnostic::{code, Diagnostic, Report};

use crate::fakes::{
    project, ready, FakeClock, FakeDelay, FakeIdentity, FakeNames, FakeStores, Fault,
};
use crate::{
    task_cover, AppError, ListQuery, NewNote, NewTask, Note, NoteEdit, NoteRemoval, Service,
    StatusChange, TagChange, TaskService, TextEdit, Written, HARP_ATTEMPTS,
};

type Fake = Service<FakeIdentity, FakeStores, FakeNames, FakeClock, FakeDelay>;

/// A service where no project is bound yet, whose store its first write
/// makes, as every store is made.
fn plain(names: &[&str]) -> Fake {
    Service::new(
        FakeIdentity::default(),
        FakeStores::default(),
        FakeNames::of(names),
        FakeClock::default(),
        FakeDelay::default(),
    )
}

/// A service whose project's store permits every tag, so a write is
/// judged by the rules it is about alone.
fn service(names: &[&str]) -> Fake {
    Service::new(
        FakeIdentity::bound(),
        FakeStores::permitting_every_tag(),
        FakeNames::of(names),
        FakeClock::default(),
        FakeDelay::default(),
    )
}

fn new_task(text: &str) -> NewTask {
    NewTask {
        text: text.to_string(),
        ..NewTask::default()
    }
}

fn add(service: &mut Fake, task: NewTask) -> Result<Written, AppError> {
    ready(service.add(task))
}

fn listed(service: &mut Fake, query: ListQuery) -> Vec<String> {
    ready(service.list(query))
        .unwrap()
        .tasks()
        .map(|t| t.harp_id.clone())
        .collect()
}

/// The command ids recorded on `harp`'s events.
fn command_ids(service: &mut Fake, harp: &str) -> Vec<angzarr_embedded::v1::Uuid> {
    let slice = ready(read_from(&service.stores.store, &task_cover(harp), 0))
        .unwrap()
        .expect("the stream");
    slice
        .pages
        .iter()
        .filter_map(|p| match p.meta.as_ref()?.causation.as_ref()? {
            Causation::Command(cause) => cause.command_id.clone(),
            Causation::Fact(_) | Causation::Event(_) => None,
        })
        .collect()
}

// ------------------------------------------------------------ Send

/// Compiles only for a `Send` value.
fn is_send<T: Send>(_: &T) {}

/// What a server generic over the ports and the service relies on: it
/// compiles only if the traits themselves promise `Send` futures, whatever
/// implements them.
fn spawnable<S, T, D>(service: &mut S, stores: &mut T, delay: &mut D)
where
    S: TaskService + Send,
    T: ports::TaskStores + Send,
    D: ports::Delay + Send,
{
    is_send(&service.add(NewTask::default()));
    is_send(&service.tag(TagChange::default()));
    is_send(&service.list(ListQuery::default()));
    is_send(&service.set_status(StatusChange::default()));
    is_send(&service.edit(TextEdit::default()));
    is_send(&service.add_note(NewNote::default()));
    is_send(&service.edit_note(NoteEdit::default()));
    is_send(&service.remove_note(NoteRemoval::default()));
    is_send(&service.show(crate::ShowQuery::default()));
    is_send(&service.summary(crate::Scope::default()));
    is_send(&service.statuses(crate::Scope::default()));
    is_send(&service.tags(ListQuery::default()));
    is_send(&service.lint(crate::Scope::default()));
    is_send(&stores.open(&project()));
    is_send(&stores.open_existing(&project()));
    is_send(&delay.sleep(std::time::Duration::ZERO));
}

#[test]
fn test_every_use_case_and_port_future_is_send_so_a_server_can_spawn_it() {
    let mut service = service(&["swift-amber"]);
    is_send(&service.add(new_task("Ship it")));
    is_send(&service.tag(change("swift-amber", &["x"], &[])));
    is_send(&service.list(ListQuery::default()));
    let (mut stores, mut delay) = (FakeStores::default(), FakeDelay::default());
    spawnable(&mut service, &mut stores, &mut delay);
}

// ------------------------------------------------------------ add

#[test]
fn test_an_add_mints_a_harp_and_answers_with_the_task_and_its_project() {
    let mut service = service(&["swift-amber"]);
    let task = NewTask {
        project: Some("pinned-id".to_string()),
        text: "Ship it".to_string(),
        status: Some("In Progress".to_string()),
        trigger: None,
        tags: vec!["b".to_string(), "a".to_string()],
        origin_session: Some("calm-otter-fox".to_string()),
        request_id: None,
    };
    let written = add(&mut service, task).unwrap();
    assert_eq!(written.project, project());
    assert_eq!(written.task.harp_id, "swift-amber");
    assert_eq!(written.task.text, "Ship it");
    assert_eq!(written.task.status, "In Progress");
    assert_eq!(spelled(&written.task.tags), ["a", "b"]);
    assert_eq!(written.task.origin_session, "calm-otter-fox");
    assert_eq!(
        written.task.created_at.seconds,
        1_700_000_000 + service.clock.seconds,
        "recorded at the clock's instant (its last reading: the store's schema is seeded first)"
    );
    assert_eq!(
        service.identity.pins,
        [Some("pinned-id".to_string()), Some("pinned-id".to_string())],
        "resolved to read the store's rules, then to write"
    );
    assert_eq!(service.stores.opened, ["jolly-mute-magma"]);
}

#[test]
fn test_an_add_whose_harp_is_taken_mints_another_with_a_fresh_command_id() {
    let mut service = plain(&["swift-amber", "swift-amber", "calm-otter"]);
    add(&mut service, new_task("First")).unwrap();
    let second = add(&mut service, new_task("Second")).unwrap();
    assert_eq!(second.task.harp_id, "calm-otter");
    assert_eq!(second.task.text, "Second");
    assert_eq!(service.names.minted, 3);
    assert_eq!(
        service.clock.ids.len(),
        1 + 3,
        "the seed's, and one command id per harp tried"
    );
    let landed = command_ids(&mut service, "calm-otter");
    assert_eq!(landed, [service.clock.ids[3].clone()]);
    assert_eq!(command_ids(&mut service, "swift-amber").len(), 1);
}

#[test]
fn test_an_add_gives_up_once_every_harp_it_mints_is_taken() {
    let mut service = service(&["swift-amber"]);
    service.names.then = Some("swift-amber".to_string());
    add(&mut service, new_task("First")).unwrap();
    service.names.minted = 0;
    let error = add(&mut service, new_task("Second")).unwrap_err();
    assert_eq!(error, AppError::HarpsExhausted { attempts: 100 });
    assert_eq!(service.names.minted, HARP_ATTEMPTS);
}

/// Only a taken harp is tried again: any other refusal of a minted harp is
/// the add's answer, at once.
#[test]
fn test_an_add_refused_for_anything_but_a_taken_harp_is_not_tried_again() {
    let mut service = service(&[" ", "calm-otter"]);
    let error = add(&mut service, new_task("First")).unwrap_err();
    let AppError::Rejected(rejection) = &error else {
        panic!("{error:?}");
    };
    assert_eq!(
        rejection.code(),
        tasks::TaskRejection::HarpIdRequired.code()
    );
    assert_eq!(service.names.minted, 1, "no second harp minted");
}

// A refused add writes nothing: the domain's rules are held before a
// project is bound, a store opened or a harp minted.
#[test]
fn test_an_add_the_domain_refuses_is_refused_before_anything_is_bound_or_created() {
    let deferred = |trigger: Option<&str>| NewTask {
        status: Some("Deferred".to_string()),
        trigger: trigger.map(str::to_string),
        ..new_task("Revisit")
    };
    let reserved = NewTask {
        status: Some("@open".to_string()),
        ..new_task("Ship it")
    };
    let with_status = NewTask {
        status: Some("In Progress".to_string()),
        trigger: Some("the release".to_string()),
        ..new_task("Revisit")
    };
    for (task, expected) in [
        (new_task("   "), tasks::TaskRejection::TextRequired),
        (deferred(None), tasks::TaskRejection::TriggerRequired),
        (
            reserved,
            tasks::TaskRejection::StatusReserved {
                status: "@open".to_string(),
            },
        ),
        (
            with_status,
            tasks::TaskRejection::TriggerWithStatus {
                status: "In Progress".to_string(),
                defers: "Deferred".to_string(),
            },
        ),
    ] {
        let mut service = plain(&["swift-amber"]);
        let error = add(&mut service, task).unwrap_err();
        let AppError::Rejected(rejection) = &error else {
            panic!("rejected: {error:?}");
        };
        assert_eq!(rejection, &Report::of(&expected));
        assert_eq!(service.identity.writes, 0, "no project bound");
        assert_eq!(service.identity.bound, None);
        assert!(service.stores.opened.is_empty(), "no store opened");
        assert_eq!(service.names.minted, 0, "no harp minted");
    }
    let mut service = plain(&["swift-amber"]);
    let written = add(&mut service, deferred(Some("the release"))).unwrap();
    assert_eq!(written.task.trigger, "the release");
    assert_eq!(service.identity.writes, 1);
}

// A status, trigger or session given blank is given: refused, never read
// as one left out (To Do, no trigger, no session), before the
// configuration is read or anything bound, created or minted.
#[test]
fn test_an_add_given_a_blank_status_trigger_or_session_is_refused_before_anything_is_read() {
    let mut service = configured(&["unreadable"]);
    for blank in ["", "  "] {
        let given = || Some(blank.to_string());
        for (task, field) in [
            (
                NewTask {
                    status: given(),
                    ..new_task("Ship it")
                },
                "status",
            ),
            (
                NewTask {
                    trigger: given(),
                    ..new_task("Ship it")
                },
                "trigger",
            ),
            (
                NewTask {
                    origin_session: given(),
                    ..new_task("Ship it")
                },
                "origin_session",
            ),
        ] {
            let error = ready(service.add(task)).unwrap_err();
            assert_eq!(error, AppError::Blank { field });
        }
    }
    assert!(service.configuration.asked == 0, "no configuration read");
    assert!(service.identity.pins.is_empty(), "no project resolved");
    assert_eq!(service.names.minted, 0, "no harp minted");
}

// A trigger alone defers the task: added Deferred, returning to To Do, the
// initial status, when it is cleared.
#[test]
fn test_an_add_with_a_trigger_alone_is_added_deferred() {
    let mut service = service(&["swift-amber"]);
    let task = NewTask {
        trigger: Some("the release".to_string()),
        ..new_task("Revisit")
    };
    let written = add(&mut service, task).unwrap();
    assert_eq!(
        (written.task.status.as_str(), written.task.trigger.as_str()),
        ("Deferred", "the release")
    );
    let cleared = ready(service.set_status(cleared("swift-amber", None))).unwrap();
    assert_eq!(cleared.task.status, "To Do");
}

// What is left out is the default: To Do, no trigger, no session.
#[test]
fn test_an_add_leaving_out_status_trigger_and_session_is_to_do_with_none() {
    let mut service = service(&["swift-amber"]);
    let written = add(&mut service, new_task("Ship it")).unwrap();
    assert_eq!(written.task.status, "To Do");
    assert_eq!(written.task.trigger, "");
    assert_eq!(written.task.origin_session, "");
}

#[test]
fn test_an_add_retries_its_one_command_id_through_store_failures() {
    let mut service = plain(&["swift-amber"]);
    // The store's schema seeded first, so the faults fall on the add.
    ready(service.writes().seeded(&project())).unwrap();
    service
        .stores
        .store
        .fail([Fault::Unavailable, Fault::LandsThenFails]);
    let written = add(&mut service, new_task("Ship it")).unwrap();
    assert_eq!(written.task.harp_id, "swift-amber");
    assert_eq!(
        service.stores.store.attempts(),
        1 + 2,
        "the seed, then two writes: the retry after the lost answer found it on the stream"
    );
    assert_eq!(service.delay.slept.len(), 2);
    assert_eq!(
        service.clock.ids.len(),
        1 + 1,
        "the seed's, then the same command id each time"
    );
    assert_eq!(command_ids(&mut service, "swift-amber").len(), 1);
}

#[test]
fn test_an_add_that_cannot_resolve_its_project_fails_with_why() {
    let mut service = service(&["swift-amber"]);
    service.identity.fails = Some(Report::new("a-port-failed"));
    let error = add(&mut service, new_task("Ship it")).unwrap_err();
    assert_eq!(error, AppError::Identity(Report::new("a-port-failed")));
    assert!(service.stores.opened.is_empty());
}

#[test]
fn test_an_add_whose_store_does_not_open_fails() {
    let mut service = service(&["swift-amber"]);
    service.stores.open_fails = true;
    let error = add(&mut service, new_task("Ship it")).unwrap_err();
    assert_eq!(error.code(), store_unavailable());
}

// ------------------------------------------------------------ tag

fn change(harp: &str, add: &[&str], remove: &[&str]) -> TagChange {
    TagChange {
        project: Some("pinned-id".to_string()),
        harp_id: harp.to_string(),
        add: add.iter().map(|s| s.to_string()).collect(),
        remove: remove.iter().map(|s| s.to_string()).collect(),
        request_id: None,
    }
}

// A tag outside tagma's grammar could never be queried: it is refused
// before anything is resolved or written.
#[test]
fn test_an_add_with_a_tag_outside_the_grammar_is_refused_and_writes_nothing() {
    let mut service = service(&["swift-amber"]);
    let task = NewTask {
        tags: vec!["ok".to_string(), "not ok".to_string()],
        ..new_task("Ship it")
    };
    let error = add(&mut service, task).unwrap_err();
    assert_eq!(error.code(), crate::fakes::tag_code("tag-unparseable"));
    assert!(error.to_string().contains("not ok"), "{error}");
    assert!(service.identity.pins.is_empty(), "no project resolved");
    assert!(service.stores.opened.is_empty());
}

// A blank tag given is refused, never left out: the add it came with would
// otherwise write a task without the tag it meant.
#[test]
fn test_an_add_with_a_blank_tag_is_refused_and_writes_nothing() {
    for blank in ["", " "] {
        let mut service = service(&["swift-amber"]);
        let task = NewTask {
            tags: vec!["ok".to_string(), blank.to_string()],
            ..new_task("Ship it")
        };
        let error = add(&mut service, task).unwrap_err();
        assert_eq!(error.code(), crate::fakes::tag_code("tag-blank"));
        assert!(service.identity.pins.is_empty(), "no project resolved");
        assert!(service.stores.opened.is_empty());
    }
}

// The plan tag is retired: an add or a retag adding it is refused, and
// nothing is written; a retag removing one a task still carries is not.
#[test]
fn test_a_write_adding_the_retired_plan_tag_is_refused() {
    let mut service = service(&["swift-amber"]);
    let task = NewTask {
        tags: vec![r#"ctxloom:plan="docs/x.plan.md""#.to_string()],
        ..new_task("Ship it")
    };
    let error = add(&mut service, task).unwrap_err();
    assert_eq!(error.code(), crate::fakes::tag_code("tag-retired"));
    assert!(service.stores.opened.is_empty());
    add(&mut service, new_task("Ship it")).unwrap();
    let error = ready(service.tag(change(
        "swift-amber",
        &[r#"ctxloom:plan="docs/x.plan.md""#],
        &[],
    )))
    .unwrap_err();
    assert_eq!(error.code(), crate::fakes::tag_code("tag-retired"));
    ready(service.tag(change(
        "swift-amber",
        &[],
        &[r#"ctxloom:plan="docs/x.plan.md""#],
    )))
    .unwrap();
}

#[test]
fn test_a_tag_naming_a_tag_outside_the_grammar_is_refused_either_way() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    for change in [
        change("swift-amber", &["a/b"], &[]),
        change("swift-amber", &[], &["a/b"]),
    ] {
        let error = ready(service.tag(change)).unwrap_err();
        assert_eq!(error.code(), crate::fakes::tag_code("tag-unparseable"));
    }
    assert_eq!(command_ids(&mut service, "swift-amber").len(), 1, "the add");
}

// A tag's spelling is not its identity: `k="v"` is `k=v`.
#[test]
fn test_a_tag_spelled_another_way_is_the_same_tag() {
    let mut service = service(&["swift-amber"]);
    let task = NewTask {
        tags: vec!["k=v".to_string()],
        ..new_task("Ship it")
    };
    add(&mut service, task).unwrap();
    let written = ready(service.tag(change("swift-amber", &[], &["k=\"v\""]))).unwrap();
    assert!(written.task.tags.is_empty());
}

// ------------------------------------------------------------ schema
//
// The store's rules are its schema stream's, judged by tagma
// (schema.test.rs pins the boundary). The configuration is asked
// only whether a layer still sets a moved key ("unreadable": it fails).

/// What the configuration answers, and how often it was asked.
#[derive(Default)]
struct FakeConfiguration {
    declarations: Vec<String>,
    asked: usize,
}

impl ports::Configuration for FakeConfiguration {
    fn moved(&mut self) -> Result<(), Report> {
        self.asked += 1;
        if self.declarations.iter().any(|d| d == "unreadable") {
            return Err(Report::new("x-config"));
        }
        Ok(())
    }

    fn tag_schema(&mut self) -> Result<Vec<String>, Report> {
        panic!("only the import reads the moved keys")
    }
}

impl ports::ConfigurationWriter for FakeConfiguration {
    fn write_tag_permits(&mut self, _: &ports::TagPermits) -> Result<(), Report> {
        panic!("nothing writes a config file")
    }
}

type Configured =
    Service<FakeIdentity, FakeStores, FakeNames, FakeClock, FakeDelay, FakeConfiguration>;

fn configured(declarations: &[&str]) -> Configured {
    service(&["swift-amber", "calm-otter", "brisk-oak"]).with_configuration(FakeConfiguration {
        declarations: declarations.iter().map(|d| d.to_string()).collect(),
        asked: 0,
    })
}

fn tagged(add: &[&str]) -> NewTask {
    NewTask {
        tags: add.iter().map(|s| s.to_string()).collect(),
        ..new_task("Ship it")
    }
}

fn declare(service: &mut Configured, add: &[&str], remove: &[&str]) {
    let strings = |s: &[&str]| s.iter().map(|t| t.to_string()).collect();
    ready(crate::PermitService::declare(
        service,
        crate::Declaration {
            add: strings(add),
            remove: strings(remove),
            ..Default::default()
        },
    ))
    .unwrap();
}

// The seeded schema holds before anything is declared: triage:level is
// 1-5. An add it refuses binds no project and creates no store.
#[test]
fn test_a_write_is_held_to_the_seeded_schema() {
    let mut service = service(&["swift-amber"]);
    let error = add(&mut service, tagged(&["triage:level=9"])).unwrap_err();
    assert_eq!(error.code(), crate::fakes::tag_code("tag-rules"));
    assert!(error.to_string().contains("out-of-range"), "{error}");
    assert_eq!(service.identity.writes, 0, "no project bound");
    assert!(service.stores.opened.is_empty(), "no store created");
    for refused in [
        &["and"][..],
        &["tagma.hide:x=true"],
        &["triage:kind=sparkles"],
    ] {
        assert!(add(&mut service, tagged(refused)).is_err(), "{refused:?}");
    }
}

// A rule declared in the store holds beside the seeded ones; two ranges
// on one target both hold (tagma: their intersection), so widening one
// replaces it.
#[test]
fn test_a_declared_rule_holds_beside_the_seeded_ones() {
    let mut service = configured(&[]);
    ready(service.add(new_task("Ship it"))).unwrap();
    declare(
        &mut service,
        &[
            r#"tagma.range:"triage:level"=1..9"#,
            r#"tagma.enum:"area:x"=a"#,
        ],
        &[r#"tagma.range:"triage:level"=1..5"#],
    );
    let written = ready(service.add(tagged(&["triage:level=9"]))).unwrap();
    assert_eq!(spelled(&written.task.tags), ["triage:level=9"]);
    let error = ready(service.add(tagged(&["area:x=b"]))).unwrap_err();
    assert!(error.to_string().contains("not-in-enum"), "{error}");
    let error = ready(service.add(tagged(&["triage:kind=sparkles"]))).unwrap_err();
    assert!(
        error.to_string().contains("not-in-enum"),
        "the seeded still holds: {error}"
    );
}

// A layer still setting a moved key refuses every use case, before a
// store is opened.
#[test]
fn test_a_configuration_still_setting_a_moved_key_refuses_every_write() {
    let mut service = configured(&["unreadable"]);
    let error = ready(service.add(new_task("Ship it"))).unwrap_err();
    assert_eq!(error.code(), "x-config");
    assert!(matches!(error, AppError::Configuration(_)));
    let error = ready(service.tag(change("swift-amber", &["x"], &[]))).unwrap_err();
    assert_eq!(error.code(), "x-config");
    let error = ready(service.list(ListQuery::default())).unwrap_err();
    assert_eq!(error.code(), "x-config");
    assert!(service.stores.opened.is_empty());
}

// The tag schema a reader asks for is the store's, as a write is held to
// it.
#[test]
fn test_the_tag_schema_is_the_one_a_write_is_held_to() {
    let mut service = configured(&[]);
    ready(service.add(new_task("Ship it"))).unwrap();
    declare(&mut service, &[r#"tagma.range:"area:n"=1..9"#], &[]);
    let schema = ready(service.tag_schema()).unwrap();
    let target = |name: &str| {
        schema
            .targets
            .iter()
            .find(|t| t.target == name)
            .cloned()
            .unwrap_or_else(|| panic!("{name}"))
    };
    assert_eq!(target("area:n").ranges, ["1..9"]);
    assert!(target("triage:kind").scalar, "the seeded still holds");
    assert_eq!(service.configuration.asked, 3, "add, declare, schema");
}

// Scalar collapse, resolved in the retag's own unit of work, over the default
// schema's scalars.
#[test]
fn test_a_new_scalar_value_displaces_the_one_the_task_holds() {
    let mut service = service(&["swift-amber"]);
    add(
        &mut service,
        tagged(&["triage:level=3", "triage:kind=chore", "x"]),
    )
    .unwrap();
    let written = ready(service.tag(change("swift-amber", &["triage:level=1"], &[]))).unwrap();
    assert_eq!(
        spelled(&written.task.tags),
        ["triage:kind=chore", "triage:level=1", "x"]
    );
    let written = ready(service.tag(change("swift-amber", &["triage:level=\"1\""], &[]))).unwrap();
    assert_eq!(
        written.task.tags.len(),
        3,
        "the same value, spelled otherwise"
    );
    assert_eq!(
        command_ids(&mut service, "swift-amber").len(),
        2,
        "nothing recorded"
    );
}

// The displacement is resolved against the task as the retag's own unit
// of work reads it: a value another process set since the task was last
// read is displaced too, so a scalar target never holds two.
#[test]
fn test_a_scalar_value_set_by_another_since_is_displaced_too() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, tagged(&["triage:level=3", "x"])).unwrap();
    let parse = |tag: &str| crate::parse_tag(tag).unwrap().unwrap();
    let retag: tasks::TaskCommand = tasks::Retag {
        add: vec![parse("triage:level=2")],
        remove: vec![parse("triage:level=3")],
    }
    .into();
    service.stores.store.before(
        At::Any,
        Box::new(move |store: &MemoryStore| {
            crate::fakes::run(store, "swift-amber", retag);
        }),
    );
    let written = ready(service.tag(change("swift-amber", &["triage:level=1"], &[]))).unwrap();
    assert!(service.stores.store.ran(At::Any), "the other retag ran");
    assert_eq!(spelled(&written.task.tags), ["triage:level=1", "x"]);
}

// There is no unit of work: the retag is shaped from the kernel's load and
// sent at the head loaded, so a value another process sets between that
// load and the kernel's own for the send is stale, and the kernel loads
// and shapes it again: the scalar target still holds one value.
#[test]
fn test_a_scalar_value_set_between_the_shaping_read_and_the_write_is_displaced_too() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, tagged(&["triage:level=3", "x"])).unwrap();
    let parse = |tag: &str| crate::parse_tag(tag).unwrap().unwrap();
    let retag: tasks::TaskCommand = tasks::Retag {
        add: vec![parse("triage:level=2")],
        remove: vec![parse("triage:level=3")],
    }
    .into();
    // The reads: the schema's load, the shape's load, then the kernel's
    // own for the send: the other retag lands just before that one.
    service.stores.store.before_nth(
        At::Read,
        3,
        Box::new(move |store: &MemoryStore| crate::fakes::run(store, "swift-amber", retag)),
    );
    let written = ready(service.tag(change("swift-amber", &["triage:level=1"], &[]))).unwrap();
    assert!(service.stores.store.ran(At::Read), "the other retag ran");
    assert_eq!(spelled(&written.task.tags), ["triage:level=1", "x"]);
    assert_eq!(service.delay.slept.len(), 1, "the stale head, retried once");
}

// Two values for one scalar target in one add: the last wins, as tagma's
// write rules have it (SPEC §8, last value wins within a batch too), so
// the write leaves one. One value given twice is one value.
#[test]
fn test_an_add_giving_a_scalar_target_two_values_keeps_the_last() {
    let mut service = service(&["swift-amber", "calm-otter"]);
    let written = add(
        &mut service,
        tagged(&["triage:level=3", "area:x=1", "area:x=2", "triage:level=2"]),
    )
    .unwrap();
    assert_eq!(
        spelled(&written.task.tags),
        ["area:x=1", "area:x=2", "triage:level=2"]
    );
    let written = add(
        &mut service,
        tagged(&[
            "triage:level=3",
            "area:x=1",
            "area:x=2",
            "triage:level=\"3\"",
        ]),
    )
    .unwrap();
    assert_eq!(
        spelled(&written.task.tags),
        ["area:x=1", "area:x=2", "triage:level=3"]
    );
}

// The same holds for one retag: the last value given displaces the one
// held.
#[test]
fn test_a_tag_giving_a_scalar_target_two_values_keeps_the_last() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, tagged(&["triage:level=3"])).unwrap();
    let given = change("swift-amber", &["triage:level=1", "triage:level=2"], &[]);
    let written = ready(service.tag(given)).unwrap();
    assert_eq!(spelled(&written.task.tags), ["triage:level=2"]);
}

#[test]
fn test_a_removed_tag_is_never_checked_against_the_schema() {
    let mut service = configured(&[]);
    add_unchecked(&mut service, "triage:level=9");
    let written = ready(service.tag(change("swift-amber", &[], &["triage:level=9"]))).unwrap();
    assert!(written.task.tags.is_empty());
}

/// Add a task holding `tag` as one written before the schema forbade it:
/// its add goes past the use case, straight to the domain.
fn add_unchecked(service: &mut Configured, tag: &str) {
    use crate::tags::parse;
    let add = tasks::AddTask {
        harp_id: "swift-amber".to_string(),
        text: "Ship it".to_string(),
        status: None,
        trigger: None,
        tags: vec![parse(tag).unwrap().unwrap()],
        origin_session: None,
        defers: tasks::DEFERRED.to_string(),
        blocks: "Blocked".to_string(),
        initial: tasks::TO_DO.to_string(),
    };
    let mut runner = kernel_runner::Runner {
        registry: &service.registry,
        clock: &mut service.clock,
        delay: &mut service.delay,
        retry: service.retry,
        dead_letters: &mut service.dead_letters,
    };
    let book = CommandBook::command_of(
        crate::task_cover("swift-amber"),
        &tasks::TaskCommand::from(add),
    );
    let id = angzarr_embedded::v1::Uuid::from_bytes([7; 16]);
    ready(runner.run::<tasks::TaskAggregate, tasks::TaskRejection, _>(
        &service.stores.store,
        book,
        &id,
    ))
    .unwrap()
    .unwrap();
}

#[test]
fn test_a_tag_adds_then_removes_and_answers_with_the_task() {
    let mut service = service(&["swift-amber"]);
    let task = NewTask {
        tags: vec!["old".to_string()],
        ..new_task("Ship it")
    };
    add(&mut service, task).unwrap();
    let written =
        ready(service.tag(change("swift-amber", &["new", "both"], &["old", "both"]))).unwrap();
    assert_eq!(spelled(&written.task.tags), ["new"]);
    assert_eq!(written.project, project());
    assert_eq!(
        service.identity.pins.last(),
        Some(&Some("pinned-id".to_string()))
    );
}

#[test]
fn test_a_tag_changing_nothing_answers_with_the_task_as_it_is() {
    let mut service = service(&["swift-amber"]);
    let task = NewTask {
        tags: vec!["kept".to_string()],
        ..new_task("Ship it")
    };
    add(&mut service, task).unwrap();
    let written = ready(service.tag(change("swift-amber", &["kept"], &[]))).unwrap();
    assert_eq!(spelled(&written.task.tags), ["kept"]);
}

#[test]
fn test_a_tag_with_nothing_to_add_or_remove_is_refused_before_anything_is_read() {
    let mut service = configured(&["unreadable"]);
    let error = ready(service.tag(change("swift-amber", &[], &[]))).unwrap_err();
    assert_eq!(error.code(), tasks::TaskRejection::TagRequired.code());
    for (add, remove) in [(&[" "][..], &[][..]), (&[][..], &[""][..])] {
        let error = ready(service.tag(change("swift-amber", add, remove))).unwrap_err();
        assert_eq!(error.code(), crate::fakes::tag_code("tag-blank"));
    }
    assert!(service.configuration.asked == 0, "no configuration read");
    assert!(service.identity.pins.is_empty(), "no project resolved");
    let error = ready(service.tag(change("swift-amber", &[], &[" x "]))).unwrap_err();
    assert_eq!(error.code(), "x-config", "one tag is something to do");
}

#[test]
fn test_a_tag_of_no_task_is_refused() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    let error = ready(service.tag(change("calm-otter", &["x"], &[]))).unwrap_err();
    assert_eq!(error.code(), tasks::TaskRejection::NoTask.code());
}

#[test]
fn test_a_tag_where_there_is_no_project_fails_and_binds_none() {
    let mut service = plain(&[]);
    let unpinned = TagChange {
        project: None,
        ..change("swift-amber", &["x"], &[])
    };
    let error = ready(service.tag(unpinned)).unwrap_err();
    assert_eq!(error, AppError::NoProject);
    assert_eq!(
        service.identity.bound, None,
        "resolved for a read: none minted"
    );
    assert!(service.stores.opened.is_empty() && service.stores.looked.is_empty());
}

#[test]
fn test_a_tag_in_a_project_with_no_store_yet_is_refused_and_creates_none() {
    let mut service = service(&[]);
    service.stores.absent = true;
    let error = ready(service.tag(change("swift-amber", &["x"], &[]))).unwrap_err();
    assert_eq!(error.code(), tasks::TaskRejection::NoTask.code());
    assert_eq!(service.stores.looked, ["jolly-mute-magma"]);
    assert!(service.stores.opened.is_empty(), "no store opened to write");
}

#[test]
fn test_a_tag_retries_through_store_failures() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    service
        .stores
        .store
        .fail([Fault::Conflict, Fault::LandsThenFails]);
    let written = ready(service.tag(change("swift-amber", &["x"], &[]))).unwrap();
    assert_eq!(spelled(&written.task.tags), ["x"]);
    assert_eq!(service.delay.slept.len(), 2);
    assert_eq!(
        command_ids(&mut service, "swift-amber").len(),
        2,
        "add, retag"
    );
}

#[test]
fn test_a_tag_that_gives_up_says_so() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    service.retry = kernel_runner::backoff(
        kernel_runner::KERNEL_RETRY.initial_backoff,
        kernel_runner::KERNEL_RETRY.max_backoff,
        2,
    );
    service
        .stores
        .store
        .fail([Fault::Unavailable, Fault::Unavailable]);
    let error = ready(service.tag(change("swift-amber", &["x"], &[]))).unwrap_err();
    // The kernel's retries spent, it answered the tag, its caller waiting,
    // and dead-lettered nothing (angzarr's owner ruling, 2026-10-31).
    assert!(
        matches!(&error, AppError::GaveUp { attempts: 2, error } if error.code() == store_unavailable()),
        "{error:?}"
    );
    assert!(error.dead_letters().is_empty(), "{error:?}");
}

// The concurrent writers' failure: every attempt loses its write to
// another write. The give-up is a failing error, and the tag
// is not in the stream, so a caller never reads a silent success.
#[test]
fn test_a_tag_that_keeps_losing_its_write_gives_up_and_persists_nothing() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    service.retry = kernel_runner::backoff(
        kernel_runner::KERNEL_RETRY.initial_backoff,
        kernel_runner::KERNEL_RETRY.max_backoff,
        2,
    );
    service
        .stores
        .store
        .fail([Fault::Conflict, Fault::Conflict]);
    let error = ready(service.tag(change("swift-amber", &["x"], &[]))).unwrap_err();
    // The kernel answers a command whose retries are spent as its own
    // cap-exhausted error, a retryable one (the store may settle); the use
    // case reports it as given up, a failure.
    let spent = angzarr_embedded::KernelError::RetryCapExhausted {
        stream: Box::new(angzarr_embedded::v1::Cover::default()),
        attempts: 2,
        cap: 2,
    };
    assert!(
        matches!(&error, AppError::GaveUp { attempts: 2, error } if error.code() == spent.code()),
        "{error:?}"
    );
    assert_eq!(exit_code::ExitClass::exit(&error), exit_code::Exit::FAILED);
    assert_eq!(
        command_ids(&mut service, "swift-amber").len(),
        1,
        "only the add: nothing of the tag persisted"
    );
}

#[test]
fn test_a_tag_whose_project_does_not_resolve_fails_with_why() {
    let mut service = service(&[]);
    service.identity.fails = Some(Report::new("a-port-failed"));
    let error = ready(service.tag(change("swift-amber", &["x"], &[]))).unwrap_err();
    assert_eq!(error.code(), "a-port-failed");
}

#[test]
fn test_a_tag_whose_store_does_not_open_fails() {
    let mut service = service(&[]);
    service.identity.bound = Some(project());
    service.stores.open_fails = true;
    let error = ready(service.tag(change("swift-amber", &["x"], &[]))).unwrap_err();
    assert_eq!(error.code(), store_unavailable());
}

// ------------------------------------------------------------ status

fn moved(harp: &str, status: &str, trigger: Option<&str>) -> StatusChange {
    StatusChange {
        project: Some("pinned-id".to_string()),
        harp_id: harp.to_string(),
        status: Some(status.to_string()),
        trigger: trigger.map(str::to_string),
        clear_trigger: false,
        request_id: None,
    }
}

/// A status change giving only a trigger.
fn triggered(harp: &str, trigger: &str) -> StatusChange {
    StatusChange {
        status: None,
        ..moved(harp, "", Some(trigger))
    }
}

/// A status change clearing the trigger, moving to `status` if given.
fn cleared(harp: &str, status: Option<&str>) -> StatusChange {
    StatusChange {
        status: status.map(str::to_string),
        clear_trigger: true,
        ..moved(harp, "", None)
    }
}

#[test]
fn test_a_status_change_moves_the_task_and_answers_with_it_and_its_project() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    let written = ready(service.set_status(moved("swift-amber", "Done", None))).unwrap();
    assert_eq!(written.task.status, "Done");
    assert!(written.task.checked);
    assert_eq!(written.project, project());
    assert_eq!(
        service.identity.pins.last(),
        Some(&Some("pinned-id".to_string()))
    );
    assert_eq!(command_ids(&mut service, "swift-amber").len(), 2);
}

#[test]
fn test_deferred_needs_a_trigger_given_or_held() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    let error = ready(service.set_status(moved("swift-amber", "Deferred", None))).unwrap_err();
    assert_eq!(error.code(), tasks::TaskRejection::TriggerRequired.code());
    let written =
        ready(service.set_status(moved("swift-amber", "Deferred", Some("the release")))).unwrap();
    assert_eq!(written.task.trigger, "the release");
    let again = ready(service.set_status(moved("swift-amber", "Deferred", None))).unwrap();
    assert_eq!(again.task.trigger, "the release", "held while Deferred");
    // Reverses the reviewed rule that leaving Deferred kept the trigger
    // (the human's ruling on L, 2026-10-27): it clears it.
    let left = ready(service.set_status(moved("swift-amber", "To Do", None))).unwrap();
    assert_eq!(left.task.trigger, "", "cleared on leaving Deferred");
    let error = ready(service.set_status(moved("swift-amber", "Deferred", None))).unwrap_err();
    assert_eq!(
        error.code(),
        tasks::TaskRejection::TriggerRequired.code(),
        "none held now"
    );
}

// A trigger alone defers the task, keeping its status to return to; clearing
// the trigger returns it there.
#[test]
fn test_a_trigger_alone_defers_the_task_and_clearing_it_returns_it() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    ready(service.set_status(moved("swift-amber", "In Progress", None))).unwrap();
    let deferred = ready(service.set_status(triggered("swift-amber", "the release"))).unwrap();
    assert_eq!(
        (
            deferred.task.status.as_str(),
            deferred.task.trigger.as_str()
        ),
        ("Deferred", "the release")
    );
    let back = ready(service.set_status(cleared("swift-amber", None))).unwrap();
    assert_eq!(
        (back.task.status.as_str(), back.task.trigger.as_str()),
        ("In Progress", "")
    );
    ready(service.set_status(triggered("swift-amber", "the release"))).unwrap();
    let done = ready(service.set_status(cleared("swift-amber", Some("Done")))).unwrap();
    assert_eq!(
        (done.task.status.as_str(), done.task.trigger.as_str()),
        ("Done", "")
    );
}

#[test]
fn test_a_trigger_with_another_status_is_refused() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    let change = moved("swift-amber", "In Progress", Some("the release"));
    let error = ready(service.set_status(change)).unwrap_err();
    assert!(
        matches!(&error, AppError::Rejected(r) if r.code() == trigger_with_status().code()),
        "{error:?}"
    );
}

// A trigger given and cleared at once is refused, before the configuration
// is read or a project resolved.
#[test]
fn test_a_trigger_given_and_cleared_at_once_is_refused_before_anything_is_read() {
    let mut service = configured(&["unreadable"]);
    for status in [None, Some("Deferred")] {
        let change = StatusChange {
            trigger: Some("the release".to_string()),
            ..cleared("swift-amber", status)
        };
        let error = ready(service.set_status(change)).unwrap_err();
        assert_eq!(error, AppError::TriggerAndClear);
    }
    assert!(service.configuration.asked == 0, "no configuration read");
    assert!(service.identity.pins.is_empty(), "no project resolved");
}

// A status given blank is given: refused, never read as none.
#[test]
fn test_a_status_change_given_a_blank_status_is_refused_before_anything_is_read() {
    let mut service = configured(&["unreadable"]);
    for blank in ["", " "] {
        let error = ready(service.set_status(moved("swift-amber", blank, None))).unwrap_err();
        assert_eq!(error, AppError::Blank { field: "status" });
    }
    assert!(service.configuration.asked == 0, "no configuration read");
    assert!(service.identity.pins.is_empty(), "no project resolved");
}

#[test]
fn test_a_status_change_giving_nothing_is_refused() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    let change = StatusChange {
        status: None,
        ..moved("swift-amber", "", None)
    };
    let error = ready(service.set_status(change)).unwrap_err();
    assert_eq!(error.code(), tasks::TaskRejection::StatusRequired.code());
}

// A trigger given blank is given: refused, never read as none (which keeps
// the one held), before the configuration is read or a project resolved.
#[test]
fn test_a_status_change_given_a_blank_trigger_is_refused_before_anything_is_read() {
    let mut service = configured(&["unreadable"]);
    for blank in ["", " "] {
        let change = moved("swift-amber", "Deferred", Some(blank));
        let error = ready(service.set_status(change)).unwrap_err();
        assert_eq!(error, AppError::Blank { field: "trigger" });
    }
    assert!(service.configuration.asked == 0, "no configuration read");
    assert!(service.identity.pins.is_empty(), "no project resolved");
}

#[test]
fn test_a_status_class_is_no_status_to_move_to() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    let error = ready(service.set_status(moved("swift-amber", "@open", None))).unwrap_err();
    assert_eq!(error.code(), status_reserved().code());
}

#[test]
fn test_a_status_change_of_no_task_or_where_there_is_none_is_refused() {
    let mut held = plain(&["swift-amber"]);
    add(&mut held, new_task("Ship it")).unwrap();
    let error = ready(held.set_status(moved("calm-otter", "Done", None))).unwrap_err();
    assert_eq!(error.code(), tasks::TaskRejection::NoTask.code());
    let mut nowhere = plain(&[]);
    let unpinned = StatusChange {
        project: None,
        ..moved("swift-amber", "Done", None)
    };
    let error = ready(nowhere.set_status(unpinned)).unwrap_err();
    assert_eq!(error, AppError::NoProject);
    assert!(nowhere.stores.opened.is_empty() && nowhere.stores.looked.is_empty());
    let mut storeless = plain(&[]);
    storeless.stores.absent = true;
    let error = ready(storeless.set_status(moved("swift-amber", "Done", None))).unwrap_err();
    assert_eq!(error.code(), tasks::TaskRejection::NoTask.code());
    assert!(storeless.stores.opened.is_empty(), "no store created");
}

// What the domain refuses of a change alone is refused before its project
// is resolved or its store opened.
#[test]
fn test_a_status_change_or_edit_the_domain_refuses_alone_resolves_nothing() {
    let mut service = configured(&["unreadable"]);
    // Neither a status nor a trigger (a status given blank is refused as
    // blank, before the domain sees it), and a reserved status.
    for status in [None, Some("@open")] {
        let change = StatusChange {
            status: status.map(str::to_string),
            ..moved("swift-amber", "", None)
        };
        let error = ready(service.set_status(change)).unwrap_err();
        assert!(matches!(error, AppError::Rejected(_)), "{error:?}");
    }
    let error = ready(service.edit(edited("swift-amber", " "))).unwrap_err();
    assert_eq!(error.code(), tasks::TaskRejection::TextRequired.code());
    assert!(service.configuration.asked == 0, "no configuration read");
    assert!(service.identity.pins.is_empty(), "no project resolved");
    assert!(service.stores.opened.is_empty() && service.stores.looked.is_empty());
}

#[test]
fn test_a_status_change_retries_through_store_failures() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    service.stores.store.fail([Fault::Conflict]);
    let written = ready(service.set_status(moved("swift-amber", "Done", None))).unwrap();
    assert_eq!(written.task.status, "Done");
    assert_eq!(service.delay.slept.len(), 1);
}

#[test]
fn test_a_status_change_under_a_configuration_setting_a_moved_key_is_refused() {
    let mut service = configured(&["unreadable"]);
    let error = ready(service.set_status(moved("swift-amber", "Done", None))).unwrap_err();
    assert_eq!(error.code(), "x-config");
    assert!(service.identity.pins.is_empty());
}

// ------------------------------------------------------------ edit

fn edited(harp: &str, text: &str) -> TextEdit {
    TextEdit {
        project: Some("pinned-id".to_string()),
        harp_id: harp.to_string(),
        text: text.to_string(),
        request_id: None,
    }
}

#[test]
fn test_an_edit_replaces_the_text_whole_and_keeps_the_status_and_trigger() {
    let mut service = service(&["swift-amber"]);
    let deferred = NewTask {
        status: Some("Deferred".to_string()),
        trigger: Some("the release".to_string()),
        ..new_task("Ship it")
    };
    let before = add(&mut service, deferred).unwrap();
    let written = ready(service.edit(edited("swift-amber", "  Ship it, then tell\n"))).unwrap();
    assert_eq!(written.task.text, "Ship it, then tell", "trimmed");
    assert_ne!(written.task.text_hash, before.task.text_hash);
    assert_eq!(written.task.status, "Deferred");
    assert_eq!(written.task.trigger, "the release");
    assert_eq!(written.project, project());
    assert_eq!(
        service.identity.pins.last(),
        Some(&Some("pinned-id".to_string()))
    );
}

#[test]
fn test_an_edit_to_no_text_or_no_task_is_refused() {
    let mut service = plain(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    let error = ready(service.edit(edited("swift-amber", " "))).unwrap_err();
    assert_eq!(error.code(), tasks::TaskRejection::TextRequired.code());
    let error = ready(service.edit(edited("calm-otter", "x"))).unwrap_err();
    assert_eq!(error.code(), tasks::TaskRejection::NoTask.code());
    let mut nowhere = plain(&[]);
    let unpinned = TextEdit {
        project: None,
        ..edited("swift-amber", "x")
    };
    assert_eq!(
        ready(nowhere.edit(unpinned)).unwrap_err(),
        AppError::NoProject
    );
    let mut configured = configured(&["unreadable"]);
    let error = ready(configured.edit(edited("swift-amber", "x"))).unwrap_err();
    assert_eq!(error.code(), "x-config");
}

// ------------------------------------------------------------ notes

/// A note of `text` on `harp`, added in the session calm-otter.
fn new_note(harp: &str, text: &str) -> NewNote {
    NewNote {
        project: Some("pinned-id".to_string()),
        harp_id: harp.to_string(),
        text: text.to_string(),
        origin_session: Some("calm-otter".to_string()),
        request_id: None,
    }
}

/// Note `id` of `harp` given `text`, in the session brisk-heron.
fn note_edit(harp: &str, id: u32, text: &str) -> NoteEdit {
    NoteEdit {
        project: Some("pinned-id".to_string()),
        harp_id: harp.to_string(),
        id,
        text: text.to_string(),
        session: Some("brisk-heron".to_string()),
        request_id: None,
    }
}

/// Note `id` of `harp`, removed.
fn note_removal(harp: &str, id: u32) -> NoteRemoval {
    NoteRemoval {
        project: Some("pinned-id".to_string()),
        harp_id: harp.to_string(),
        id,
        request_id: None,
    }
}

#[test]
fn test_a_note_added_answers_with_the_task_holding_it_numbered_from_1() {
    let mut service = service(&["swift-amber"]);
    let added = add(&mut service, new_task("Ship it")).unwrap();
    let written =
        ready(service.add_note(new_note("swift-amber", " Checked the lock file\n"))).unwrap();
    let [note] = written.task.notes.as_slice() else {
        panic!("one note: {:?}", written.task.notes);
    };
    assert_eq!(
        (note.id, note.text.as_str(), note.origin_session.as_str()),
        (1, "Checked the lock file", "calm-otter"),
        "trimmed"
    );
    assert!(
        note.created_at.seconds > added.task.created_at.seconds,
        "{note:?}"
    );
    assert_eq!((note.edited_at, note.edited_session.as_str()), (None, ""));
    assert_eq!(written.task.text, "Ship it", "the task's text untouched");
    assert_eq!(written.project, project());
    assert_eq!(
        service.identity.pins.last(),
        Some(&Some("pinned-id".to_string()))
    );
}

#[test]
fn test_a_note_edited_keeps_its_author_and_creation_and_records_its_editor() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    let added = ready(service.add_note(new_note("swift-amber", "First"))).unwrap();
    let created = added.task.notes[0].created_at;
    let written = ready(service.edit_note(note_edit("swift-amber", 1, "First, revised"))).unwrap();
    let edited: &Note = &written.task.notes[0];
    assert_eq!(edited.text, "First, revised");
    assert_eq!(
        (edited.origin_session.as_str(), edited.created_at),
        ("calm-otter", created),
        "its author and creation kept"
    );
    assert_eq!(edited.edited_session, "brisk-heron");
    assert!(
        edited
            .edited_at
            .is_some_and(|at| at.seconds > created.seconds),
        "{edited:?}"
    );
}

#[test]
fn test_a_note_removed_leaves_the_rest_and_its_id_is_not_given_again() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    for text in ["First", "Second"] {
        ready(service.add_note(new_note("swift-amber", text))).unwrap();
    }
    let removed = ready(service.remove_note(note_removal("swift-amber", 2))).unwrap();
    let ids = |written: &Written| -> Vec<u32> { written.task.notes.iter().map(|n| n.id).collect() };
    assert_eq!(ids(&removed), [1]);
    let added = ready(service.add_note(new_note("swift-amber", "Third"))).unwrap();
    assert_eq!(ids(&added), [1, 3]);
}

// A session given blank is given: refused, never read as none, before
// anything is resolved or read.
#[test]
fn test_a_note_given_a_blank_session_is_refused_before_anything_is_read() {
    let mut service = configured(&["unreadable"]);
    let adding = NewNote {
        origin_session: Some(" ".to_string()),
        ..new_note("swift-amber", "x")
    };
    assert_eq!(
        ready(service.add_note(adding)).unwrap_err(),
        AppError::Blank {
            field: "origin_session"
        }
    );
    let editing = NoteEdit {
        session: Some(String::new()),
        ..note_edit("swift-amber", 1, "x")
    };
    assert_eq!(
        ready(service.edit_note(editing)).unwrap_err(),
        AppError::Blank { field: "session" }
    );
    assert!(service.configuration.asked == 0, "no configuration read");
    assert!(service.identity.pins.is_empty(), "no project resolved");
}

// An edit leaving the note's text as it is records nothing: it answers with
// the task as it stands, the note never edited.
#[test]
fn test_a_note_edit_leaving_its_text_as_it_is_answers_with_the_note_unedited() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    let added = ready(service.add_note(new_note("swift-amber", "First"))).unwrap();
    let written = ready(service.edit_note(note_edit("swift-amber", 1, " First "))).unwrap();
    assert_eq!(written.task.notes, added.task.notes, "never edited");
    assert_eq!(written.task.notes[0].edited_at, None);
    assert_eq!(written.task.notes[0].edited_session, "");
}

#[test]
fn test_a_note_command_to_no_note_no_text_or_no_task_is_refused() {
    let mut service = plain(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    let no_note = tasks::TaskRejection::NoNote { id: 1 }.code();
    let error = ready(service.edit_note(note_edit("swift-amber", 1, "x"))).unwrap_err();
    assert_eq!(error.code(), no_note);
    let error = ready(service.remove_note(note_removal("swift-amber", 1))).unwrap_err();
    assert_eq!(error.code(), no_note);
    let error = ready(service.add_note(new_note("swift-amber", " "))).unwrap_err();
    assert_eq!(error.code(), tasks::TaskRejection::TextRequired.code());
    let error = ready(service.add_note(new_note("calm-otter", "x"))).unwrap_err();
    assert_eq!(error.code(), tasks::TaskRejection::NoTask.code());
}

// ------------------------------------------------------------ list

/// A service holding tasks in each default status, added in this order.
fn with_every_status() -> Fake {
    let mut service = service(&["to-do", "doing", "deferred", "done", "archived", "other"]);
    for (status, trigger) in [
        ("To Do", None),
        ("In Progress", None),
        ("Deferred", Some("the release")),
        ("Done", None),
        ("Archived", None),
        ("Blocked", Some("the vendor")),
    ] {
        let task = NewTask {
            status: Some(status.to_string()),
            trigger: trigger.map(str::to_string),
            ..new_task(status)
        };
        add(&mut service, task).unwrap();
    }
    service
}

#[test]
fn test_a_list_by_default_holds_the_open_tasks_in_the_order_added() {
    let mut service = with_every_status();
    assert_eq!(
        listed(&mut service, ListQuery::default()),
        ["to-do", "doing", "other"]
    );
}

#[test]
fn test_a_list_of_all_holds_every_task() {
    let mut service = with_every_status();
    let all = ListQuery {
        all: true,
        ..ListQuery::default()
    };
    assert_eq!(
        listed(&mut service, all),
        ["to-do", "doing", "deferred", "done", "archived", "other"]
    );
}

#[test]
fn test_a_list_of_named_statuses_holds_exactly_their_tasks() {
    let mut service = with_every_status();
    let named = ListQuery {
        statuses: vec!["Done".to_string(), "Deferred".to_string()],
        ..ListQuery::default()
    };
    assert_eq!(listed(&mut service, named), ["deferred", "done"]);
}

// ------------------------------------------------------------ tag queries

fn queried(query: &str) -> ListQuery {
    ListQuery {
        tag_query: Some(query.to_string()),
        ..ListQuery::default()
    }
}

// The tasks a query selects keep the listing's order.
#[test]
fn test_a_tag_query_keeps_the_tasks_it_selects_in_the_listings_order() {
    let mut service = service(&["zebra-a", "mango-b", "apple-c", "kiwi-d"]);
    for tags in [&["urgent"][..], &["urgent"], &["urgent", "x"], &[]] {
        add(&mut service, tagged(tags)).unwrap();
    }
    assert_eq!(
        listed(&mut service, queried("urgent")),
        ["zebra-a", "mango-b", "apple-c"]
    );
    assert_eq!(
        listed(&mut service, queried("urgent/x/not/and")),
        ["zebra-a", "mango-b"]
    );
    assert_eq!(listed(&mut service, queried("urgent/not")), ["kiwi-d"]);
}

// `not` complements within the tasks the listing admits, never past them.
#[test]
fn test_not_complements_within_the_listed_tasks() {
    let mut service = service(&["keep-me", "done-urgent"]);
    add(&mut service, new_task("Keep")).unwrap();
    let done = NewTask {
        status: Some("Done".to_string()),
        ..tagged(&["urgent"])
    };
    add(&mut service, done).unwrap();
    assert_eq!(listed(&mut service, queried("urgent/not")), ["keep-me"]);
    let all = ListQuery {
        all: true,
        ..queried("urgent")
    };
    assert_eq!(listed(&mut service, all), ["done-urgent"]);
}

#[test]
fn test_a_malformed_tag_query_is_refused_even_with_nothing_to_list() {
    let mut service = service(&[]);
    let error = ready(service.list(queried("urgent/and"))).unwrap_err();
    assert_eq!(error.code(), code!("tag-query"));
    assert!(matches!(error, AppError::TagQuery(_)));
    assert!(service.identity.pins.is_empty(), "refused before resolving");
}

// The default schema declares triage:blocks-release a SemVer version.
#[test]
fn test_a_tag_query_orders_a_semver_target_by_precedence() {
    let mut service = service(&["below-a", "pre-b", "above-c"]);
    for version in ["0.6.9", "0.7.0-pre001", "0.8.0"] {
        let tag = format!("triage:blocks-release={version}");
        add(&mut service, tagged(&[tag.as_str()])).unwrap();
    }
    assert_eq!(
        listed(&mut service, queried("triage:blocks-release<=0.7.0")),
        ["below-a", "pre-b"]
    );
}

#[test]
fn test_tasks_added_at_one_instant_list_by_harp_id() {
    let mut service = service(&["zebra-b", "alpha-a"]);
    add(&mut service, new_task("First")).unwrap();
    service.clock.seconds = 0;
    add(&mut service, new_task("Second")).unwrap();
    assert_eq!(
        listed(&mut service, ListQuery::default()),
        ["alpha-a", "zebra-b"]
    );
}

#[test]
fn test_a_list_answers_with_each_tasks_values_and_its_project() {
    let mut service = service(&["swift-amber"]);
    let added = add(&mut service, new_task("Ship it")).unwrap();
    let listing = ready(service.list(ListQuery::default())).unwrap();
    assert_eq!(listing.project(), Some(&project()));
    assert_eq!(listing.tasks().collect::<Vec<_>>(), [&added.task]);
}

#[test]
fn test_a_list_where_there_is_no_project_in_a_work_root_is_empty_and_opens_no_store() {
    let mut service = plain(&[]);
    let listing = ready(service.list(ListQuery::default())).unwrap();
    assert_eq!(listing.reach, crate::Reach::NoProject);
    assert!(listing.rows.is_empty());
    assert!(service.stores.opened.is_empty() && service.stores.looked.is_empty());
    assert_eq!(
        service.identity.bound, None,
        "resolved for a read: none minted"
    );
}

#[test]
fn test_a_list_of_a_project_with_no_store_yet_is_empty_and_creates_none() {
    let mut service = service(&[]);
    service.stores.absent = true;
    let query = ListQuery {
        project: Some("pinned-id".to_string()),
        ..ListQuery::default()
    };
    let listing = ready(service.list(query)).unwrap();
    assert_eq!(listing.project(), Some(&project()));
    assert!(listing.rows.is_empty());
    assert_eq!(service.stores.looked, ["jolly-mute-magma"]);
    assert!(service.stores.opened.is_empty(), "no store opened to write");
    assert_eq!(service.identity.pins, [Some("pinned-id".to_string())]);
}

#[test]
fn test_a_list_opens_its_store_to_read() {
    let mut service = plain(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    listed(&mut service, ListQuery::default());
    assert_eq!(service.stores.opened, ["jolly-mute-magma"], "the add's");
    assert_eq!(service.stores.looked, ["jolly-mute-magma"], "the list's");
}

#[test]
fn test_a_list_whose_project_does_not_resolve_fails_with_why() {
    let mut service = service(&[]);
    service.identity.fails = Some(Report::new("a-port-failed"));
    let error = ready(service.list(ListQuery::default())).unwrap_err();
    assert_eq!(error.code(), "a-port-failed");
}

#[test]
fn test_a_list_whose_store_does_not_open_fails() {
    let mut service = service(&[]);
    service.identity.bound = Some(project());
    service.stores.open_fails = true;
    let error = ready(service.list(ListQuery::default())).unwrap_err();
    assert_eq!(error.code(), store_unavailable());
}

#[test]
fn test_an_add_in_a_status_class_is_refused() {
    let mut service = service(&["swift-amber"]);
    let task = NewTask {
        status: Some("@terminal".to_string()),
        ..new_task("Ship it")
    };
    let error = add(&mut service, task).unwrap_err();
    assert_eq!(error.code(), status_reserved().code());
}

/// Each tag in its canonical spelling.
fn spelled(tags: &[tasks::Tag]) -> Vec<String> {
    tags.iter().map(ToString::to_string).collect()
}

// ------------------------------------------------------------ reading back

// The task an add answers is its commit's, never a read after it: a
// stream emptied between the commit and a read (one purged, as a hollow
// read looks) does not make an add that committed report failure.
#[test]
fn test_an_add_answers_the_task_its_commit_left_whatever_reads_after_it() {
    let mut service = plain(&["swift-amber"]);
    service.stores.store.hollow(true);
    let written = add(&mut service, new_task("Ship it")).unwrap();
    assert_eq!(written.task.harp_id, "swift-amber");
    assert_eq!(written.task.text, "Ship it");
    assert!(listed(&mut service, ListQuery::default()).is_empty());
}

// ------------------------------------------------------------ dead letters

// The kernel answers a dead letter only for what a step with no caller
// left gave up on (a policy's bug, a projector's): the tasks domain has
// neither, so these tests hand the use case one among the letters its
// kernel calls answered, as a call would; the test after them makes the
// kernel answer one.
fn dead_letter(service: &mut Fake, component: &str) {
    service
        .dead_letters
        .push(crate::dead_letter_sample(component));
}

fn letters(components: &[&str]) -> Vec<crate::DeadLetter> {
    components
        .iter()
        .map(|component| crate::dead_letter_sample(component))
        .collect()
}

// Every write returns the dead letters written while it ran, each once.
#[test]
fn test_every_write_returns_the_dead_letters_written_while_it_ran() {
    let mut service = service(&["swift-amber"]);
    dead_letter(&mut service, "DEAD LETTER: add");
    let written = add(&mut service, new_task("Ship it")).unwrap();
    assert_eq!(written.dead_letters, letters(&["DEAD LETTER: add"]));
    dead_letter(&mut service, "DEAD LETTER: tag");
    let written = ready(service.tag(change("swift-amber", &["x"], &[]))).unwrap();
    assert_eq!(written.dead_letters, letters(&["DEAD LETTER: tag"]));
    dead_letter(&mut service, "DEAD LETTER: status");
    let set = StatusChange {
        harp_id: "swift-amber".to_string(),
        status: Some("Done".to_string()),
        ..StatusChange::default()
    };
    let written = ready(service.set_status(set)).unwrap();
    assert_eq!(written.dead_letters, letters(&["DEAD LETTER: status"]));
    dead_letter(&mut service, "DEAD LETTER: edit");
    let edit = TextEdit {
        harp_id: "swift-amber".to_string(),
        text: "Ship it now".to_string(),
        ..TextEdit::default()
    };
    let written = ready(service.edit(edit.clone())).unwrap();
    assert_eq!(written.dead_letters, letters(&["DEAD LETTER: edit"]));
    let written = ready(service.edit(edit)).unwrap();
    assert!(written.dead_letters.is_empty(), "each is returned once");
}

// A write that fails carries the dead letters written while it ran on its
// error, each once; the error's diagnostic is the failure's own.
#[test]
fn test_every_failed_write_carries_the_dead_letters_written_while_it_ran() {
    let mut service = service(&["swift-amber", "calm-otter"]);
    add(&mut service, new_task("Ship it")).unwrap();
    let missing = || StatusChange {
        harp_id: "no-such-harp".to_string(),
        status: Some("Done".to_string()),
        ..StatusChange::default()
    };
    let edit = TextEdit {
        harp_id: "no-such-harp".to_string(),
        text: "x".to_string(),
        ..TextEdit::default()
    };
    let failures: [(&str, Result<Written, AppError>); 4] = [
        ("add", {
            dead_letter(&mut service, "DEAD LETTER: add");
            add(&mut service, new_task(""))
        }),
        ("tag", {
            dead_letter(&mut service, "DEAD LETTER: tag");
            ready(service.tag(change("no-such-harp", &["x"], &[])))
        }),
        ("status", {
            dead_letter(&mut service, "DEAD LETTER: status");
            ready(service.set_status(missing()))
        }),
        ("edit", {
            dead_letter(&mut service, "DEAD LETTER: edit");
            ready(service.edit(edit))
        }),
    ];
    for (write, failed) in failures {
        let error = failed.unwrap_err();
        let line = format!("DEAD LETTER: {write}");
        assert_eq!(error.dead_letters(), letters(&[&line]), "{write}");
        let AppError::DeadLettered { error: cause, .. } = &error else {
            panic!("{write}: {error:?}");
        };
        assert_eq!(error.code(), cause.code(), "{write}");
        assert_eq!(
            format!("{:?}", error.args()),
            format!("{:?}", cause.args()),
            "{write}"
        );
        assert_eq!(error.to_string(), cause.to_string(), "{write}");
    }
    let error = ready(service.set_status(missing())).unwrap_err();
    assert_eq!(error.code(), tasks::TaskRejection::NoTask.code());
    assert!(error.dead_letters().is_empty(), "each once");
    let written = add(&mut service, new_task("Ship more")).unwrap();
    assert!(written.dead_letters.is_empty(), "each once");
}

/// The sample letter says what its doc says: its component, then the
/// reason's key.
#[test]
fn test_the_sample_dead_letters_line_names_its_component_and_reason() {
    let sample = crate::dead_letter_sample("bookkeeping");
    assert_eq!(
        crate::dead_letter_line(&sample.letter),
        "DEAD_LETTER bookkeeping: ROUTER_REASON_UNHANDLED_HANDLER_ERROR"
    );
    assert_eq!(sample.stream, crate::task_cover("swift-amber"));
}

/// A policy of the tasks domain that is a bug: every task added is its
/// trigger, and its answer an error.
fn broken_policy() -> angzarr_embedded::angzarr_router::policy::PolicyDispatch {
    angzarr_embedded::angzarr_router::policy::PolicyDispatch::new(
        "tasks-broken",
        tasks::TASK_DOMAIN,
    )
    .on_event(tasks::TASK_DOMAIN, "ctxloom.tasks.v1.TaskAdded", |_, _| {
        Err(angzarr_embedded::angzarr_router::error::CodedError::bug("toy-broken", []).into())
    })
}

/// [`broken_policy`]'s descriptor, as a generated one would declare it:
/// from the tasks aggregate to itself, sending nothing.
fn broken_policy_descriptor() -> angzarr_embedded::v1::ComponentDescriptor {
    use angzarr_embedded::v1::{component_descriptor, ComponentDescriptor, PolicyDescriptor};
    ComponentDescriptor {
        name: "tasks-broken".to_string(),
        rules_version: "test".to_string(),
        kind: Some(component_descriptor::Kind::Policy(PolicyDescriptor {
            input_aggregates: vec![tasks::TASK_DOMAIN.to_string()],
            output_aggregate: tasks::TASK_DOMAIN.to_string(),
            sends: Vec::new(),
        })),
    }
}

// The letters a write returns are the kernel's own answer: a policy step
// it gives up on (no caller is left to hold it) is kept in the project's
// store, and the add that set it off fails carrying that very letter.
#[test]
fn test_a_writes_dead_letters_are_the_kernels_answer_and_the_stores() {
    let mut service = service(&["swift-amber"]);
    service
        .registry
        .described_policy(broken_policy_descriptor(), broken_policy())
        .unwrap();
    let error = add(&mut service, new_task("Ship it")).unwrap_err();
    let letters = error.dead_letters();
    assert_eq!(letters.len(), 1, "{error:?}");
    assert_eq!(letters[0].letter.source_component, "tasks-broken");
    let stream = angzarr_embedded::StreamRef::try_from(&letters[0].stream).unwrap();
    let kept = ready(angzarr_embedded::DeadLetterStore::dead_letters(
        service.stores.store.inner(),
        stream,
    ))
    .unwrap();
    assert_eq!(kept, letters, "kept as answered");
}

// ------------------------------------------- idempotency: a request's key
//
// The command id is given FAR earlier, at the edge, as the request's key:
// a request retried under its key sends the same command id, so the kernel
// answers what already applied DUPLICATE and nothing applies twice.

#[test]
fn test_a_status_change_retried_under_its_request_id_applies_once() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    let change = StatusChange {
        request_id: Some("r-1".to_string()),
        ..moved("swift-amber", "In Progress", None)
    };
    let first = ready(service.set_status(change.clone())).unwrap();
    let again = ready(service.set_status(change)).unwrap();
    assert_eq!(again.task, first.task, "its time of change included");
    let ids = command_ids(&mut service, "swift-amber");
    assert_eq!(ids.len(), 2, "the add, and the status change once");
    assert_eq!(ids[1], crate::request_command_id("set_status", "r-1"));
}

// DUPLICATE answers with the task as it stands: a later change by another
// request is not undone, and the retried one is not applied over it.
#[test]
fn test_an_edit_retried_after_another_change_is_not_applied_again() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    let first = TextEdit {
        request_id: Some("r-1".to_string()),
        ..edited("swift-amber", "First")
    };
    ready(service.edit(first.clone())).unwrap();
    ready(service.edit(edited("swift-amber", "Second"))).unwrap();
    let retried = ready(service.edit(first)).unwrap();
    assert_eq!(retried.task.text, "Second");
    let ids = command_ids(&mut service, "swift-amber");
    assert_eq!(ids.len(), 3, "the add and the two edits, once each");
    assert_eq!(ids[1], crate::request_command_id("edit", "r-1"));
}

#[test]
fn test_a_tag_change_retried_under_its_request_id_derives_its_command_id() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    let tagging = TagChange {
        request_id: Some("r-1".to_string()),
        ..change("swift-amber", &["x"], &[])
    };
    ready(service.tag(tagging.clone())).unwrap();
    ready(service.tag(tagging)).unwrap();
    let ids = command_ids(&mut service, "swift-amber");
    assert_eq!(
        ids,
        [ids[0].clone(), crate::request_command_id("tag", "r-1")]
    );
}

// An add's stream is its harp's, and the kernel deduplicates within a
// stream, so the key pins the harp: the names port derives it from the key
// (harp's seeded index), and the add's command id derives from it as every
// other request's does.
#[test]
fn test_an_add_under_a_request_id_takes_the_keys_harp_and_command_id() {
    let mut service = service(&["calm-otter"]);
    service.names.seed("r-1", &["swift-amber"]);
    let task = NewTask {
        request_id: Some("r-1".to_string()),
        ..new_task("Ship it")
    };
    let written = add(&mut service, task).unwrap();
    assert_eq!(written.task.harp_id, "swift-amber");
    assert_eq!(service.names.minted, 0, "no random harp minted");
    assert_eq!(
        command_ids(&mut service, "swift-amber"),
        [crate::request_command_id("add", "r-1")]
    );
}

fn keyed(key: &str, text: &str) -> NewTask {
    NewTask {
        request_id: Some(key.to_string()),
        ..new_task(text)
    }
}

/// Each listed task's harp and text.
fn held(service: &mut Fake) -> Vec<(String, String)> {
    ready(service.list(ListQuery::default()))
        .unwrap()
        .tasks()
        .map(|t| (t.harp_id.clone(), t.text.clone()))
        .collect()
}

// Another request's task on the key's first harp: the add probes the key's
// next, never merging into that task's stream.
#[test]
fn test_a_keyed_add_whose_first_harp_is_held_lands_on_its_next() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Theirs")).unwrap();
    service.names.seed("r-1", &["swift-amber", "calm-otter"]);
    let written = add(&mut service, keyed("r-1", "Mine")).unwrap();
    assert_eq!(written.task.harp_id, "calm-otter");
    let mut tasks = held(&mut service);
    tasks.sort();
    assert_eq!(
        tasks,
        [
            ("calm-otter".to_string(), "Mine".to_string()),
            ("swift-amber".to_string(), "Theirs".to_string())
        ]
    );
    assert_eq!(
        command_ids(&mut service, "swift-amber").len(),
        1,
        "theirs alone"
    );
    assert_eq!(
        command_ids(&mut service, "calm-otter"),
        [crate::request_command_id("add", "r-1")]
    );
}

// The retry probes the same order: past the held first harp to its own,
// answered DUPLICATE there, never on to a third.
#[test]
fn test_a_keyed_add_retried_after_a_probe_answers_with_the_task_it_added() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Theirs")).unwrap();
    service
        .names
        .seed("r-1", &["swift-amber", "calm-otter", "brisk-oak"]);
    let first = add(&mut service, keyed("r-1", "Mine")).unwrap();
    let again = add(&mut service, keyed("r-1", "Mine")).unwrap();
    assert_eq!(first.task.harp_id, "calm-otter");
    assert_eq!(again.task, first.task);
    let mut harps: Vec<String> = held(&mut service).into_iter().map(|(h, _)| h).collect();
    harps.sort();
    assert_eq!(harps, ["calm-otter", "swift-amber"], "nothing on brisk-oak");
    assert_eq!(
        command_ids(&mut service, "calm-otter").len(),
        1,
        "added once"
    );
}

// The task that held the key's first harp is purged after the add probed
// past it: the retry still finds its own add on the next harp, every probed
// position checked for it before anything is added, and adds nothing on the
// freed one.
#[cfg(feature = "purge")]
#[test]
fn test_a_keyed_add_retried_after_a_passed_harp_is_purged_answers_with_its_task() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Theirs")).unwrap();
    service.names.seed("r-1", &["swift-amber", "calm-otter"]);
    let first = add(&mut service, keyed("r-1", "Mine")).unwrap();
    assert_eq!(first.task.harp_id, "calm-otter");
    crate::fakes::purge(service.stores.store.inner(), "swift-amber");
    assert_eq!(held(&mut service).len(), 1, "theirs purged");
    let again = add(&mut service, keyed("r-1", "Mine")).unwrap();
    assert_eq!(again.task, first.task);
    let harps: Vec<String> = held(&mut service).into_iter().map(|(h, _)| h).collect();
    assert_eq!(harps, ["calm-otter"], "nothing added on the freed harp");
}

// Every probed harp held by another request's task: refused, nothing added.
#[test]
fn test_a_keyed_add_whose_every_probed_harp_is_held_is_refused() {
    let harps = [
        "swift-amber",
        "calm-otter",
        "brisk-oak",
        "dusky-fox",
        "pale-wren",
        "bold-elm",
        "quiet-moth",
        "keen-lark",
    ];
    assert_eq!(harps.len(), crate::KEYED_PROBES as usize);
    let mut service = service(&harps);
    for _ in harps {
        add(&mut service, new_task("Theirs")).unwrap();
    }
    service.names.seed("r-1", &harps);
    let error = add(&mut service, keyed("r-1", "Mine")).unwrap_err();
    assert_eq!(
        error,
        AppError::AddRequestIdCollides {
            request_id: "r-1".to_string(),
            probes: crate::KEYED_PROBES,
        }
    );
    assert!(
        matches!(error, AppError::AddRequestIdCollides { .. }),
        "{error:?}"
    );
    assert_eq!(
        error.english(),
        "every one of the 8 task ids request id r-1 derives holds another request's task: give this add a new request id"
    );
    let probed: Vec<(String, u64)> = (0..8).map(|p| ("r-1".to_string(), p)).collect();
    assert_eq!(service.names.probed, probed, "positions 0 to 7, each once");
    let tasks = held(&mut service);
    assert_eq!(tasks.len(), harps.len());
    assert!(tasks.iter().all(|(_, text)| text == "Theirs"), "{tasks:?}");
}

// O's starting point: once the key pins the harp an add mints, a retried
// add finds its first on that harp's stream and answers with it.
#[test]
fn test_an_add_retried_under_its_request_id_answers_with_the_first_task() {
    let mut service = service(&["swift-amber", "calm-otter"]);
    let task = NewTask {
        request_id: Some("r-1".to_string()),
        ..new_task("Ship it")
    };
    let first = add(&mut service, task.clone()).unwrap();
    let again = add(&mut service, task).unwrap();
    assert_eq!(again.task.harp_id, first.task.harp_id);
    assert_eq!(listed(&mut service, ListQuery::default()), ["swift-amber"]);
}

#[test]
fn test_without_a_request_id_each_request_is_its_own() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    let change = moved("swift-amber", "In Progress", None);
    ready(service.set_status(change.clone())).unwrap();
    ready(service.set_status(change)).unwrap();
    assert_eq!(command_ids(&mut service, "swift-amber").len(), 3);
}

// A key given blank is given: refused, never read as none (which would
// make the retry a second request), before anything is read.
#[test]
fn test_a_blank_request_id_is_refused_before_anything_is_read() {
    let mut service = configured(&["unreadable"]);
    let blank = AppError::Blank {
        field: "request_id",
    };
    for key in ["", " "] {
        let key = Some(key.to_string());
        let moving = StatusChange {
            request_id: key.clone(),
            ..moved("swift-amber", "Done", None)
        };
        assert_eq!(ready(service.set_status(moving)).unwrap_err(), blank);
        let tagging = TagChange {
            request_id: key.clone(),
            ..change("swift-amber", &["x"], &[])
        };
        assert_eq!(ready(service.tag(tagging)).unwrap_err(), blank);
        let editing = TextEdit {
            request_id: key.clone(),
            ..edited("swift-amber", "New")
        };
        assert_eq!(ready(service.edit(editing)).unwrap_err(), blank);
        let adding = NewTask {
            request_id: key,
            ..new_task("Ship it")
        };
        assert_eq!(ready(service.add(adding)).unwrap_err(), blank);
    }
    assert!(service.configuration.asked == 0, "no configuration read");
    assert!(service.identity.pins.is_empty(), "no project resolved");
}

// ------------------------------------------------------- the seed's race

/// Another process seeding `store`'s schema stream with `tags` alone.
fn seeded_meanwhile(store: &angzarr_embedded::angzarr_ports::memory::MemoryStore, tags: &[&str]) {
    use angzarr_embedded::v1::{CommandBook, Cover};
    use angzarr_embedded::{CommandBookExt, Kernel, Sampled};
    let registry = crate::registry();
    let declare = tasks::schema::Declare {
        add: tags
            .iter()
            .map(|tag| tagma_core::Tag::parse(tag).unwrap().into())
            .collect(),
        remove: vec![],
    };
    let cover = Cover {
        aggregate: tasks::schema::SCHEMA_DOMAIN.to_string(),
        root: Some(tasks::schema::schema_root()),
        edition: None,
    };
    let book = CommandBook::command(cover, tasks::schema::SchemaCommand::from(declare).to_any());
    let sampled = Sampled {
        now: ports::Timestamp {
            seconds: 1_700_000_000,
            nanos: 0,
        },
        command_id: angzarr_embedded::v1::Uuid::from_bytes([0xee; 16]),
    };
    ready(
        Kernel::new(&registry)
            .on_retryable(kernel_runner::KERNEL_RETRY)
            .handle::<tasks::schema::SchemaAggregate, _>(store, book, &sampled),
    )
    .unwrap_or_else(|failure| panic!("{failure:?}"))
    .accepted()
    .expect("the seed accepted");
}

/// The events on `service`'s store's schema stream.
fn schema_events(service: &mut Fake) -> usize {
    let cover = angzarr_embedded::v1::Cover {
        aggregate: tasks::schema::SCHEMA_DOMAIN.to_string(),
        root: Some(tasks::schema::schema_root()),
        edition: None,
    };
    ready(read_from(&service.stores.store, &cover, 0))
        .unwrap()
        .map_or(0, |slice| slice.pages.len())
}

// Two writers seeding one store at once land one seed: the seed is sent at
// the head its shaping read saw (empty), so another's seed landing between
// that read and the write is the kernel's conflict, and the retry reads the
// stream declared and sends nothing. The race is forced: the other's seed
// lands just before the kernel's own read of the stream.
#[test]
fn test_a_seed_racing_another_lands_once_and_keeps_the_others() {
    let mut service = plain(&["swift-amber"]);
    // The reads: the schema's first load, the seed's shaping load, then
    // the kernel's own for the send: the other's seed lands before that.
    service.stores.store.before_nth(
        At::Read,
        3,
        Box::new(|store: &MemoryStore| {
            seeded_meanwhile(
                store,
                &["tagma.keys-per-item:lang=1", r#"tagma.permit:"lang:*""#],
            )
        }),
    );
    add(&mut service, new_task("Ship it")).unwrap();
    assert!(service.stores.store.ran(At::Read), "the other seeded");
    assert_eq!(schema_events(&mut service), 1, "one seed");
    assert_eq!(service.delay.slept.len(), 1, "the stale head, retried once");
    let exported = ready(crate::SchemaService::schema_export(&mut service, None)).unwrap();
    assert_eq!(
        exported,
        ["tagma.keys-per-item:lang=1", r#"tagma.permit:"lang:*""#],
        "the other's seed stands"
    );
}

// A store already declared is read and never seeded again, whatever it
// holds: an emptied schema stays empty.
#[test]
fn test_a_declared_store_is_never_seeded_again() {
    let mut service = plain(&["swift-amber", "calm-otter"]).with_configuration(FakeConfiguration {
        declarations: Vec::new(),
        asked: 0,
    });
    ready(service.add(new_task("Ship it"))).unwrap();
    let (permits, rules): (Vec<&str>, Vec<&str>) = crate::SEEDED_SCHEMA
        .iter()
        .partition(|spelled| spelled.starts_with("tagma.permit:"));
    declare(&mut service, &[], &rules);
    ready(service.add(new_task("Again"))).unwrap();
    let exported = ready(crate::SchemaService::schema_export(&mut service, None)).unwrap();
    let mut seeded: Vec<String> = permits
        .iter()
        .map(|spelled| tagma_core::Tag::parse(spelled).unwrap().to_string())
        .collect();
    seeded.sort();
    assert_eq!(exported, seeded, "the rules removed stay removed");
}

/// The domain's refusal of a status that starts with the class sigil: its
/// code, whatever the status.
fn status_reserved() -> tasks::TaskRejection {
    tasks::TaskRejection::StatusReserved {
        status: String::new(),
    }
}

/// The domain's refusal of a trigger given with another status: its code,
/// whatever the statuses.
fn trigger_with_status() -> tasks::TaskRejection {
    tasks::TaskRejection::TriggerWithStatus {
        status: String::new(),
        defers: String::new(),
    }
}

/// angzarr-ports' code for a store that could not say: its code, whatever
/// the cause.
fn store_unavailable() -> String {
    use angzarr_embedded::angzarr_ports::{Cause, StoreError};
    StoreError::Unavailable(Cause::new("", []))
        .code()
        .to_string()
}

// ------------------------------------------------------------ the taskloom namespace

// `taskloom:` is where a task's metadata is read as virtual tags
// (`taskloom:in-status`): no write may put a tag there, so a stored tag
// could never stand in for the fact.
#[test]
fn test_a_write_may_not_put_a_tag_in_the_taskloom_namespace() {
    let mut service = service(&["swift-amber"]);
    add(&mut service, new_task("Ship it")).unwrap();
    for tag in [
        "taskloom:status=Done",
        "taskloom:has-trigger",
        "taskloom:priority=9",
        "taskloom:in-status=0",
        "taskloom:made-up",
    ] {
        let refused = [
            add(&mut service, tagged(&[tag])).unwrap_err(),
            ready(service.tag(change("swift-amber", &[tag], &[]))).unwrap_err(),
        ];
        for error in refused {
            assert_eq!(
                error.code(),
                crate::fakes::tag_code("tag-reserved-namespace"),
                "{tag}"
            );
            assert!(error.to_string().contains("namespace=taskloom"), "{error}");
        }
    }
}
