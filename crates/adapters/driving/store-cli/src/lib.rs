//! The `store` command group: `export` and `fold-digest`
//! (store-export-import.plan.md, D7 (a)), translated into the project use
//! cases' export and the tasks' digest, their lines written to
//! stdout; and `import`, the crossing of every registered project's store
//! from an older build's format (the project use cases name the projects,
//! the tasks' crossing carries each), a line a project. They carry a project's database to a build of another proto
//! generation: the build before the crossing exports its own store, and
//! each build's digest of its own store must agree after.
//!
//! A binary mounts [`Command`] as the `store` group of its own, and hands the
//! command, the pinned project, the app's descriptor sets, its catalog (with
//! this crate's [`EN_US`] and angzarr-store-transfer's) and the use cases
//! to [`run`]. Exit 0, or the failure's code with the error as the
//! `error` of an envelope under json, or on stderr under text (its catalog
//! message after the program's name). Under json each line the transfer writes is an
//! envelope of its own (`taskloom.cli.v1.StoreRecord` for the export's,
//! `taskloom.cli.v1.FoldDigest` for the digest's), its `value` the transfer's
//! line; under text each is a human line, never JSON. Stderr holds only a
//! failure under text.

mod error;

use std::io::{self, Write};

use angzarr_store_transfer::angzarr_ports::angzarr_proto::v1::Cover;
use angzarr_store_transfer::{descriptor_pool, write_digest, Digested};
use clap::Subcommand;
use cli_output::{Output, View};
use cli_support::{Exit, ExitClass, Failure};
use presentation::{Catalog, Format, Render};
use project_application::{ProjectAdmin, Projects, StoreExport};
use serde::Serialize;
use serde_json::Value;
use tasks_application::{Crossing, CrossingService, DigestService, Folded};

#[cfg(any(test, feature = "test-support"))]
pub use error::diagnostic_samples;
pub use error::{CliError, EN_US};

/// The verbs of the group, which a binary mounts as `store`: carry this
/// project's database across a proto generation, export it and digest its
/// streams.
#[derive(Subcommand, Debug, PartialEq, Eq)]
pub enum Command {
    /// Write the project's database to stdout, a record a line
    #[command(
        after_help = "Examples:\n  taskloom manage store export > project.jsonl\n\nEvery row, in proto3's JSON mapping, as the value of an envelope a line under json; a\nhuman line a record under text. Run it on a copy of the store (VACUUM INTO): it\nopens the database read-only and changes nothing, and refuses one whose migrations are\nnot exactly this build's, one an older build wrote, and one with outbox entries still to\ndeliver."
    )]
    Export,
    /// Write the digest of the project's streams to stdout
    #[command(
        after_help = "Examples:\n  taskloom manage store fold-digest\n\nOne line per stream (an envelope under json, a human line under text), in the store's order: its cover, head and state as this build\nfolds it (no state for a domain that takes no snapshot). Two builds' digests of one\nstore's crossing must be the same bytes."
    )]
    FoldDigest,
    /// Carry every registered project's store from an older taskloom's format
    #[command(
        after_help = "Examples:\n  taskloom manage store import\n  taskloom manage store import --project jolly-mute-magma\n\nEvery project the registry names (or the --project one alone), a line each. A store an\nolder taskloom wrote crosses from its export and fold digest, written beside it by that\ntaskloom (state.db.export.jsonl from `manage store export`, state.db.digest.jsonl from\n`manage store fold-digest`): landed in a fresh store, folded, compared with the digest,\nand swapped in only when every stream agrees, the old store kept whole as\nstate.db.pre-crossing. A store of this format, or none, is left as it is. A store that\ndoes not cross is left as it was; the others still cross."
    )]
    Import,
}

