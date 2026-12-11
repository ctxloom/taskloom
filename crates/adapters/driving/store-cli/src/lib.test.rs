//! The group parsed as a binary mounts it, run over fake use-case ports:
//! what each command asks for, and what it writes where.

use std::future::Future;
use std::io::Write;
use std::path::{Path, PathBuf};

use clap::Parser;
use coded_diagnostic::{Diagnostic, Report};
use presentation::{Catalog, Format};
use project_application::{Change, Exported, ProjectAdmin, Projects, StoreExport, Survey};
use prost::Message;
use tasks_application::{AppError, DigestService, Folded};

use super::{run, Command, Settings, UseCases};

/// A binary mounting the group as `store`, beside nothing else.
#[derive(Parser, Debug)]
struct Bin {
    #[command(subcommand)]
    group: Mounted,
}

#[derive(clap::Subcommand, Debug)]
enum Mounted {
    #[command(subcommand)]
    Store(Command),
}

fn parse(args: &[&str]) -> Command {
    let Mounted::Store(command) =
        Bin::try_parse_from(std::iter::once("bin").chain(args.iter().copied()))
            .unwrap()
            .group;
    command
}

/// A survey resolving the project `jolly-mute-magma`.
struct Fake {
    pinned: Vec<Option<String>>,
}

impl ProjectAdmin for Fake {
    fn survey(&mut self, pinned: Option<&str>) -> Result<Survey, Report> {
        self.pinned.push(pinned.map(str::to_string));
        Ok(Survey {
            work_root: "/w".to_string(),
            root: "/w".to_string(),
            resolved: Some((
                "jolly-mute-magma".to_string(),
                project_application::IdSource::Marker,
            )),
            marker: Some("jolly-mute-magma".to_string()),
            legacy_marker: None,
            registry: Vec::new(),
            databases: Vec::new(),
            projects: PathBuf::from("/h/.ctxloom/projects"),
        })
    }

    fn apply(&mut self, _: &Survey, _: &[Change]) -> Result<(), Report> {
        unreachable!("the store group changes nothing")
    }
}

/// An export writing `lines` and answering `answer`; the descriptor sets
/// each was given recorded.
struct FakeExport {
    answer: Result<Option<Exported>, Report>,
    given: Vec<usize>,
}

impl StoreExport for FakeExport {
    fn export(
        &mut self,
        _: &Path,
        descriptors: &[&[u8]],
        out: &mut dyn Write,
    ) -> Result<Option<Exported>, Report> {
        self.given.push(descriptors.len());
        if matches!(self.answer, Ok(Some(_))) {
            out.write_all(b"{\"header\":{}}\n{\"end\":{}}\n").unwrap();
        }
        self.answer.clone()
    }
}

/// A digest answering `folded`, the pins it was given recorded.
struct Digest<E> {
    folded: Result<Vec<Folded>, E>,
    pins: Vec<Option<String>>,
}

impl DigestService for Digest<AppError> {
    fn fold_digest(
        &mut self,
        project: Option<String>,
    ) -> impl Future<Output = Result<Vec<Folded>, AppError>> + Send {
        self.pins.push(project);
        std::future::ready(self.folded.clone())
    }
}

fn catalog() -> Catalog {
    Catalog::en_us(&[
        crate::EN_US,
        angzarr_store_transfer::EN_US,
        project_application::EN_US,
    ])
    .unwrap()
}

/// One stream folded, its state angzarr's `FactOrigin` (named by
/// angzarr's own descriptors).
fn folded(n: u8, id: &str) -> Folded {
    Folded {
        cover: angzarr_store_transfer::angzarr_ports::StreamRef::main(
            "tasks",
            angzarr_store_transfer::angzarr_ports::Uuid::from_bytes([n; 16]),
        )
        .to_cover(),
        head: u64::from(n),
        state: Some(prost_types::Any {
            type_url: "/io.angzarr.v1.FactOrigin".to_string(),
            value: angzarr_store_transfer::angzarr_ports::angzarr_proto::v1::FactOrigin {
                external_id: id.to_string(),
                description: String::new(),
            }
            .encode_to_vec(),
        }),
    }
}

