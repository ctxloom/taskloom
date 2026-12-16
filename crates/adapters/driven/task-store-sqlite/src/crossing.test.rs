//! A store an older build wrote, and its crossing. angzarr's store format
//! changed under this build (spec 2715504: a stored page's `sequence` is a
//! `Sequence` message; migrations 0008 and 0010 were rewritten), so no
//! store an older build wrote can be opened: its ledger lacks this format's
//! first migration (0011, `import`). Every open, the check and the export
//! refuse it before anything is opened, naming the older build's export
//! and fold digest to write beside it, or, once both are there, the
//! import, and it stays as it was. The crossing (`StoreCrossing`) lands
//! the export in a fresh store beside it, compares the older build's
//! digest with this build's fold, and swaps the fresh store in.

use std::path::{Path, PathBuf};

use angzarr_ports::angzarr_proto::v1::Cover;
use angzarr_ports::{ListStreams, StoreError};
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use coded_diagnostic::{code, Diagnostic};
use ports::{FoldedStream, Project, Standing, StoreCheck, StoreCrossing, StoreExport, TaskStores};

use super::{block_on, keyed, project, store_in, text, tree, written, Home, PRE_EMBEDDED};
use crate::SqliteStore;

/// The key a store an older build wrote is refused with while its export
/// and digest are not both beside it.
const NEEDS_EXPORT: &str = code!("needs-export");

/// The key it is refused with once they are: the import is what is left.
const NEEDS_IMPORT: &str = code!("needs-import");

/// The key a swap is refused with when the backup is already there.
const BACKUP_EXISTS: &str = code!("backup-exists");

/// A store taskloom d762d42 wrote (angzarr 82f01b8, ledger 1 to 10): four
/// tasks added, one edited and moved to In Progress, one done, one
/// deferred and its trigger cleared, a tag added and removed, a note added,
/// edited and removed, and the schema's permits declared twice; copied
/// whole with `VACUUM INTO` after the build closed it.
pub(super) const OLD_82F01B8: &[u8] = include_bytes!("../testdata/82f01b8.db");

/// The same build's `taskloom manage store export` of it: an envelope a
/// record.
pub(super) const OLD_82F01B8_EXPORT: &[u8] = include_bytes!("../testdata/82f01b8.export.jsonl");

/// `taskloom manage store fold-digest` of it, by a taskloom whose aggregates
/// snapshot (an envelope a stream, each with its state): the store's own
/// bytes are d762d42's, which wrote no snapshot, and the digest folds its
/// events as any build loads them.
pub(super) const OLD_82F01B8_DIGEST: &[u8] = include_bytes!("../testdata/82f01b8.digest.jsonl");

/// A store an older generation wrote: the e996ea4 build of taskloom, on
/// angzarr-store-sqlite 07154a2 (migrations 0001 to 0004), two tasks in
/// angzarr's legacy wire (`io.angzarr.v0`). Older still, so refused alike.
const OLD_BEFORE_0005: &[u8] = include_bytes!("../testdata/before-0005.db");

/// The export and digest an older build writes beside its store, by name.
const EXPORT: &str = "state.db.export.jsonl";
const DIGEST: &str = "state.db.digest.jsonl";

/// The store `bytes` at a project's path, with `beside` (a file name and
/// its bytes) beside it.
fn placed(home: &Home, bytes: &[u8], beside: &[(&str, &[u8])]) -> (PathBuf, Project) {
    let path = store_in(home.path(), "jolly-mute-magma");
    home.mkdir(path.parent().unwrap());
    home.write(&path, bytes);
    for (name, bytes) in beside {
        home.write(&path.with_file_name(name), bytes);
    }
    (path.clone(), project("jolly-mute-magma", path))
}

/// The args of `refusal`'s cause keyed `code`, sorted.
fn sorted(refusal: Result<(), StoreError>, code: &str) -> Vec<(&'static str, String)> {
    let refusal = refusal.expect_err("refused, never opened");
    let mut args = keyed(&refusal, code).unwrap_or_else(|| panic!("keyed {code}: {refusal}"));
    args.sort();
    args
}