/// What the mounting binary gives the group.
#[derive(Clone, Copy, Debug)]
pub struct Settings<'a> {
    /// `--project`: the project to act on, overriding the directory's.
    pub project: Option<&'a str>,
    /// The app's encoded `FileDescriptorSet`s, which its payloads and
    /// states are expanded through (angzarr's own are always taken).
    pub descriptors: &'a [&'a [u8]],
    /// The format the lines are said in.
    pub format: Format,
    /// The program's name: every diagnostic's prefix.
    pub prog: &'static str,
}

/// The use cases the group runs: the project use cases (for the export),
/// and the tasks' digest (plans are files: no stream to fold).
pub struct UseCases<'u, A, C, T> {
    pub projects: &'u mut Projects<A, C>,
    pub tasks: &'u mut T,
}

/// Run `group` over `use_cases`, writing to `out` and `err` with messages
/// from `catalog`; the exit code.
pub async fn run<A, C, T>(
    command: Command,
    settings: &Settings<'_>,
    catalog: &Catalog,
    use_cases: UseCases<'_, A, C, T>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Exit
where
    A: ProjectAdmin,
    C: StoreExport,
    T: DigestService + CrossingService,
{
    let output = Output::new(settings.prog, settings.format, catalog).stream();
    let done = match command {
        Command::Export => export(settings, use_cases.projects, &output, out),
        Command::FoldDigest => digest(settings, use_cases.tasks, &output, out).await,
        Command::Import => {
            return import(settings, use_cases, &output, out, err).await;
        }
    };
    match done {
        Ok(()) => Exit::OK,
        Err(error) => {
            let exit = error.exit();
            let _ = output.failed(&Failure::of(error), out, err);
            exit
        }
    }
}

/// `store export`: the database through the project use case, each line
/// the transfer writes said as a [`Record`].
fn export<A: ProjectAdmin, C: StoreExport>(
    settings: &Settings<'_>,
    projects: &mut Projects<A, C>,
    output: &Output<'_>,
    out: &mut dyn Write,
) -> Result<(), CliError> {
    let mut lines = Lines::new(output, out, Record);
    projects
        .export(settings.project, settings.descriptors, &mut lines)
        .map_err(CliError::Project)?;
    lines.end().map_err(output_failed)
}

/// `store fold-digest`: every stream the tasks fold, in the store's
/// order, each said as a [`StreamDigest`].
async fn digest<T: DigestService>(
    settings: &Settings<'_>,
    tasks: &mut T,
    output: &Output<'_>,
    out: &mut dyn Write,
) -> Result<(), CliError> {
    let mut folded = tasks
        .fold_digest(settings.project.map(str::to_string))
        .await
        .map_err(CliError::Tasks)?;
    // One order for every build: the store's (by domain, main first, then
    // edition, then root), whichever aggregate folded a stream.
    folded.sort_by(|a, b| stream_order(&a.cover).cmp(&stream_order(&b.cover)));
    let pool = descriptor_pool(settings.descriptors).map_err(CliError::Digest)?;
    let digested: Vec<Digested> = folded.into_iter().map(digested).collect();
    let mut lines = Lines::new(output, out, StreamDigest);
    write_digest(&digested, &pool, &mut lines).map_err(CliError::Digest)?;
    lines.end().map_err(output_failed)
}

/// `store import`: each project's store crossed in turn, a line each (its
/// failure on its line); every project is tried whatever came before. The
/// exit is the worst: a failure, else a refusal, else success.
async fn import<A: ProjectAdmin, C, T: CrossingService>(
    settings: &Settings<'_>,
    use_cases: UseCases<'_, A, C, T>,
    output: &Output<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Exit {
    let projects = match use_cases.projects.stores_to_cross(settings.project) {
        Ok(projects) => projects,
        Err(error) => {
            let error = CliError::Project(error);
            let exit = error.exit();
            let _ = output.failed(&Failure::of(error), out, err);
            return exit;
        }
    };
    let mut exit = Exit::OK;
    for project in projects {
        let id = project.id.clone();
        let store = project.store.display().to_string();
        let crossed = use_cases.tasks.cross(project, settings.descriptors).await;
        let said = match crossed {
            Ok(crossing) => output.answer(
                out,
                &Crossed {
                    id,
                    store,
                    crossing,
                },
            ),
            Err(error) => {
                let error = CliError::Tasks(error);
                exit = worse(exit, error.exit());
                let view = NotCrossed { id, store };
                output.answer_failed(out, &view, &Failure::of(error), err)
            }
        };
        if let Err(e) = said {
            let error = output_failed(e);
            let exit = error.exit();
            let _ = output.failed(&Failure::of(error), out, err);
            return exit;
        }
    }
    exit
}

/// The worse of two exits: a failure outranks a refusal, which outranks
/// success.
fn worse(a: Exit, b: Exit) -> Exit {
    let rank = |exit: Exit| match exit {
        e if e == Exit::FAILED => 2,
        e if e == Exit::OK => 0,
        _ => 1,
    };
    if rank(b) > rank(a) {
        b
    } else {
        a
    }
}

/// A project's crossing that came to something: crossed, current or
/// absent.
struct Crossed {
    id: String,
    store: String,
    crossing: Crossing,
}

impl Render for Crossed {
    fn json(&self) -> impl Serialize + '_ {
        let (outcome, crossed) = match &self.crossing {
            Crossing::Absent => ("absent", None),
            Crossing::Current => ("current", None),
            Crossing::Crossed {
                backup,
                records,
                streams,
            } => (
                "crossed",
                Some((backup.display().to_string(), records, streams)),
            ),
        };
        let mut value = serde_json::json!({
            "project": self.id,
            "store": self.store,
            "outcome": outcome,
        });
        if let Some((backup, records, streams)) = crossed {
            value["backup"] = backup.into();
            value["records"] = (*records).into();
            value["streams"] = (*streams).into();
        }
        value
    }

    fn text(&self, out: &mut dyn Write) -> io::Result<()> {
        match &self.crossing {
            Crossing::Absent => writeln!(out, "{}: no database", self.id),
            Crossing::Current => writeln!(out, "{}: current", self.id),
            Crossing::Crossed {
                backup,
                records,
                streams,
            } => writeln!(
                out,
                "{}: crossed, {records} records over {streams} streams; the old store is at {}",
                self.id,
                backup.display()
            ),
        }
    }
}

impl View for Crossed {
    const TYPE: &'static str = "taskloom.cli.v1.StoreCrossing";
}

/// A project whose store did not cross: its line, beside the failure.
struct NotCrossed {
    id: String,
    store: String,
}

impl Render for NotCrossed {
    fn json(&self) -> impl Serialize + '_ {
        serde_json::json!({
            "project": self.id,
            "store": self.store,
            "outcome": "not-crossed",
        })
    }

    fn text(&self, out: &mut dyn Write) -> io::Result<()> {
        writeln!(out, "{}: not crossed", self.id)
    }
}

