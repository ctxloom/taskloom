//! Acceptance: `taskloom manage store export` and `fold-digest`, the real
//! binary in a temporary home (store-export-import.plan.md, D7 (a)): the
//! project's database written whole as JSONL and left as it was, and its
//! streams' digest, one line each, the same every time. And
//! `manage store import`: a store taskloom d762d42 wrote (angzarr 82f01b8)
//! carried across from that build's export and digest.

use std::path::PathBuf;

use serde_json::Value;

use super::{
    disk, project_with_store, Env, OLD_369F1BD, OLD_369F1BD_DIGEST, OLD_369F1BD_EXPORT,
    OLD_369F1BD_LIST, OLD_82F01B8, OLD_82F01B8_DIGEST, OLD_82F01B8_EXPORT, OLD_82F01B8_LIST,
};

/// A project of two tasks, added through the binary: its database.
fn seeded(env: &Env) -> PathBuf {
    env.seed("first");
    env.seed("second");
    let stores = env.stores();
    assert_eq!(stores.len(), 1, "one project");
    stores[0].clone()
}

/// The type of each line of `store export`, and of `fold-digest`.
const STORE_RECORD: &str = "taskloom.cli.v1.StoreRecord";
const FOLD_DIGEST: &str = "taskloom.cli.v1.FoldDigest";

/// The envelopes of a stream, one a line: each a whole document of the
/// family's envelope, typed `type_`, with no error and no stray note; the
/// records they carry are their `value`s, which every reader takes (the
/// stream is never read raw).
fn lines_of(text: &str, type_: &str) -> Vec<Value> {
    assert!(!text.is_empty(), "a stream with no line");
    text.lines()
        .map(|line| {
            let envelope: Value =
                serde_json::from_str(line).unwrap_or_else(|e| panic!("{e}: {line}"));
            assert_eq!(envelope["tidemark"], 1, "{line}");
            assert_eq!(envelope["source"], "taskloom", "{line}");
            assert_eq!(envelope["type"], type_, "{line}");
            assert_eq!(envelope["error"], Value::Null, "{line}");
            assert_eq!(envelope["notes"], serde_json::json!([]), "{line}");
            assert!(!envelope["value"].is_null(), "{line}");
            envelope["value"].clone()
        })
        .collect()
}

fn lines(text: &str) -> Vec<Value> {
    lines_of(text, STORE_RECORD)
}

/// A digest's streams: its first line is its header (what it is and its
/// version), each line after it a stream.
fn digest_lines(text: &str) -> Vec<Value> {
    let mut lines = lines_of(text, FOLD_DIGEST);
    let header = lines.remove(0);
    assert_eq!(
        header["header"]["format"],
        angzarr_store_transfer::DIGEST_FORMAT,
        "{header}"
    );
    assert_eq!(
        header["header"]["schema_version"],
        angzarr_store_transfer::SCHEMA_VERSION,
        "{header}"
    );
    lines
}

#[test]
fn test_store_export_writes_the_projects_database_as_jsonl_and_leaves_it_as_it_was() {
    let env = Env::new("inept-sixth-stick");
    let database = seeded(&env);
    let before = disk::read(&database).unwrap();
    let ran = env.run(&["manage", "store", "export"]);
    assert!(ran.ok, "{}", ran.said());
    let records = lines(&ran.stdout);
    let header = &records[0]["header"];
    assert_eq!(header["format"], "angzarr-store-jsonl");
    assert_eq!(
        header["schema_version"],
        angzarr_store_transfer::SCHEMA_VERSION
    );
    assert_eq!(header["store"], "angzarr-store-sqlite");
    assert_eq!(
        header["ledger"],
        serde_json::json!(
            angzarr_embedded::angzarr_store_sqlite::SqliteStore::build_migrations()
                .iter()
                .map(|m| m.version)
                .collect::<Vec<_>>()
        )
    );
    let pages: Vec<&Value> = records.iter().filter_map(|r| r.get("page")).collect();
    let added: Vec<&Value> = pages
        .iter()
        .map(|p| &p["page"]["event"])
        .filter(|payload| payload["@type"] == "/ctxloom.tasks.v1.TaskAdded")
        .collect();
    let mut texts: Vec<&str> = added.iter().filter_map(|p| p["text"].as_str()).collect();
    texts.sort_unstable();
    assert_eq!(texts, ["first", "second"], "each task's addition, expanded");
    let end = &records.last().unwrap()["end"];
    let between = records.len() - 2;
    assert_eq!(end["records"], between.to_string());
    let streams = end["streams"].as_array().unwrap().len();
    assert!(streams > 0, "the end names the streams it counted");
    assert_eq!(
        disk::read(&database).unwrap(),
        before,
        "the database as it was"
    );
}

