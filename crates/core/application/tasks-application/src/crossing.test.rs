//! The crossing over fake ports: a project's store an older build wrote
//! is imported beside itself, folded as this build folds it, compared with
//! the older build's digest, and swapped in only when every stream agrees;
//! anything else is left as it was.

use std::path::PathBuf;

use angzarr_embedded::v1::Cover;
use coded_diagnostic::{Diagnostic, Report};
use ports::{Compared, Standing};

use crate::fakes::{project, ready, FakeClock, FakeDelay, FakeIdentity, FakeNames, FakeStores};
use crate::{AppError, Crossing, CrossingService, NewTask, Service, TaskService};

type Fake = Service<FakeIdentity, FakeStores, FakeNames, FakeClock, FakeDelay>;

const DESCRIPTORS: &[&[u8]] = &[b"set"];

fn service() -> Fake {
    Service::new(
        FakeIdentity::bound(),
        FakeStores::permitting_every_tag(),
        FakeNames::of(&["dire-shore", "calm-reef"]),
        FakeClock::default(),
        FakeDelay::default(),
    )
}

/// The project's store, and each file the crossing names beside it.
fn beside(name: &str) -> PathBuf {
    project().store.with_file_name(name)
}

/// A service whose store an older build wrote, its files beside it, and
/// whose compare answers `verdict`.
fn older(verdict: Compared) -> Fake {
    let mut service = service();
    ready(service.add(NewTask {
        text: "carried".to_string(),
        ..NewTask::default()
    }))
    .unwrap();
    service.stores.crossing.standing = Some(Ok(Standing::Older {
        export: beside("state.db.export.jsonl"),
        digest: beside("state.db.digest.jsonl"),
    }));
    service.stores.crossing.verdict = verdict;
    service.stores.crossing.calls.clear();
    service
}

fn cover(aggregate: &str) -> Cover {
    Cover {
        aggregate: aggregate.to_string(),
        ..Cover::default()
    }
}

fn calls(service: &Fake) -> Vec<String> {
    service.stores.crossing.calls.clone()
}

#[test]
fn test_a_project_with_no_database_has_nothing_to_cross() {
    let mut service = service();
    service.stores.crossing.standing = Some(Ok(Standing::Absent));
    assert_eq!(
        ready(service.cross(project(), DESCRIPTORS)),
        Ok(Crossing::Absent)
    );
    assert_eq!(
        calls(&service).len(),
        1,
        "only the standing: {:?}",
        calls(&service)
    );
}

#[test]
fn test_a_store_of_this_format_is_current_and_left_as_it_is() {
    let mut service = service();
    assert_eq!(
        ready(service.cross(project(), DESCRIPTORS)),
        Ok(Crossing::Current)
    );
    assert_eq!(calls(&service).len(), 1, "only the standing");
}

#[test]
fn test_a_store_whose_export_is_not_beside_it_fails_with_the_stores_refusal() {
    let mut service = service();
    let refusal = Report::new("task-store-sqlite-needs-export").arg("path", "/p/state.db");
    service.stores.crossing.standing = Some(Err(refusal.clone()));
    let failed = ready(service.cross(project(), DESCRIPTORS)).unwrap_err();
    assert_eq!(failed, AppError::Crossing(refusal));
    assert_eq!(failed.code(), "task-store-sqlite-needs-export");
}

#[test]
fn test_a_store_whose_digests_agree_is_imported_folded_compared_and_swapped_in() {
    // The verdict names one stream: the count is of the streams folded.
    let mut service = older(Compared {
        equal: vec![cover("tasks")],
        ..Compared::default()
    });
    let crossed = beside("state.db.crossing");
    let done = ready(service.cross(project(), DESCRIPTORS)).expect("crossed");
    assert_eq!(
        done,
        Crossing::Crossed {
            backup: beside("state.db.pre-crossing"),
            records: 7,
            streams: 2,
        }
    );
    assert_eq!(
        calls(&service),
        [
            format!("standing {}", project().store.display()),
            format!(
                "import {} {} 1",
                beside("state.db.export.jsonl").display(),
                crossed.display()
            ),
            format!("compare {} 1", beside("state.db.digest.jsonl").display()),
            format!("swap {} {}", project().store.display(), crossed.display()),
        ]
    );
    let folded: Vec<String> = service
        .stores
        .crossing
        .folded
        .iter()
        .map(|f| f.cover.aggregate.clone())
        .collect();
    assert_eq!(
        folded,
        ["tasks", "schema"],
        "the crossed store's streams, as the digest folds them"
    );
}

#[test]
fn test_a_store_whose_digests_differ_is_left_and_its_fresh_store_discarded() {
    let mut service = older(Compared {
        equal: vec![cover("schema")],
        differ: vec![cover("tasks")],
        ..Compared::default()
    });
    let failed = ready(service.cross(project(), DESCRIPTORS)).unwrap_err();
    assert_eq!(
        failed,
        AppError::DigestsDiffer {
            store: project().store.display().to_string(),
            differ: 1,
            not_compared: 0,
        }
    );
    assert_eq!(
        exit_code::ExitClass::exit(&failed),
        exit_code::Exit::REFUSED
    );
    let last = calls(&service).pop().unwrap();
    assert_eq!(
        last,
        format!("discard {}", beside("state.db.crossing").display()),
        "discarded, never swapped"
    );
}

#[test]
fn test_streams_that_could_not_be_compared_are_never_counted_as_agreeing() {
    let mut service = older(Compared {
        not_compared: vec![cover("tasks"), cover("schema")],
        ..Compared::default()
    });
    let failed = ready(service.cross(project(), DESCRIPTORS)).unwrap_err();
    assert!(
        matches!(
            failed,
            AppError::DigestsDiffer {
                differ: 0,
                not_compared: 2,
                ..
            }
        ),
        "{failed:?}"
    );
    assert!(!calls(&service).iter().any(|c| c.starts_with("swap ")));
}

#[test]
fn test_a_compare_that_fails_discards_the_fresh_store_and_says_why() {
    let mut service = older(Compared::default());
    let broken = Report::new("angzarr-store-transfer-unparsable");
    service.stores.crossing.compare_fails = Some(broken.clone());
    let failed = ready(service.cross(project(), DESCRIPTORS)).unwrap_err();
    assert_eq!(failed, AppError::Crossing(broken));
    assert_eq!(exit_code::ExitClass::exit(&failed), exit_code::Exit::FAILED);
    assert!(calls(&service).last().unwrap().starts_with("discard "));
}
