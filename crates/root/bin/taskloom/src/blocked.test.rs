//! Blocked: a status that, like Deferred, is entered only with a trigger
//! (what the task waits on), enforced by the store's aggregate so no path
//! can bypass it. The spec is `docs/plans/blocked-status.md`; these tests
//! are its interface, drawn through the real binary.

use serde_json::{json, Value};

use super::{one_document, Jq};

const BLOCKER: &str = "waiting on the legal sign-off";

/// `args`, in JSON, as a success.
fn ok(jq: &Jq, args: &[&str]) -> Value {
    let mut args = args.to_vec();
    args.extend(["--format", "json"]);
    jq.ok(&args)
}

/// A task `jq.harp` moved to Blocked on [`BLOCKER`].
fn blocked(jq: &Jq) -> Value {
    ok(
        jq,
        &[
            "tasks",
            "set",
            &jq.harp,
            "--status",
            "Blocked",
            "--trigger",
            BLOCKER,
        ],
    )
}

#[test]
fn test_blocked_is_a_default_status_between_to_do_and_deferred_that_needs_a_trigger() {
    let jq = Jq::new("blocked-taxonomy-harp");
    let statuses = ok(&jq, &["manage", "schema", "statuses", "list"]);
    assert_eq!(
        statuses,
        json!([
            {"name": "In Progress", "order": 0, "terminal": false, "requires_trigger": false},
            {"name": "To Do", "order": 1, "terminal": false, "requires_trigger": false},
            {"name": "Blocked", "order": 2, "terminal": false, "requires_trigger": true},
            {"name": "Deferred", "order": 3, "terminal": false, "requires_trigger": true},
            {"name": "Done", "order": 4, "terminal": true, "requires_trigger": false},
            {"name": "Archived", "order": 5, "terminal": true, "requires_trigger": false},
        ])
    );
}

#[test]
fn test_a_task_is_blocked_with_a_trigger_that_records_what_it_waits_on() {
    let jq = Jq::new("blocked-set-harp");
    let set = blocked(&jq);
    assert_eq!(set["status"], "Blocked");
    assert_eq!(set["trigger"], BLOCKER);
    assert!(set["deferred_since"].is_null(), "blocked is not deferred");
    let shown = &ok(&jq, &["tasks", "show", &jq.harp])[0];
    assert_eq!(shown["status"], "Blocked");
    assert_eq!(shown["trigger"], BLOCKER);
    assert!(shown["deferred_since"].is_null());
}

#[test]
fn test_a_task_is_added_blocked_with_a_trigger() {
    let jq = Jq::new("blocked-add-harp");
    let added = ok(
        &jq,
        &[
            "tasks",
            "add",
            "Ship it later",
            "--status",
            "Blocked",
            "--trigger",
            BLOCKER,
        ],
    );
    assert_eq!(added["status"], "Blocked");
    assert_eq!(added["trigger"], BLOCKER);
}

#[test]
fn test_blocking_without_a_trigger_is_refused_by_the_store_whichever_way_it_is_asked() {
    let jq = Jq::new("blocked-refused-harp");
    let refusal = |args: &[&str]| {
        let mut args = args.to_vec();
        args.extend(["--format", "json"]);
        let ran = jq.env.run(&args);
        assert_eq!(ran.code, 48, "{args:?}: {}", ran.stdout);
        assert_eq!(ran.stdout, "", "{args:?}");
        one_document(&ran.stderr)
    };
    let expected = json!({
        "code": super::codes::blocker_required(),
        "args": {},
        "message": "a Blocked task needs a blocker: what it is waiting on",
    });
    assert_eq!(
        refusal(&["tasks", "set", &jq.harp, "--status", "Blocked"]),
        expected
    );
    assert_eq!(
        refusal(&["tasks", "add", "x", "--status", "Blocked"]),
        expected
    );
    // A clear in the same breath names no blocker either.
    assert_eq!(
        refusal(&[
            "tasks",
            "set",
            &jq.harp,
            "--status",
            "Blocked",
            "--clear-trigger"
        ]),
        expected
    );
    let shown = &ok(&jq, &["tasks", "show", &jq.harp])[0];
    assert_eq!(shown["status"], "To Do", "a refusal changes nothing");
}

#[test]
fn test_clearing_the_trigger_unblocks_the_task_to_the_status_it_was_blocked_from() {
    let jq = Jq::new("blocked-clear-harp");
    ok(&jq, &["tasks", "set", &jq.harp, "--status", "In Progress"]);
    blocked(&jq);
    let cleared = ok(&jq, &["tasks", "set", &jq.harp, "--clear-trigger"]);
    assert_eq!(cleared["status"], "In Progress");
    assert_eq!(cleared["trigger"], "");
}