/// Every open of the store of `project` refused keyed `code` with `want`
/// (to write, to read, to watch), and the check and the export refused
/// keyed `code`; nothing held, and its directory as it was.
fn refused_everywhere(home: &Home, project: &Project, code: &str, want: &[(&str, String)]) {
    use ports::WatchedStores;
    let dir = project.store.parent().unwrap();
    let before = tree(home, dir);
    let mut stores = home.stores();
    let written = block_on(stores.open(project)).map(drop);
    assert_eq!(sorted(written, code), want, "to write");
    let read = block_on(stores.open_existing(project)).map(drop);
    assert_eq!(sorted(read, code), want, "to read");
    let token = block_on(stores.change_token(project)).map(drop);
    assert_eq!(sorted(token, code), want, "to watch");
    assert!(stores.held.is_none(), "nothing held");
    let checked = home.stores().check(&project.store);
    assert_eq!(checked.map_err(|r| r.code().to_string()), Err(code.into()));
    let mut out = Vec::new();
    let exported = home.stores().export(&project.store, &[], &mut out);
    assert_eq!(exported.map_err(|r| r.code().to_string()), Err(code.into()));
    assert!(out.is_empty(), "nothing exported");
    assert_eq!(
        tree(home, dir),
        before,
        "not a byte, entry or mtime: no lock, log or backup made"
    );
}

/// What a store an older build wrote is refused with until both files are
/// beside it: its path, and where to write each.
fn needs_export(path: &Path) -> Vec<(&'static str, String)> {
    let beside = |name| path.with_file_name(name).display().to_string();
    vec![
        ("digest", beside(DIGEST)),
        ("export", beside(EXPORT)),
        ("path", path.display().to_string()),
    ]
}

#[test]
fn test_a_store_82f01b8_wrote_with_nothing_beside_it_is_refused_naming_its_export_and_digest() {
    let home = Home::new();
    let (path, project) = placed(&home, OLD_82F01B8, &[]);
    refused_everywhere(&home, &project, NEEDS_EXPORT, &needs_export(&path));
}

#[test]
fn test_a_store_of_the_legacy_wire_is_refused_alike_as_one_an_older_build_wrote() {
    let home = Home::new();
    let (path, project) = placed(&home, OLD_BEFORE_0005, &[]);
    refused_everywhere(&home, &project, NEEDS_EXPORT, &needs_export(&path));
}

#[test]
fn test_a_store_with_its_export_but_no_digest_beside_it_still_needs_both() {
    let home = Home::new();
    let (path, project) = placed(&home, OLD_82F01B8, &[(EXPORT, OLD_82F01B8_EXPORT)]);
    refused_everywhere(&home, &project, NEEDS_EXPORT, &needs_export(&path));
}

#[test]
fn test_a_store_with_its_export_and_digest_beside_it_is_refused_naming_the_import() {
    let home = Home::new();
    let (path, project) = placed(
        &home,
        OLD_82F01B8,
        &[(EXPORT, OLD_82F01B8_EXPORT), (DIGEST, OLD_82F01B8_DIGEST)],
    );
    let want = vec![("path", path.display().to_string())];
    refused_everywhere(&home, &project, NEEDS_IMPORT, &want);
}

#[test]
fn test_a_store_from_before_angzarr_embedded_is_still_refused_naming_its_backup() {
    let home = Home::new();
    let (_, project) = placed(&home, PRE_EMBEDDED, &[(EXPORT, b"")]);
    let refusal = block_on(home.stores().open(&project)).map(drop);
    assert!(
        keyed(&refusal.unwrap_err(), code!("predates-embedded")).is_some(),
        "the older refusal, whatever is beside it"
    );
}

// ------------------------------------------------------------ standing

#[test]
fn test_no_database_stands_absent_and_nothing_is_made() {
    let home = Home::new();
    let path = store_in(home.path(), "jolly-mute-magma");
    assert_eq!(
        block_on(home.stores().standing(&path)),
        Ok(Standing::Absent)
    );
    assert!(!home.exists(path.parent().unwrap()));
}

#[test]
fn test_a_store_this_build_wrote_stands_current() {
    let home = Home::new();
    let path = store_in(home.path(), "jolly-mute-magma");
    written(&home, &path);
    assert_eq!(
        block_on(home.stores().standing(&path)),
        Ok(Standing::Current)
    );
}

#[test]
fn test_an_older_builds_store_with_both_files_beside_it_stands_older_naming_them() {
    let home = Home::new();
    let (path, _) = placed(
        &home,
        OLD_82F01B8,
        &[(EXPORT, OLD_82F01B8_EXPORT), (DIGEST, OLD_82F01B8_DIGEST)],
    );
    let before = tree(&home, path.parent().unwrap());
    assert_eq!(
        block_on(home.stores().standing(&path)),
        Ok(Standing::Older {
            export: path.with_file_name(EXPORT),
            digest: path.with_file_name(DIGEST),
        })
    );
    assert_eq!(
        tree(&home, path.parent().unwrap()),
        before,
        "read, not opened"
    );
}