/// Under json a refused export is the error envelope, like every verb's
/// failure, and exits 48; under text it is the prose on stderr.
#[test]
fn test_store_export_of_a_project_with_no_database_is_refused() {
    let env = Env::new("inept-sixth-stick");
    let args = ["manage", "store", "export", "--project", "jolly-mute-magma"];
    let ran = env.run(&args);
    assert_eq!(ran.code, 48);
    assert!(!ran.answered());
    let error = ran.error();
    assert_eq!(error["code"], "project-application-no-database");
    assert_eq!(error["ext"]["args"]["id"], "jolly-mute-magma");
    assert_eq!(
        error["message"],
        "project jolly-mute-magma has no database to export"
    );

    let mut text = args.to_vec();
    text.extend(["--format", "text"]);
    let ran = env.run(&text);
    assert_eq!(ran.code, 48);
    assert_eq!(ran.stdout, "");
    assert_eq!(
        ran.said(),
        "taskloom: project jolly-mute-magma has no database to export\n"
    );
}

/// A digest of a project with none is refused the same way: the error
/// envelope under json, prose on stderr under text.
#[test]
fn test_store_fold_digest_of_no_project_is_refused_in_the_format_asked() {
    let env = Env::new("inept-sixth-stick");
    let args = ["manage", "store", "fold-digest"];
    let ran = env.run_outside(&args);
    assert_eq!(ran.code, 48, "{}", ran.said());
    assert!(!ran.answered());
    let error = ran.error();
    assert!(error["code"].is_string(), "{error}");

    let mut text = args.to_vec();
    text.extend(["--format", "text"]);
    let ran = env.run_outside(&text);
    assert_eq!(ran.code, 48);
    assert_eq!(ran.stdout, "");
    assert!(ran.said().starts_with("taskloom: "), "{}", ran.said());
}

#[test]
fn test_store_fold_digest_is_a_line_per_stream_and_the_same_twice() {
    let env = Env::new("inept-sixth-stick");
    seeded(&env);
    let export = env.run(&["manage", "store", "export"]);
    assert!(export.ok, "{}", export.said());
    let exported = lines(&export.stdout);
    let streams: Vec<(Value, Value)> = exported.last().unwrap()["end"]["streams"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["cover"].clone(), s["head"].clone()))
        .collect();
    let ran = env.run(&["manage", "store", "fold-digest"]);
    assert!(ran.ok, "{}", ran.said());
    let digest = digest_lines(&ran.stdout);
    let folded: Vec<(Value, Value)> = digest
        .iter()
        .map(|d| (d["cover"].clone(), d["head"].clone()))
        .collect();
    assert_eq!(
        folded, streams,
        "a line per stream the export holds, at its head, in its order"
    );
    // taskloom's aggregates snapshot their state, so every line holds it.
    assert!(digest.iter().all(|d| d.get("state").is_some()));
    assert_eq!(
        env.run(&["manage", "store", "fold-digest"]).stdout,
        ran.stdout,
        "the same bytes again"
    );
}

/// The file is angzarr-store-transfer's format, by its own schema: every
/// line reads as one of its records (which refuse a key they do not know),
/// the first is the header and the last the end, and the counts agree.
#[test]
fn test_a_store_export_reads_back_through_the_transfers_own_records() {
    use angzarr_store_transfer::record::Record;
    let env = Env::new("inept-sixth-stick");
    seeded(&env);
    let ran = env.run(&["manage", "store", "export"]);
    assert!(ran.ok, "{}", ran.said());
    let records: Vec<Record> = lines(&ran.stdout)
        .into_iter()
        .map(|value| {
            serde_json::from_value(value.clone()).unwrap_or_else(|e| panic!("{e}: {value}"))
        })
        .collect();
    let Some(Record::Header(header)) = records.first() else {
        panic!("a header first: {records:?}");
    };
    assert_eq!(header.format, angzarr_store_transfer::FORMAT);
    assert_eq!(
        header.schema_version,
        angzarr_store_transfer::SCHEMA_VERSION
    );
    let Some(Record::End(end)) = records.last() else {
        panic!("an end last: {records:?}");
    };
    assert_eq!(end.records.0 as usize, records.len() - 2);
    let pages = records
        .iter()
        .filter(|r| matches!(r, Record::Page(_)))
        .count() as u64;
    let counted: u64 = end.streams.iter().map(|s| s.pages.0).sum();
    assert_eq!(
        pages, counted,
        "the pages the end counts are the pages written"
    );
}

