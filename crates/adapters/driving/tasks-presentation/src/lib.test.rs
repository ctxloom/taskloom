//! A task's shape as a program reads it.

use std::path::PathBuf;

use presentation::write_json;
use serde_json::json;
use tasks_application::{
    Note, PermitList, Project, Reach, Row, SchemaSummary, Summary, TagCount, TargetSummary, Task,
    Timestamp,
};

use super::{
    headline, project_dir, project_label, rfc3339, spelled, CompactJson, PermitsJson, RangeJson,
    RowJson, SchemaJson, SummaryJson, TagCountJson, TargetJson, TaskJson,
};

fn task(harp: &str, status: &str) -> Task {
    Task {
        harp_id: harp.to_string(),
        text: "Ship it".to_string(),
        status: status.to_string(),
        checked: status == "Done",
        text_hash: "0123456789ab".to_string(),
        trigger: String::new(),
        origin_session: String::new(),
        tags: Vec::new(),
        created_at: Timestamp {
            seconds: 1_781_058_920,
            nanos: 837_009_562,
        },
        status_set_at: Timestamp::default(),
        deferred_since: None,
        notes: Vec::new(),
    }
}

fn json(task: &Task) -> String {
    let mut out = Vec::new();
    write_json(&mut out, &TaskJson::of(task)).unwrap();
    String::from_utf8(out).unwrap()
}

#[test]
fn test_an_instant_is_rfc3339_in_utc_with_only_the_digits_it_needs() {
    let at = |seconds, nanos| rfc3339(Timestamp { seconds, nanos });
    assert_eq!(
        at(1_781_058_920, 837_009_562),
        "2026-06-10T02:35:20.837009562Z"
    );
    assert_eq!(at(1_781_058_920, 500_000_000), "2026-06-10T02:35:20.5Z");
    assert_eq!(at(1_781_058_920, 0), "2026-06-10T02:35:20Z");
}

#[test]
fn test_a_task_as_json_is_gos_shape_in_gos_order() {
    let mut task = task("swift-amber", "To Do");
    task.tags = vec![tag("a")];
    task.origin_session = "calm-otter-fox".to_string();
    task.trigger = "later".to_string();
    assert_eq!(
        json(&task),
        r#"{
  "harp_id": "swift-amber",
  "text": "Ship it",
  "status": "To Do",
  "checked": false,
  "text_hash": "0123456789ab",
  "trigger": "later",
  "origin_session": "calm-otter-fox",
  "tags": [
    "a"
  ],
  "created_at": "2026-06-10T02:35:20.837009562Z",
  "deferred_since": null,
  "derived_priority": null
}
"#
    );
}

/// Two notes: the first edited, the second added in no session.
fn notes() -> Vec<Note> {
    let at = |seconds| Timestamp { seconds, nanos: 0 };
    vec![
        Note {
            id: 1,
            text: "Checked the lock file".to_string(),
            origin_session: "calm-otter".to_string(),
            created_at: at(1_781_058_921),
            edited_at: Some(at(1_781_058_923)),
            edited_session: "brisk-heron".to_string(),
        },
        Note {
            id: 3,
            text: "And the cache".to_string(),
            origin_session: String::new(),
            created_at: at(1_781_058_922),
            edited_at: None,
            edited_session: String::new(),
        },
    ]
}

// `tasks show` writes the task's notes, last, every one in order; a
// listing's tasks (`TaskJson::of` alone) write no `notes` key at all.
#[test]
#[ignore = "red: task notes (used-elite)"]
fn test_a_task_shown_writes_its_notes_last_each_in_this_order() {
    let mut task = task("swift-amber", "To Do");
    task.notes = notes();
    let mut out = Vec::new();
    write_json(&mut out, &TaskJson::of(&task).with_notes(&task.notes)).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        r#"{
  "harp_id": "swift-amber",
  "text": "Ship it",
  "status": "To Do",
  "checked": false,
  "text_hash": "0123456789ab",
  "trigger": "",
  "origin_session": "",
  "tags": [],
  "created_at": "2026-06-10T02:35:20.837009562Z",
  "deferred_since": null,
  "derived_priority": null,
  "notes": [
    {
      "id": 1,
      "text": "Checked the lock file",
      "origin_session": "calm-otter",
      "created_at": "2026-06-10T02:35:21Z",
      "edited_at": "2026-06-10T02:35:23Z",
      "edited_session": "brisk-heron"
    },
    {
      "id": 3,
      "text": "And the cache",
      "origin_session": "",
      "created_at": "2026-06-10T02:35:22Z",
      "edited_at": null,
      "edited_session": ""
    }
  ]
}
"#
    );
}