impl View for NotCrossed {
    const TYPE: &'static str = "taskloom.cli.v1.StoreCrossing";
}

fn output_failed(error: io::Error) -> CliError {
    CliError::Output {
        detail: error.to_string(),
    }
}

/// A writer the transfer writes its JSONL lines to: each whole line is
/// parsed and said as the view `wrap` makes of it, flushed as it is said.
struct Lines<'a, F> {
    output: &'a Output<'a>,
    out: &'a mut dyn Write,
    wrap: F,
    pending: Vec<u8>,
}

impl<'a, V: View, F: Fn(Value) -> V> Lines<'a, F> {
    fn new(output: &'a Output<'a>, out: &'a mut dyn Write, wrap: F) -> Self {
        Lines {
            output,
            out,
            wrap,
            pending: Vec::new(),
        }
    }

    fn say(&mut self, line: &[u8]) -> io::Result<()> {
        let value: Value = serde_json::from_slice(line)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        self.output.answer(self.out, &(self.wrap)(value))?;
        self.out.flush()
    }

    /// The writing is over: a last line with no newline is said too.
    fn end(&mut self) -> io::Result<()> {
        let rest = std::mem::take(&mut self.pending);
        if rest.is_empty() {
            return Ok(());
        }
        self.say(&rest)
    }
}