/// Every line of the export is an envelope of its own, and its `value` is
/// the record alone: the header first, pages and snapshots between, the end
/// last.
#[test]
fn test_each_line_of_a_store_export_is_an_envelope_whose_value_is_the_record() {
    let env = Env::new("inept-sixth-stick");
    seeded(&env);
    let ran = env.run(&["manage", "store", "export"]);
    assert!(ran.ok, "{}", ran.said());
    let records = lines(&ran.stdout);
    assert!(records.len() > 2, "{records:?}");
    assert!(records[0].get("header").is_some(), "{:?}", records[0]);
    assert!(records.last().unwrap().get("end").is_some());
    for record in &records[1..records.len() - 1] {
        assert!(
            record.get("page").is_some() || record.get("snapshot").is_some(),
            "{record}"
        );
    }
    for record in &records {
        assert_eq!(
            record.as_object().unwrap().len(),
            1,
            "one record a line: {record}"
        );
    }
}

/// Every line of the digest is an envelope of its own, whose value is the
/// stream's cover, head and (when it has one) state, as it was written bare.
#[test]
fn test_each_line_of_a_fold_digest_is_an_envelope_whose_value_is_the_stream() {
    let env = Env::new("inept-sixth-stick");
    seeded(&env);
    let ran = env.run(&["manage", "store", "fold-digest"]);
    assert!(ran.ok, "{}", ran.said());
    let digest = digest_lines(&ran.stdout);
    assert!(!digest.is_empty());
    for stream in &digest {
        assert!(stream.get("cover").is_some(), "{stream}");
        assert!(stream.get("head").is_some(), "{stream}");
    }
}

/// Under `--format text` the export is for a person, never JSONL: a line a
/// record, in words, the header first and the end last, and nothing on
/// stderr (the end line says what the old note did).
#[test]
fn test_store_export_in_text_is_a_human_line_a_record_and_not_json() {
    let env = Env::new("inept-sixth-stick");
    seeded(&env);
    let ran = env.run(&["manage", "store", "export", "--format", "text"]);
    assert!(ran.ok, "{}", ran.said());
    assert_eq!(ran.stderr, "", "no summary on stderr");
    let lines: Vec<&str> = ran.stdout.lines().collect();
    assert!(lines.len() > 2, "{lines:?}");
    for line in &lines {
        assert!(
            serde_json::from_str::<Value>(line).is_err(),
            "a JSON line under text: {line}"
        );
    }
    assert!(
        lines[0].starts_with("header: angzarr-store-jsonl"),
        "{}",
        lines[0]
    );
    let end = lines.last().unwrap();
    assert!(
        end.starts_with("end: ") && end.contains(" records over ") && end.contains(" streams"),
        "{end}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("page: tasks/") && l.contains("TaskAdded")),
        "a page names its stream and its event: {lines:?}"
    );
}

/// Under `--format text` the digest is a human line a stream: its place and
/// its head, not its JSON.
#[test]
fn test_store_fold_digest_in_text_is_a_human_line_a_stream_and_not_json() {
    let env = Env::new("inept-sixth-stick");
    seeded(&env);
    let ran = env.run(&["manage", "store", "fold-digest", "--format", "text"]);
    assert!(ran.ok, "{}", ran.said());
    assert_eq!(ran.stderr, "");
    let lines: Vec<&str> = ran.stdout.lines().collect();
    assert_eq!(
        lines.first().copied(),
        Some(
            format!(
                "header: {} v{}",
                angzarr_store_transfer::DIGEST_FORMAT,
                angzarr_store_transfer::SCHEMA_VERSION
            )
            .as_str()
        ),
        "the header first"
    );
    assert!(lines.len() > 1, "a line a stream after the header");
    for line in &lines[1..] {
        assert!(
            serde_json::from_str::<Value>(line).is_err(),
            "a JSON line under text: {line}"
        );
        assert!(
            line.starts_with("tasks/") || line.starts_with("schema/"),
            "{line}"
        );
        assert!(line.contains(" head "), "{line}");
    }
}

/// The summary the export used to say on stderr is dropped, in json too.
#[test]
fn test_store_export_in_json_says_nothing_on_stderr() {
    let env = Env::new("inept-sixth-stick");
    seeded(&env);
    let ran = env.run(&["manage", "store", "export", "--format", "json"]);
    assert!(ran.ok, "{}", ran.said());
    assert_eq!(ran.stderr, "");
}

// ---------------------------------------------------------------- import