#[test]
fn test_moving_a_blocked_task_to_another_status_clears_its_trigger() {
    let jq = Jq::new("blocked-leave-harp");
    blocked(&jq);
    let done = ok(&jq, &["tasks", "set", &jq.harp, "--status", "Done"]);
    assert_eq!(done["status"], "Done");
    assert_eq!(done["trigger"], "");
}

#[test]
fn test_a_trigger_alone_replaces_the_blocker_and_keeps_the_task_blocked() {
    let jq = Jq::new("blocked-replace-harp");
    blocked(&jq);
    let replaced = ok(
        &jq,
        &["tasks", "set", &jq.harp, "--trigger", "the vendor's reply"],
    );
    assert_eq!(replaced["status"], "Blocked");
    assert_eq!(replaced["trigger"], "the vendor's reply");
}

#[test]
fn test_a_trigger_alone_on_a_task_not_parked_still_defers_it() {
    let jq = Jq::new("blocked-defers-harp");
    let deferred = ok(&jq, &["tasks", "set", &jq.harp, "--trigger", "the release"]);
    assert_eq!(deferred["status"], "Deferred");
}

#[test]
fn test_a_task_moved_between_blocked_and_deferred_needs_the_new_trigger_given() {
    let jq = Jq::new("blocked-between-harp");
    blocked(&jq);
    jq.refused(
        &[
            "tasks", "set", &jq.harp, "--status", "Deferred", "--format", "json",
        ],
        "tasks-trigger-required",
    );
    let deferred = ok(
        &jq,
        &[
            "tasks",
            "set",
            &jq.harp,
            "--status",
            "Deferred",
            "--trigger",
            "the release",
        ],
    );
    assert_eq!(deferred["trigger"], "the release");
    // The status it returns to is the one it was parked from, not Blocked.
    let revived = ok(&jq, &["tasks", "set", &jq.harp, "--clear-trigger"]);
    assert_eq!(revived["status"], "To Do");
}

#[test]
fn test_a_trigger_with_a_status_that_takes_none_is_refused_as_before() {
    let jq = Jq::new("blocked-trigger-with-done-harp");
    jq.refused(
        &[
            "tasks",
            "set",
            &jq.harp,
            "--status",
            "Done",
            "--trigger",
            "later",
            "--format",
            "json",
        ],
        "tasks-trigger-with-status",
    );
}

#[test]
fn test_open_lists_a_blocked_task_and_terminal_does_not_with_no_class_code_changed() {
    let jq = Jq::new("blocked-classes-harp");
    blocked(&jq);
    let listed = |status: &str, all: bool| {
        let mut args = vec!["tasks", "list", "--status", status];
        if all {
            args.push("--all");
        }
        let found = ok(&jq, &args);
        found
            .as_array()
            .expect("array")
            .iter()
            .map(|t| t["harp_id"].as_str().expect("harp").to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(listed("@open", false), std::slice::from_ref(&jq.harp));
    assert!(listed("@terminal", true).is_empty());
    assert_eq!(listed("Blocked", false), std::slice::from_ref(&jq.harp));
}

#[test]
fn test_the_default_listing_shows_a_blocked_task_which_it_hides_when_deferred() {
    let jq = Jq::new("blocked-default-view-harp");
    blocked(&jq);
    let listed = ok(&jq, &["tasks", "list"]);
    assert_eq!(
        listed.as_array().expect("array").len(),
        1,
        "blocked is active"
    );
    ok(
        &jq,
        &[
            "tasks",
            "set",
            &jq.harp,
            "--status",
            "Deferred",
            "--trigger",
            "later",
        ],
    );
    let listed = ok(&jq, &["tasks", "list"]);
    assert_eq!(
        listed.as_array().expect("array").len(),
        0,
        "deferred is hidden"
    );
}

#[test]
fn test_text_names_the_blocker_as_the_trigger_with_no_deferral_age() {
    let jq = Jq::new("blocked-text-harp");
    blocked(&jq);
    let text = jq.env.run(&["tasks", "list", "--format", "text"]);
    assert!(text.ok, "{}", text.stderr);
    assert!(
        text.stdout.contains(&format!("(trigger: {BLOCKER})")),
        "{}",
        text.stdout
    );
    assert!(!text.stdout.contains("deferred"), "{}", text.stdout);
}

#[test]
fn test_a_blocked_task_is_selected_by_has_trigger_and_never_by_the_deferred_duration() {
    let jq = Jq::new("blocked-virtual-harp");
    blocked(&jq);
    let count = |query: &str| {
        ok(&jq, &["tasks", "list", "--tag-query", query])
            .as_array()
            .expect("array")
            .len()
    };
    assert_eq!(count("taskloom:has-trigger"), 1);
    assert_eq!(count("taskloom:status=Blocked"), 1);
    assert_eq!(
        count("taskloom:deferred>=0h"),
        0,
        "only Deferred is deferred"
    );
}