impl<V: View, F: Fn(Value) -> V> Write for Lines<'_, F> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.pending.extend_from_slice(bytes);
        while let Some(at) = self.pending.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=at).collect();
            self.say(&line[..at])?;
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// One line of the export: the transfer's record as the envelope's value;
/// in text, a line of words.
struct Record(Value);

impl Render for Record {
    fn json(&self) -> impl Serialize + '_ {
        &self.0
    }

    fn text(&self, out: &mut dyn Write) -> io::Result<()> {
        writeln!(out, "{}", record_words(&self.0))
    }
}

impl View for Record {
    const TYPE: &'static str = "taskloom.cli.v1.StoreRecord";
}

/// One line of the digest, the transfer's as the envelope's value: its
/// header (what it is and its version), then each stream's cover, head
/// and state; in text, the header's format and version, then each
/// stream's place and head.
struct StreamDigest(Value);

impl Render for StreamDigest {
    fn json(&self) -> impl Serialize + '_ {
        &self.0
    }

    fn text(&self, out: &mut dyn Write) -> io::Result<()> {
        if let Some(header) = self.0.get("header") {
            return writeln!(
                out,
                "header: {} v{}",
                header["format"].as_str().unwrap_or("?"),
                count(&header["schema_version"])
            );
        }
        let state = if self.0.get("state").is_some() {
            ", with state"
        } else {
            ""
        };
        writeln!(
            out,
            "{} head {}{state}",
            stream_words(&self.0["cover"]),
            count(&self.0["head"])
        )
    }
}

impl View for StreamDigest {
    const TYPE: &'static str = "taskloom.cli.v1.FoldDigest";
}

/// A stream as `aggregate/root` (the root as the transfer writes it).
fn stream_words(cover: &Value) -> String {
    let word = |v: &Value| v.as_str().unwrap_or("?").to_string();
    format!(
        "{}/{}",
        word(&cover["aggregate"]),
        word(&cover["root"]["value"])
    )
}

/// A count as the transfer writes it: a number or a string of digits.
fn count(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "0".to_string(),
        other => other.to_string(),
    }
}

/// A record in words: its kind, then what it is of.
fn record_words(record: &Value) -> String {
    let Some((kind, body)) = record.as_object().and_then(|o| o.iter().next()) else {
        return record.to_string();
    };
    match kind.as_str() {
        "header" => format!(
            "header: {} v{}, store {}",
            body["format"].as_str().unwrap_or("?"),
            count(&body["schema_version"]),
            body["store"].as_str().unwrap_or("?"),
        ),
        "page" => {
            let event = body["page"]["event"]["@type"].as_str().unwrap_or("?");
            format!(
                "page: {} #{} {}",
                stream_words(&body["cover"]),
                count(&body["page"]["sequence"]),
                event.rsplit('.').next().unwrap_or(event),
            )
        }
        "end" => format!(
            "end: {} records over {} streams",
            count(&body["records"]),
            body["streams"].as_array().map_or(0, Vec::len),
        ),
        other => format!("{other}: {}", stream_words(&body["cover"])),
    }
}

/// A stream's place in the store's order: its aggregate, its edition (main,
/// none, first), its root's bytes.
fn stream_order(cover: &Cover) -> (&str, Option<&str>, &[u8]) {
    let root = cover.root.as_ref().map_or(&[][..], |r| &r.value[..]);
    (&cover.aggregate, cover.edition.as_deref(), root)
}

/// A fold, as the digest writes it.
fn digested(folded: Folded) -> Digested {
    Digested {
        cover: folded.cover,
        head: folded.head,
        state: folded.state,
    }
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
