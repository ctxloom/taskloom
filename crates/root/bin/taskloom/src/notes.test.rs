//! Acceptance: notes on a task, through the real binary. `tasks note add`,
//! `edit` and `remove` change one note each; `tasks show` prints every
//! note with who added it and when, and who last edited it and when, in
//! text and JSON; `tasks list` writes none, and finds a task by a word
//! only its notes hold.

use serde_json::Value;

use super::{codes, Jq};

/// The editing session: another than the one that added the note.
const EDITOR: &str = "note-editor-harp";

/// `notes`, each as `(id, text, origin_session, edited_session)`.
fn notes(task: &Value) -> Vec<(u64, String, String, String)> {
    let text = |note: &Value, field: &str| note[field].as_str().unwrap_or_default().to_string();
    task["notes"]
        .as_array()
        .unwrap_or_else(|| panic!("notes: {task}"))
        .iter()
        .map(|note| {
            let id = note["id"].as_u64().expect("an id");
            let (text, by, edited) = (
                text(note, "text"),
                text(note, "origin_session"),
                text(note, "edited_session"),
            );
            (id, text, by, edited)
        })
        .collect()
}

/// An instant as the JSON writes one: RFC 3339, in UTC.
fn rfc3339(value: &Value) -> &str {
    let at = value
        .as_str()
        .unwrap_or_else(|| panic!("an instant: {value}"));
    assert!(at.starts_with("20") && at.ends_with('Z'), "{at}");
    at
}

#[test]
#[ignore = "red: task notes (used-elite)"]
fn test_notes_added_edited_and_removed_are_shown_with_who_and_when() {
    let jq = Jq::new("note-author-harp");
    let harp = jq.harp.as_str();
    let added = jq.ok(&[
        "tasks", "note", "add", harp, "Checked", "the", "lock", "file", "--format", "json",
    ]);
    let note = |id, text: &str, by: &str, edited: &str| {
        (id, text.to_string(), by.to_string(), edited.to_string())
    };
    assert_eq!(
        notes(&added),
        [note(1, "Checked the lock file", "note-author-harp", "")]
    );
    jq.ok(&[
        "tasks",
        "note",
        "add",
        harp,
        "And the cache",
        "--format",
        "json",
    ]);
    let edited = jq.env.run_with(
        &[
            "tasks",
            "note",
            "edit",
            harp,
            "1",
            "Checked it twice",
            "--format",
            "json",
        ],
        &[("CTXLOOM_SESSION_HARP", EDITOR)],
    );
    assert!(edited.ok, "{}", edited.stderr);
    jq.ok(&["tasks", "note", "remove", harp, "2", "--format", "json"]);

    let shown = jq.ok(&["tasks", "show", harp, "--format", "json"]);
    assert_eq!(
        notes(&shown),
        [note(1, "Checked it twice", "note-author-harp", EDITOR)]
    );
    let (created, edited) = (
        rfc3339(&shown["notes"][0]["created_at"]),
        rfc3339(&shown["notes"][0]["edited_at"]),
    );
    assert!(edited >= created, "{edited} after {created}");
    assert_eq!(shown["text"], "Ship it", "the task's text untouched");

    let text = jq.env.run(&["tasks", "show", harp, "--format", "text"]);
    assert!(text.ok, "{}", text.stderr);
    assert!(
        text.stdout.contains(&format!(
            "\n\nnote 1 by note-author-harp at {created}, edited by {EDITOR} at {edited}\nChecked it twice\n"
        )),
        "{}",
        text.stdout
    );
    assert!(!text.stdout.contains("And the cache"), "{}", text.stdout);

    // An id removed is never given again.
    let again = jq.ok(&["tasks", "note", "add", harp, "Third", "--format", "json"]);
    let ids: Vec<u64> = notes(&again).into_iter().map(|(id, ..)| id).collect();
    assert_eq!(ids, [1, 3]);
}

#[test]
#[ignore = "red: task notes (used-elite)"]
fn test_a_listing_writes_no_notes_and_finds_a_task_by_a_word_only_a_note_holds() {
    let jq = Jq::new("note-list-harp");
    let harp = jq.harp.as_str();
    jq.env.seed("Ship that");
    jq.ok(&[
        "tasks",
        "note",
        "add",
        harp,
        "The lockfile is flaky",
        "--format",
        "json",
    ]);

    let listed = jq.env.list();
    assert_eq!(listed.len(), 2);
    for task in &listed {
        assert!(
            task.get("notes").is_none(),
            "a listing writes no notes: {task}"
        );
    }
    let found = jq.ok(&["tasks", "list", "--term", "LOCKFILE", "--format", "json"]);
    let harps: Vec<&str> = found
        .as_array()
        .expect("an array")
        .iter()
        .filter_map(|task| task["harp_id"].as_str())
        .collect();
    assert_eq!(harps, [harp]);
}

#[test]
#[ignore = "red: task notes (used-elite)"]
fn test_a_note_command_is_refused_with_its_envelope() {
    let jq = Jq::new("note-refused-harp");
    let harp = jq.harp.as_str();
    jq.refused(
        &["tasks", "note", "edit", harp, "1", "x", "--format", "json"],
        &codes::no_note(),
    );
    jq.refused(
        &["tasks", "note", "remove", harp, "1", "--format", "json"],
        &codes::no_note(),
    );
    jq.refused(
        &["tasks", "note", "add", harp, " ", "--format", "json"],
        &codes::text_required(),
    );
    jq.refused(
        &[
            "tasks",
            "note",
            "add",
            "no-such-task",
            "x",
            "--format",
            "json",
        ],
        &codes::no_task(),
    );
}
