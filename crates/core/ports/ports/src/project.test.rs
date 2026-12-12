//! The survey's lookups and the sources' names.

use std::path::PathBuf;

use super::{Compared, IdSource, Registered, Survey};
use angzarr_ports::angzarr_proto::v1::Cover;

fn entry(id: &str, path: &str) -> Registered {
    Registered {
        id: id.to_string(),
        path: path.to_string(),
        canonical: path.to_string(),
        exists: true,
    }
}

fn survey() -> Survey {
    Survey {
        work_root: "/w".to_string(),
        root: "/w".to_string(),
        resolved: None,
        marker: None,
        legacy_marker: None,
        registry: vec![entry("a", "/w"), entry("b", "/x"), entry("a", "/y")],
        databases: Vec::new(),
        projects: PathBuf::from("/h/.ctxloom/projects"),
    }
}

#[test]
fn test_a_projects_store_is_its_state_db() {
    assert_eq!(
        survey().store("a"),
        PathBuf::from("/h/.ctxloom/projects/a/state.db")
    );
}

#[test]
fn test_entries_are_found_by_path_and_by_id() {
    let survey = survey();
    let at: Vec<&str> = survey.entries_at("/w").map(|e| e.id.as_str()).collect();
    assert_eq!(at, ["a"]);
    let of: Vec<&str> = survey.entries_of("a").map(|e| e.path.as_str()).collect();
    assert_eq!(of, ["/w", "/y"]);
}

#[test]
fn test_each_source_has_a_stable_name() {
    let names: Vec<&str> = [
        IdSource::Flag,
        IdSource::Environment,
        IdSource::Marker,
        IdSource::LegacyMarker,
        IdSource::Registry,
    ]
    .iter()
    .map(|s| s.as_str())
    .collect();
    assert_eq!(
        names,
        ["flag", "environment", "marker", "legacy-marker", "registry"]
    );
}

#[test]
fn test_every_registered_project_is_named_once_in_the_registrys_order() {
    assert_eq!(survey().registered(), ["a", "b"]);
}

#[test]
fn test_a_registry_with_no_entry_names_no_project() {
    let survey = Survey {
        registry: Vec::new(),
        ..survey()
    };
    assert!(survey.registered().is_empty());
}

fn cover(aggregate: &str) -> Cover {
    Cover {
        aggregate: aggregate.to_string(),
        ..Cover::default()
    }
}

#[test]
fn test_digests_agree_only_when_every_stream_compared_equal() {
    let equal = Compared {
        equal: vec![cover("tasks")],
        ..Compared::default()
    };
    assert!(equal.all_equal());
    let uncompared = Compared {
        not_compared: vec![cover("tasks")],
        ..equal.clone()
    };
    assert!(
        !uncompared.all_equal(),
        "a stream not compared is not equal"
    );
    let differing = Compared {
        differ: vec![cover("schema")],
        ..equal
    };
    assert!(!differing.all_equal());
}