/// A project whose store is the one d762d42 wrote, its export and `digest`
/// beside it: the store.
fn old_store_beside(env: &Env, digest: &[u8]) -> PathBuf {
    let store = project_with_store(env, OLD_82F01B8);
    disk::write(
        store.with_file_name("state.db.export.jsonl"),
        OLD_82F01B8_EXPORT,
    )
    .unwrap();
    disk::write(store.with_file_name("state.db.digest.jsonl"), digest).unwrap();
    store
}

/// The old-shape test of the crossing: a store taskloom d762d42 wrote
/// crosses from that build's export, this build's fold of the import agrees
/// with that build's digest, and the store, swapped in, lists the tasks
/// that build listed, the old store kept whole beside it.
#[test]
fn test_store_import_crosses_a_store_82f01b8_wrote_and_lists_its_tasks() {
    let env = Env::new("crossing-harp");
    let store = old_store_beside(&env, OLD_82F01B8_DIGEST);
    let ran = env.run(&["manage", "store", "import"]);
    assert!(ran.ok, "{}", ran.said());
    let backup = store.with_file_name("state.db.pre-crossing");
    assert_eq!(disk::read(&backup).unwrap(), OLD_82F01B8, "kept whole");
    let listed: Value = serde_json::from_slice(OLD_82F01B8_LIST).unwrap();
    let all = env.run(&["tasks", "list", "--all", "--format", "json"]);
    assert!(all.ok, "{}", all.said());
    assert_eq!(
        all.json(),
        listed["value"],
        "every task as d762d42 listed it (`tasks list --all`), field for field"
    );
}

/// The same crossing of a store whose aggregates snapshotted when it was
/// written: its export holds snapshot records beside the pages, and the
/// import takes them.
#[test]
fn test_store_import_crosses_a_store_whose_export_holds_snapshot_records() {
    let env = Env::new("snapshot-crossing-harp");
    let store = project_with_store(&env, OLD_369F1BD);
    disk::write(
        store.with_file_name("state.db.export.jsonl"),
        OLD_369F1BD_EXPORT,
    )
    .unwrap();
    disk::write(
        store.with_file_name("state.db.digest.jsonl"),
        OLD_369F1BD_DIGEST,
    )
    .unwrap();
    let exported = String::from_utf8(OLD_369F1BD_EXPORT.to_vec()).unwrap();
    assert!(exported.contains(r#""snapshot":{"cover""#), "the premise");
    let ran = env.run(&["manage", "store", "import"]);
    assert!(ran.ok, "{}", ran.said());
    let backup = store.with_file_name("state.db.pre-crossing");
    assert_eq!(disk::read(&backup).unwrap(), OLD_369F1BD, "kept whole");
    let listed: Value = serde_json::from_slice(OLD_369F1BD_LIST).unwrap();
    let all = env.run(&["tasks", "list", "--all", "--format", "json"]);
    assert!(all.ok, "{}", all.said());
    assert_eq!(all.json(), listed["value"], "every task as it was listed");
}

/// A crossing whose digests do not agree (here a stream's head, changed in
/// the older build's digest) refuses to swap: the store is left byte for
/// byte as it was, the fresh store is removed, and no backup is made.
#[test]
fn test_store_import_whose_digest_differs_leaves_the_store_as_it_was() {
    let env = Env::new("differ-harp");
    let digest = String::from_utf8(OLD_82F01B8_DIGEST.to_vec())
        .unwrap()
        .replacen(r#""head":"2""#, r#""head":"3""#, 1);
    let store = old_store_beside(&env, digest.as_bytes());
    let ran = env.run(&["manage", "store", "import"]);
    assert_eq!(ran.code, 48, "{}", ran.said());
    let error = ran.error();
    assert_eq!(error["code"], "tasks-application-digests-differ");
    assert_eq!(error["ext"]["args"]["differ"], 1, "{error}");
    assert_eq!(disk::read(&store).unwrap(), OLD_82F01B8, "as it was");
    for name in ["state.db.crossing", "state.db.pre-crossing"] {
        assert!(!disk::exists(store.with_file_name(name)), "{name}");
    }
}

/// A store this build made is current: the import leaves it, and says so.
#[test]
fn test_store_import_leaves_a_store_of_this_format_as_it_is() {
    let env = Env::new("current-crossing-harp");
    let store = seeded(&env);
    let before = disk::read(&store).unwrap();
    let ran = env.run(&["manage", "store", "import", "--format", "text"]);
    assert!(ran.ok, "{}", ran.said());
    assert!(ran.stdout.ends_with(": current\n"), "{}", ran.stdout);
    assert_eq!(disk::read(&store).unwrap(), before);
}