#[test]
fn test_an_older_builds_store_without_its_files_is_refused_naming_them() {
    let home = Home::new();
    let (path, _) = placed(&home, OLD_82F01B8, &[]);
    let refused = block_on(home.stores().standing(&path)).expect_err("refused");
    assert_eq!(refused.code(), NEEDS_EXPORT);
}

// ------------------------------------------------------------ importing

/// The crossing's fresh store beside the store at `path`.
fn crossed(path: &Path) -> PathBuf {
    path.with_file_name("state.db.crossing")
}

/// The covers of every stream of the store at `real`, in its order.
fn covers(real: &Path) -> Vec<Cover> {
    block_on(async {
        let store = SqliteStore::over(
            angzarr_embedded::angzarr_store_sqlite::connect::to_read(
                real,
                &angzarr_embedded::angzarr_store_sqlite::connect::Settings::default(),
            )
            .await
            .unwrap()
            .expect("a store there"),
        );
        let listed = store.list_streams(None).await.unwrap();
        store.close().await.unwrap();
        listed.into_iter().map(|(cover, _head)| cover).collect()
    })
}

#[test]
fn test_an_import_lands_the_older_builds_export_in_a_fresh_store_of_this_format() {
    let home = Home::new();
    let (path, _) = placed(&home, OLD_82F01B8, &[(EXPORT, OLD_82F01B8_EXPORT)]);
    let into = crossed(&path);
    let imported = block_on(home.stores().import(
        &path.with_file_name(EXPORT),
        &into,
        &[tasks_proto::FILE_DESCRIPTOR_SET],
    ))
    .expect("imported");
    assert_eq!(imported.from, 1, "the export's version: d762d42's");
    assert_eq!(imported.records, 15, "every record between header and end");
    assert_eq!(
        block_on(home.stores().standing(&into)),
        Ok(Standing::Current),
        "a store of this format"
    );
    let covers = covers(&home.real(&into));
    let aggregates: Vec<&str> = covers.iter().map(|c| c.aggregate.as_str()).collect();
    assert_eq!(aggregates, ["schema", "tasks", "tasks", "tasks", "tasks"]);
    assert_eq!(home.read(&path), OLD_82F01B8, "the old store untouched");
}

#[test]
fn test_an_import_replaces_what_an_earlier_crossing_left_and_lands_once() {
    let home = Home::new();
    let (path, _) = placed(&home, OLD_82F01B8, &[(EXPORT, OLD_82F01B8_EXPORT)]);
    let into = crossed(&path);
    home.write(&into, b"left by a crossing that stopped");
    let export = path.with_file_name(EXPORT);
    let descriptors: &[&[u8]] = &[tasks_proto::FILE_DESCRIPTOR_SET];
    for _ in 0..2 {
        block_on(home.stores().import(&export, &into, descriptors)).expect("imported");
    }
    assert_eq!(covers(&home.real(&into)).len(), 5, "each stream once");
}

#[test]
fn test_an_export_that_is_not_an_older_builds_envelopes_is_refused_and_lands_nothing() {
    let home = Home::new();
    let raw = br#"{"header":{"format":"angzarr-store-jsonl"}}"#;
    let (path, _) = placed(&home, OLD_82F01B8, &[(EXPORT, raw)]);
    let into = crossed(&path);
    let refused = block_on(
        home.stores()
            .import(&path.with_file_name(EXPORT), &into, &[]),
    )
    .expect_err("refused");
    assert_eq!(refused.code(), code!("not-an-export"));
    assert_eq!(
        refused
            .args()
            .iter()
            .find(|(name, _)| *name == "line")
            .map(|(_, arg)| text(arg)),
        Some("1".to_string())
    );
    assert!(!home.exists(&into), "nothing landed");
}

#[test]
fn test_an_import_refused_by_the_transfer_lands_nothing() {
    let home = Home::new();
    let (path, _) = placed(&home, OLD_82F01B8, &[(EXPORT, OLD_82F01B8_EXPORT)]);
    let into = crossed(&path);
    // No descriptors: the tasks' payloads cannot be named.
    let refused = block_on(
        home.stores()
            .import(&path.with_file_name(EXPORT), &into, &[]),
    )
    .expect_err("refused");
    assert!(
        refused.code().starts_with("angzarr-store-transfer-"),
        "the transfer's refusal: {}",
        refused.code()
    );
    assert!(!home.exists(&into), "nothing landed");
}