#[test]
#[ignore = "red: task notes (used-elite)"]
fn test_a_task_shown_with_no_notes_writes_an_empty_list() {
    let task = task("swift-amber", "To Do");
    let mut out = Vec::new();
    write_json(&mut out, &TaskJson::of(&task).with_notes(&task.notes)).unwrap();
    let written: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(written["notes"], json!([]));
}

#[test]
fn test_a_task_listed_writes_no_notes_key_whatever_it_holds() {
    let mut task = task("swift-amber", "To Do");
    task.notes = notes();
    let written: serde_json::Value = serde_json::from_str(&json(&task)).unwrap();
    assert!(written.get("notes").is_none(), "{written}");
}

#[test]
fn test_a_deferred_task_writes_when_it_was_deferred_in_rfc3339_and_any_other_null() {
    let mut task = task("swift-amber", "Deferred");
    task.trigger = "later".to_string();
    task.deferred_since = Some(Timestamp {
        seconds: 1_781_058_930,
        nanos: 500_000_000,
    });
    let written: serde_json::Value = serde_json::from_str(&json(&task)).unwrap();
    assert_eq!(written["deferred_since"], "2026-06-10T02:35:30.5Z");
    task.deferred_since = None;
    let written: serde_json::Value = serde_json::from_str(&json(&task)).unwrap();
    assert!(written["deferred_since"].is_null());
}