struct Ran {
    code: u8,
    out: String,
    err: String,
}

struct World {
    projects: Projects<Fake, FakeExport>,
    tasks: Digest<AppError>,
}

impl World {
    fn new() -> World {
        World {
            projects: Projects::new(
                Fake { pinned: Vec::new() },
                FakeExport {
                    answer: Ok(Some(Exported {
                        records: 0,
                        streams: 0,
                    })),
                    given: Vec::new(),
                },
            ),
            tasks: Digest {
                folded: Ok(vec![folded(1, "one")]),
                pins: Vec::new(),
            },
        }
    }

    fn run(&mut self, args: &[&str], project: Option<&str>) -> Ran {
        self.run_in(Format::Json, args, project)
    }

    fn run_in(&mut self, format: Format, args: &[&str], project: Option<&str>) -> Ran {
        let sets: [&[u8]; 1] = [b""];
        let settings = Settings {
            project,
            descriptors: &sets[..0],
            format,
            prog: "taskloom",
        };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let use_cases = UseCases {
            projects: &mut self.projects,
            tasks: &mut self.tasks,
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let code = runtime.block_on(run(
            parse(args),
            &settings,
            &catalog(),
            use_cases,
            &mut out,
            &mut err,
        ));
        Ran {
            code: code.code(false),
            out: String::from_utf8(out).unwrap(),
            err: String::from_utf8(err).unwrap(),
        }
    }
}

#[test]
fn test_the_group_parses_export_and_fold_digest() {
    assert_eq!(parse(&["store", "export"]), Command::Export);
    assert_eq!(parse(&["store", "fold-digest"]), Command::FoldDigest);
}

/// The envelopes on `out`, one a line.
fn envelopes(out: &str) -> Vec<serde_json::Value> {
    out.lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[test]
fn test_export_says_each_record_as_an_envelope_and_nothing_on_stderr() {
    let mut world = World::new();
    let ran = world.run(&["store", "export"], Some("jolly-mute-magma"));
    assert_eq!(ran.code, 0, "{}", ran.err);
    let lines = envelopes(&ran.out);
    assert_eq!(lines.len(), 2, "a line a record: {}", ran.out);
    for line in &lines {
        assert_eq!(line["tidemark"], 1);
        assert_eq!(line["source"], "taskloom");
        assert_eq!(line["type"], "taskloom.cli.v1.StoreRecord");
        assert_eq!(line["error"], serde_json::Value::Null);
    }
    assert_eq!(lines[0]["value"], serde_json::json!({"header": {}}));
    assert_eq!(lines[1]["value"], serde_json::json!({"end": {}}));
    assert_eq!(ran.err, "", "no summary: the end record says it");
    assert_eq!(
        world.projects.admin().pinned,
        [Some("jolly-mute-magma".to_string())]
    );
    assert_eq!(world.projects.checks().given, [0], "the descriptors given");
}

#[test]
fn test_export_in_text_is_a_human_line_a_record() {
    let mut world = World::new();
    let ran = world.run_in(Format::Text, &["store", "export"], None);
    assert_eq!(ran.code, 0, "{}", ran.err);
    assert_eq!(ran.out.lines().count(), 2, "{}", ran.out);
    assert!(ran.out.lines().all(|l| !l.starts_with('{')), "{}", ran.out);
    assert!(ran.out.starts_with("header: "), "{}", ran.out);
    assert!(
        ran.out.ends_with("end: 0 records over 0 streams\n"),
        "{}",
        ran.out
    );
    assert_eq!(ran.err, "");
}

#[test]
fn test_an_export_refused_says_why_on_stderr_and_exits_48() {
    let mut world = World::new();
    world.projects = Projects::new(
        Fake { pinned: Vec::new() },
        FakeExport {
            answer: Ok(None),
            given: Vec::new(),
        },
    );
    let ran = world.run_in(Format::Text, &["store", "export"], None);
    assert_eq!(ran.code, 48);
    assert_eq!(ran.out, "", "nothing on stdout");
    assert_eq!(
        ran.err,
        "taskloom: project jolly-mute-magma has no database to export\n"
    );
    let ran = world.run(&["store", "export"], None);
    assert_eq!(ran.code, 48);
    assert_eq!(ran.err, "", "under json the failure is on stdout");
    let lines = envelopes(&ran.out);
    assert_eq!(lines.len(), 1, "{}", ran.out);
    assert_eq!(lines[0]["error"]["code"], "project-application-no-database");
}

#[test]
fn test_fold_digest_writes_every_streams_line_in_the_stores_order() {
    let mut world = World::new();
    world.tasks.folded = Ok(vec![folded(1, "one"), folded(2, "two")]);
    let ran = world.run(&["store", "fold-digest"], Some("jolly-mute-magma"));
    assert_eq!(ran.code, 0, "{}", ran.err);
    let lines = envelopes(&ran.out);
    assert_eq!(lines.len(), 3, "the header, then one line per stream");
    for line in &lines {
        assert_eq!(line["type"], "taskloom.cli.v1.FoldDigest");
        assert_eq!(line["error"], serde_json::Value::Null);
    }
    assert_eq!(
        lines[0]["value"]["header"]["format"],
        angzarr_store_transfer::DIGEST_FORMAT
    );
    assert_eq!(
        lines[0]["value"]["header"]["schema_version"],
        angzarr_store_transfer::SCHEMA_VERSION
    );
    assert_eq!(lines[1]["value"]["state"]["externalId"], "one");
    assert_eq!(lines[2]["value"]["state"]["externalId"], "two");
    assert_eq!(lines[2]["value"]["head"], "2");
    assert_eq!(ran.err, "");
    assert_eq!(world.tasks.pins, [Some("jolly-mute-magma".to_string())]);
}

#[test]
fn test_fold_digest_in_text_is_a_human_line_a_stream() {
    let mut world = World::new();
    let ran = world.run_in(Format::Text, &["store", "fold-digest"], None);
    assert_eq!(ran.code, 0, "{}", ran.err);
    assert_eq!(
        ran.out,
        format!(
            "header: {} v{}\ntasks/AQEBAQEBAQEBAQEBAQEBAQ== head 1, with state\n",
            angzarr_store_transfer::DIGEST_FORMAT,
            angzarr_store_transfer::SCHEMA_VERSION
        )
    );
    assert_eq!(ran.err, "");
}

#[test]
fn test_a_digest_that_fails_says_why_and_writes_nothing() {
    let mut world = World::new();
    world.tasks.folded = Err(AppError::NoProject);
    let ran = world.run(&["store", "fold-digest"], None);
    assert_eq!(ran.code, 48);
    assert_eq!(ran.err, "");
    assert!(envelopes(&ran.out)[0]["error"].is_object(), "{}", ran.out);
    let ran = world.run_in(Format::Text, &["store", "fold-digest"], None);
    assert_eq!(ran.code, 48);
    assert_eq!(ran.out, "");
    assert!(ran.err.starts_with("taskloom: "), "{}", ran.err);
    assert_eq!(
        ran.err.trim_end(),
        format!(
            "taskloom: {}",
            catalog().message(&AppError::NoProject as &dyn Diagnostic)
        )
    );
}

#[test]
fn test_fold_digest_orders_the_streams_as_the_store_does_whichever_aggregate_folded_them() {
    let mut world = World::new();
    let mut schema = folded(9, "schema");
    schema.cover.aggregate = "schema".to_string();
    world.tasks.folded = Ok(vec![folded(2, "task-2"), folded(1, "task-1"), schema]);
    let ran = world.run(&["store", "fold-digest"], None);
    assert_eq!(ran.code, 0, "{}", ran.err);
    let ids: Vec<String> = envelopes(&ran.out)
        .iter()
        .skip(1)
        .map(|v| {
            v["value"]["state"]["externalId"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(ids, ["schema", "task-1", "task-2"], "by domain, then root");
}