// ------------------------------------------------------------ comparing

/// The older build's digest's streams as this build folds them: each
/// cover and head, no state, as d762d42's aggregates fold.
fn folded_alike() -> Vec<FoldedStream> {
    OLD_82F01B8_DIGEST
        .split(|b| *b == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| {
            let line: serde_json::Value = serde_json::from_slice(line).unwrap();
            let value = &line["value"];
            let root = value["cover"]["root"]["value"].as_str().unwrap();
            FoldedStream {
                cover: Cover {
                    aggregate: value["cover"]["domain"].as_str().unwrap().to_string(),
                    root: Some(angzarr_ports::angzarr_proto::v1::Uuid {
                        value: STANDARD.decode(root).unwrap().into(),
                    }),
                    edition: None,
                },
                head: value["head"].as_str().unwrap().parse().unwrap(),
                state: None,
            }
        })
        .collect()
}

/// The older build's digest beside a store, compared with `folded`.
fn compared(folded: &[FoldedStream]) -> ports::Compared {
    let home = Home::new();
    let (path, _) = placed(&home, OLD_82F01B8, &[(DIGEST, OLD_82F01B8_DIGEST)]);
    block_on(home.stores().compare(
        &path.with_file_name(DIGEST),
        1,
        folded,
        &[tasks_proto::FILE_DESCRIPTOR_SET],
    ))
    .expect("compared")
}

#[test]
fn test_streams_at_the_same_heads_with_no_state_on_either_side_are_not_compared() {
    let verdict = compared(&folded_alike());
    assert_eq!(verdict.not_compared.len(), 5, "{verdict:?}");
    assert!(verdict.differ.is_empty() && verdict.equal.is_empty());
    assert!(!verdict.all_equal(), "never counted as equal");
}

#[test]
fn test_a_stream_at_another_head_or_missing_differs() {
    let mut folded = folded_alike();
    folded[1].head += 1;
    folded.pop();
    let verdict = compared(&folded);
    assert_eq!(verdict.differ.len(), 2, "{verdict:?}");
}

// ------------------------------------------------------------ swapping

#[test]
fn test_a_swap_moves_the_old_store_aside_whole_and_the_crossed_one_into_its_place() {
    let home = Home::new();
    let (path, _) = placed(&home, OLD_82F01B8, &[("state.db-wal", b"log")]);
    let into = crossed(&path);
    written(&home, &into);
    let fresh = home.read(&into);
    let backup = block_on(home.stores().swap(&path, &into)).expect("swapped");
    assert_eq!(backup, path.with_file_name("state.db.pre-crossing"));
    assert_eq!(home.read(&backup), OLD_82F01B8, "the old store, whole");
    assert_eq!(
        home.read(&path.with_file_name("state.db.pre-crossing-wal")),
        b"log",
        "its log beside it"
    );
    assert_eq!(home.read(&path), fresh, "the crossed store in its place");
    assert!(!home.exists(&into));
    assert!(!home.exists(&path.with_file_name("state.db-wal")));
}

#[test]
fn test_a_swap_never_overwrites_a_backup_already_there() {
    let home = Home::new();
    let (path, _) = placed(&home, OLD_82F01B8, &[("state.db.pre-crossing", b"kept")]);
    let into = crossed(&path);
    written(&home, &into);
    let refused = block_on(home.stores().swap(&path, &into)).expect_err("refused");
    assert_eq!(refused.code(), BACKUP_EXISTS);
    assert_eq!(home.read(&path), OLD_82F01B8, "nothing moved");
    assert_eq!(
        home.read(&path.with_file_name("state.db.pre-crossing")),
        b"kept"
    );
}

#[test]
fn test_a_discard_removes_the_crossed_store_and_what_is_beside_it() {
    let home = Home::new();
    let path = store_in(home.path(), "jolly-mute-magma");
    let into = crossed(&path);
    written(&home, &into);
    home.write(&into.with_file_name("state.db.crossing-wal"), b"log");
    block_on(home.stores().discard(&into)).expect("discarded");
    assert!(!home.exists(&into));
    assert!(!home.exists(&into.with_file_name("state.db.crossing-wal")));
    assert_eq!(
        block_on(home.stores().discard(&into)),
        Ok(()),
        "nothing is nothing"
    );
}