#[test]
fn test_a_derived_priority_is_written_as_go_writes_a_number() {
    let task = task("swift-amber", "To Do");
    let priority = |p: f64| {
        let mut out = Vec::new();
        write_json(&mut out, &TaskJson::of(&task).with_priority(Some(p))).unwrap();
        let text = String::from_utf8(out).unwrap();
        let line = text
            .lines()
            .find(|l| l.contains("derived_priority"))
            .unwrap();
        line.trim().to_string()
    };
    assert_eq!(priority(5.0), r#""derived_priority": 5"#);
    assert_eq!(priority(0.0), r#""derived_priority": 0"#);
    assert_eq!(
        priority(5.0 * 2.0 / 3.0),
        r#""derived_priority": 3.3333333333333335"#
    );
    assert_eq!(priority(1.25), r#""derived_priority": 1.25"#);
}

#[test]
fn test_no_tags_is_an_empty_array_never_null() {
    let text = json(&task("swift-amber", "Done"));
    assert!(text.contains("\"tags\": []"), "{text}");
    assert!(text.contains("\"checked\": true"), "{text}");
}

fn tag(key: &str) -> tasks_application::Tag {
    tasks_application::Tag {
        namespace: None,
        key: key.to_string(),
        value: None,
    }
}

fn spelled_tag(s: &str) -> tasks_application::Tag {
    tasks_application::parse_tag(s).unwrap().unwrap()
}

#[test]
fn test_each_tag_is_spelled_canonically() {
    let tags: Vec<_> = ["triage:cwe=79", "a:b", "x=\"y z\""]
        .iter()
        .map(|t| spelled_tag(t))
        .collect();
    assert_eq!(spelled(&tags), ["triage:cwe=79", "a:b", "x=\"y z\""]);
}

fn project() -> Project {
    Project {
        id: "jolly-mute-magma".to_string(),
        root: Some("/work/tree".to_string()),
        store: PathBuf::from("/s/state.db"),
    }
}

fn value(shape: &impl serde::Serialize) -> serde_json::Value {
    serde_json::to_value(shape).unwrap()
}

#[test]
fn test_a_project_is_labelled_by_its_root_then_its_id() {
    assert_eq!(project_label(&project()), "/work/tree (jolly-mute-magma)");
}

#[test]
fn test_a_project_with_no_known_directory_is_labelled_by_its_id() {
    let mut project = project();
    project.root = None;
    assert_eq!(project_label(&project), "jolly-mute-magma");
}

// The JSON names a project with no root by an empty `project_dir`, as it
// always has, never null: a program reading it keeps its shape.
#[test]
fn test_a_project_with_no_known_directory_has_an_empty_dir() {
    assert_eq!(project_dir(&project()), "/work/tree");
    let mut rootless = project();
    rootless.root = None;
    assert_eq!(project_dir(&rootless), "");
    let row = value(&RowJson::of(json!({}), &rootless));
    assert_eq!(row["project_dir"], json!(""));
}

#[test]
fn test_a_headline_is_cut_at_80_characters() {
    let exactly = "x".repeat(80);
    assert_eq!(headline(&format!("{exactly}\nmore")), exactly);
    assert_eq!(headline(&"x".repeat(81)), format!("{exactly}\u{2026}"));
}

#[test]
fn test_a_compact_task_is_its_headline_with_its_project() {
    let mut task = task("swift-amber", "Done");
    task.text = "First line\nthe rest".to_string();
    task.tags = vec![spelled_tag("x=\"y z\"")];
    let project = project();
    assert_eq!(
        value(&RowJson::of(CompactJson::of(&task), &project)),
        json!({
            "harp_id": "swift-amber",
            "status": "Done",
            "checked": true,
            "tags": ["x=\"y z\""],
            "headline": "First line",
            "project_id": "jolly-mute-magma",
            "project_dir": "/work/tree",
        })
    );
}

#[test]
fn test_a_summary_is_its_counts_and_each_task_in_progress_by_its_project() {
    let summary = Summary {
        reach: Reach::Project(project()),
        counts: [("In Progress".to_string(), 1), ("To Do".to_string(), 2)].into(),
        in_progress: vec![Row {
            project: project(),
            task: task("swift-amber", "In Progress"),
        }],
    };
    assert_eq!(
        value(&SummaryJson::of(&summary)),
        json!({
            "counts": {"In Progress": 1, "To Do": 2},
            "in_progress": [{"harp_id": "swift-amber", "project": "/work/tree (jolly-mute-magma)"}],
        })
    );
}

#[test]
fn test_a_tag_in_use_is_spelled_canonically_with_its_counts() {
    let count = TagCount {
        tag: spelled_tag("triage:kind=defect"),
        active: 1,
        total: 3,
    };
    assert_eq!(
        value(&TagCountJson::of(&count)),
        json!({"tag": "triage:kind=defect", "active": 1, "total": 3})
    );
}

// What a store permits, as a program reads it, in the shape the old
// tag_permits had: each namespace in order, open with no keys (a pattern
// `ns:*`) or closed to its sorted keys (`ns:key`); the flat tags (and any
// other pattern, as declared); the rules' targets. Every store is an
// allowlist (F6), so there is no flag saying whether it declares any: one
// permitting nothing lists none, its targets still listed.
#[test]
fn test_the_permits_are_each_namespace_open_or_closed_the_flat_tags_and_the_targets() {
    let declared = PermitList {
        patterns: [
            "area:cli",
            "area:mcp",
            "blocked",
            "relates:*",
            "urgent",
            "*:secret",
        ]
        .map(String::from)
        .into(),
        schema_targets: vec!["triage:kind".to_string()],
    };
    assert_eq!(
        serde_json::to_value(PermitsJson::of(&declared)).unwrap(),
        json!({
            "namespaces": [
                {"namespace": "area", "open": false, "keys": ["cli", "mcp"]},
                {"namespace": "relates", "open": true, "keys": []},
            ],
            "tags": ["blocked", "urgent", "*:secret"],
            "schema_targets": ["triage:kind"],
            "derived_namespaces": ["taskloom"],
        })
    );
    let nothing = PermitList {
        patterns: vec![],
        schema_targets: vec!["triage:kind".to_string()],
    };
    assert_eq!(
        serde_json::to_value(PermitsJson::of(&nothing)).unwrap(),
        json!({
            "namespaces": [],
            "tags": [],
            "schema_targets": ["triage:kind"],
            "derived_namespaces": ["taskloom"],
        })
    );
}

// The tag schema's document: one entry a target, by target, named, each
// carrying the facets the store's summary gives it; several ranges on one
// target show their intersection, and an open side is left out.
#[test]
fn test_the_schema_is_one_named_entry_per_target_with_its_facets() {
    let schema = SchemaSummary {
        targets: vec![
            TargetSummary {
                target: "a:x".to_string(),
                ranges: vec!["0.5..2".to_string()],
                kind: "semver".to_string(),
                priority_fn: "1".to_string(),
                ..TargetSummary::default()
            },
            TargetSummary {
                target: "b:y".to_string(),
                scalar: true,
                members: vec!["p".to_string(), "q".to_string()],
                ranges: vec!["1..9".to_string(), "3..".to_string()],
                decay_fn: "2".to_string(),
                ..TargetSummary::default()
            },
        ],
    };
    assert_eq!(
        SchemaJson::of(&schema).targets,
        [
            TargetJson {
                target: "a:x".to_string(),
                range: Some(RangeJson {
                    min: Some(0.5),
                    max: Some(2.0)
                }),
                kind: "semver".to_string(),
                priority_fn: "1".to_string(),
                ..TargetJson::default()
            },
            TargetJson {
                target: "b:y".to_string(),
                scalar: true,
                members: vec!["p".to_string(), "q".to_string()],
                range: Some(RangeJson {
                    min: Some(3.0),
                    max: Some(9.0)
                }),
                decay_fn: "2".to_string(),
                ..TargetJson::default()
            },
        ]
    );
    let open = SchemaSummary {
        targets: vec![TargetSummary {
            target: "c:z".to_string(),
            ranges: vec!["5..".to_string()],
            ..TargetSummary::default()
        }],
    };
    assert_eq!(
        serde_json::to_value(SchemaJson::of(&open)).unwrap(),
        json!({"targets": [{"target": "c:z", "range": {"min": 5}}]})
    );
}
