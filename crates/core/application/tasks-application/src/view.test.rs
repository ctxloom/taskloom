//! A task's read-time values.

use ports::Timestamp;
use tasks::TaskState;

use super::{is_active, is_terminal, text_hash, Note, StatusInfo, Task, DEFAULT_STATUSES};

#[test]
fn test_done_and_archived_are_terminal_and_nothing_else_is() {
    assert!(is_terminal("Done"));
    assert!(is_terminal("Archived"));
    for open in ["To Do", "In Progress", "Deferred", "Blocked", ""] {
        assert!(!is_terminal(open), "{open}");
    }
}

#[test]
fn test_the_text_hash_is_the_head_of_the_trimmed_texts_sha256() {
    // sha256("hello") = 2cf24dba5fb0a30e...
    assert_eq!(text_hash("hello"), "2cf24dba5fb0");
    assert_eq!(text_hash("  hello\n"), "2cf24dba5fb0", "trimmed first");
}

#[test]
fn test_a_task_carries_its_state_and_the_values_derived_from_it() {
    let at = Timestamp {
        seconds: 1_700_000_000,
        nanos: 5,
    };
    let state = TaskState {
        harp_id: "swift-amber".to_string(),
        text: "hello".to_string(),
        status: "Done".to_string(),
        trigger: "the release".to_string(),
        origin_session: "calm-otter-fox".to_string(),
        tags: vec![tag("a"), tag("b")],
        created_at: at,
        ..TaskState::default()
    };
    assert_eq!(
        Task::of(&state),
        Task {
            harp_id: "swift-amber".to_string(),
            text: "hello".to_string(),
            status: "Done".to_string(),
            checked: true,
            text_hash: "2cf24dba5fb0".to_string(),
            trigger: "the release".to_string(),
            origin_session: "calm-otter-fox".to_string(),
            tags: vec![tag("a"), tag("b")],
            created_at: at,
            status_set_at: Timestamp::default(),
            deferred_since: None,
            notes: Vec::new(),
        }
    );
}

#[test]
fn test_a_task_carries_its_notes_whole_in_order() {
    let at = |seconds| Timestamp { seconds, nanos: 0 };
    let state = TaskState {
        harp_id: "swift-amber".to_string(),
        notes: vec![
            tasks::Note {
                id: 1,
                text: "Checked the lock file".to_string(),
                origin_session: "calm-otter".to_string(),
                created_at: at(10),
                edited_at: Some(at(12)),
                edited_session: "brisk-heron".to_string(),
            },
            tasks::Note {
                id: 3,
                text: "And the cache".to_string(),
                origin_session: String::new(),
                created_at: at(11),
                edited_at: None,
                edited_session: String::new(),
            },
        ],
        last_note_id: 3,
        ..TaskState::default()
    };
    assert_eq!(
        Task::of(&state).notes,
        [
            Note {
                id: 1,
                text: "Checked the lock file".to_string(),
                origin_session: "calm-otter".to_string(),
                created_at: at(10),
                edited_at: Some(at(12)),
                edited_session: "brisk-heron".to_string(),
            },
            Note {
                id: 3,
                text: "And the cache".to_string(),
                origin_session: String::new(),
                created_at: at(11),
                edited_at: None,
                edited_session: String::new(),
            },
        ]
    );
}

#[test]
fn test_a_deferred_task_carries_when_it_was_deferred_and_a_revived_one_does_not() {
    let since = Timestamp {
        seconds: 1_700_000_100,
        nanos: 7,
    };
    let deferred = TaskState {
        harp_id: "swift-amber".to_string(),
        status: "Deferred".to_string(),
        trigger: "the release".to_string(),
        deferred_since: Some(since),
        ..TaskState::default()
    };
    assert_eq!(Task::of(&deferred).deferred_since, Some(since));
    // The state remembers when the task last entered Deferred; a task
    // that left it is not deferred since then.
    let revived = TaskState {
        status: "To Do".to_string(),
        trigger: String::new(),
        ..deferred
    };
    assert_eq!(Task::of(&revived).deferred_since, None);
}

#[test]
fn test_an_open_task_is_not_checked() {
    let state = TaskState {
        status: "To Do".to_string(),
        ..TaskState::default()
    };
    assert!(!Task::of(&state).checked);
}

fn tag(key: &str) -> tasks::Tag {
    tasks::Tag {
        namespace: None,
        key: key.to_string(),
        value: None,
    }
}

// ------------------------------------------------------------ shown

fn spelled(s: &str) -> tasks::Tag {
    crate::tags::parse(s).unwrap().unwrap()
}

#[test]
fn test_tagma_tags_are_hidden_by_default_and_the_rest_shown() {
    let shown = super::Shown::default();
    assert!(!shown.shows(&spelled("tagma:x")));
    assert!(!shown.shows(&spelled("tagma.hide:x=true")));
    assert!(shown.shows(&spelled("urgent")));
    assert!(shown.shows(&spelled("tagmatic:x")));
}

#[test]
fn test_the_schemas_hide_facts_decide_what_is_shown() {
    let schema: Vec<tasks::Tag> = [
        r#"tagma.hide:"triage:cwe"=true"#,
        r#"tagma.hide:"tagma:*"=false"#,
    ]
    .iter()
    .map(|s| tagma_core::Tag::parse(s).unwrap().into())
    .collect();
    let shown = super::Shown::of(&schema);
    let tags = [
        spelled("triage:cwe=79"),
        spelled("triage:kind=chore"),
        spelled("tagma:x"),
    ];
    assert_eq!(shown.shown(&tags), [&tags[1], &tags[2]]);
}

#[test]
fn test_blocked_is_a_default_status_after_to_do_that_requires_a_trigger_and_is_not_terminal() {
    assert_eq!(
        DEFAULT_STATUSES.as_slice(),
        [
            "In Progress",
            "To Do",
            "Blocked",
            "Deferred",
            "Done",
            "Archived"
        ]
        .as_slice()
    );
    let blocked = StatusInfo::of("Blocked", 2);
    assert!(blocked.requires_trigger);
    assert!(!blocked.terminal);
    assert!(is_active("Blocked"), "a blocked task is listed by default");
    assert!(!is_active("Deferred"));
    assert!(!StatusInfo::of("To Do", 1).requires_trigger);
}

#[test]
fn test_a_blocked_task_reports_no_deferred_since_whatever_the_state_remembers() {
    let at = Timestamp {
        seconds: 1_700_000_000,
        nanos: 0,
    };
    let state = TaskState {
        harp_id: "swift-amber".to_string(),
        text: "hello".to_string(),
        status: "Blocked".to_string(),
        trigger: "the vendor".to_string(),
        deferred_since: Some(at),
        ..TaskState::default()
    };
    assert_eq!(Task::of(&state).deferred_since, None);
}
