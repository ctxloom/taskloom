//! The command line over a fake service: what each command asks the
//! application for, and how its answer is written.

use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;

presentation::english_for!(&[crate::EN_US.1]);

use crate::CliError;
use coded_diagnostic::{code, Diagnostic, Report};
use tasks_application::{
    AppError, Details, Finding, Hidden, ImportReport, ImportRequest, ImportService, LintReport,
    ListQuery, Listing, MergeRequest, MergeService, Merged, Merging, NewNote, NewTask, Note,
    NoteEdit, NoteRemoval, Outcome, PermitChange, PermitList, PermitService, Permitted,
    PriorityNote, PriorityWarning, Project, ProjectImport, Reach, Row, RuleFinding, SchemaService,
    SchemaSummary, Scope, ShowQuery, StatusChange, StatusInfo, Statuses, Summary, TagChange,
    TagCount, TargetSummary, Task, TaskService, TextEdit, Violation, Vocabulary, Written,
};
#[cfg(feature = "purge")]
use tasks_application::{PruneRequest, PruneService, Pruning};

use cli_support::Exit;
use presentation::Catalog;

use super::{parse, run, run_import, Command, Context, Globals};

mod shapes {
    use tasks_application::{Task, Timestamp};

    pub fn task(harp: &str, status: &str) -> Task {
        Task {
            harp_id: harp.to_string(),
            text: "Ship it".to_string(),
            status: status.to_string(),
            checked: false,
            text_hash: "0123456789ab".to_string(),
            trigger: String::new(),
            origin_session: String::new(),
            tags: Vec::new(),
            created_at: Timestamp::default(),
            status_set_at: Timestamp::default(),
            deferred_since: None,
            notes: Vec::new(),
        }
    }
}

/// Run a future whose every await is ready at once: the test support's.
use angzarr_embedded::testing::block_on_ready as ready;

/// The program's own message of a preview's note: the binary's catalog
/// holds the real one.
const PROGRAM: (&str, &str) = (
    "taskloom",
    "taskloom-previewed = changed nothing: this was a preview; to apply exactly this, run it again with --yes: { $apply_command }\n",
);

fn catalog() -> Catalog {
    super::catalog(&[PROGRAM]).expect("the catalog loads")
}

fn project() -> Project {
    Project {
        id: "jolly-mute-magma".to_string(),
        root: Some("/work/tree".to_string()),
        store: PathBuf::new(),
        legacy_dissent: None,
    }
}

/// Answers scripted per use case; requests recorded.
#[derive(Default)]
struct Fake {
    /// RED (red/self-hosted-schema): every schema declaration sent, and the answer.
    declares: Vec<tasks_application::Declaration>,
    declared: Option<Result<tasks_application::Declared, AppError>>,
    /// Every import asked for (its answer is `declared`'s).
    imports_of_config: usize,
    /// Every `schema init` sent (its answer is `declared`'s).
    inits: Vec<tasks_application::SchemaInit>,
    /// The store's schema tags `schema export` answers, and the projects asked.
    exported: Option<Result<Vec<String>, AppError>>,
    /// tagma's findings `schema check` answers, and the projects asked.
    checked: Option<Result<Vec<RuleFinding>, AppError>>,
    schema_reads: Vec<Option<String>>,
    added: Vec<NewTask>,
    tagged: Vec<TagChange>,
    moved: Vec<StatusChange>,
    edits: Vec<TextEdit>,
    notes_added: Vec<NewNote>,
    notes_edited: Vec<NoteEdit>,
    notes_removed: Vec<NoteRemoval>,
    shows: Vec<ShowQuery>,
    summed: Vec<Scope>,
    taxonomies: Vec<Scope>,
    counts: Vec<ListQuery>,
    linted: Vec<Scope>,
    report_of_lint: Option<Result<LintReport, AppError>>,
    vocabulary: Option<Result<Vocabulary, AppError>>,
    statuses: Option<Result<Statuses, AppError>>,
    summary: Option<Result<Summary, AppError>>,
    details: Option<Result<Details, AppError>>,
    listed: Vec<ListQuery>,
    written: Option<Result<Written, AppError>>,
    listing: Option<Result<Listing, AppError>>,
    #[cfg(feature = "purge")]
    prunes: Vec<PruneRequest>,
    #[cfg(feature = "purge")]
    pruning: Option<Result<Pruning, AppError>>,
    merges: Vec<MergeRequest>,
    merging: Option<Result<Merging, AppError>>,
    permits: Vec<PermitChange>,
    revokes: Vec<PermitChange>,
    permitted: Option<Result<Permitted, AppError>>,
    permit_list: Option<Result<PermitList, AppError>>,
    permit_lists: usize,
    schema: Option<Result<SchemaSummary, AppError>>,
    schemas: usize,
}

/// `fake` as the use cases a command runs on.
fn run_with<R>(fake: &mut Fake, call: impl FnOnce(&mut Fake) -> R) -> R {
    call(fake)
}

impl TaskService for Fake {
    async fn add(&mut self, task: NewTask) -> Result<Written, AppError> {
        self.added.push(task);
        self.written.clone().expect("an add answer scripted")
    }

    async fn tag(&mut self, change: TagChange) -> Result<Written, AppError> {
        self.tagged.push(change);
        self.written.clone().expect("a tag answer scripted")
    }

    async fn list(&mut self, query: ListQuery) -> Result<Listing, AppError> {
        self.listed.push(query);
        self.listing.clone().expect("a list answer scripted")
    }

    async fn set_status(&mut self, change: StatusChange) -> Result<Written, AppError> {
        self.moved.push(change);
        self.written.clone().expect("a status answer scripted")
    }

    async fn edit(&mut self, edit: TextEdit) -> Result<Written, AppError> {
        self.edits.push(edit);
        self.written.clone().expect("an edit answer scripted")
    }

    async fn add_note(&mut self, note: NewNote) -> Result<Written, AppError> {
        self.notes_added.push(note);
        self.written.clone().expect("a note answer scripted")
    }

    async fn edit_note(&mut self, edit: NoteEdit) -> Result<Written, AppError> {
        self.notes_edited.push(edit);
        self.written.clone().expect("a note edit answer scripted")
    }

    async fn remove_note(&mut self, removal: NoteRemoval) -> Result<Written, AppError> {
        self.notes_removed.push(removal);
        self.written
            .clone()
            .expect("a note removal answer scripted")
    }

    async fn show(&mut self, query: ShowQuery) -> Result<Details, AppError> {
        self.shows.push(query);
        self.details.clone().expect("a show answer scripted")
    }

    async fn summary(&mut self, scope: Scope) -> Result<Summary, AppError> {
        self.summed.push(scope);
        self.summary.clone().expect("a summary answer scripted")
    }

    async fn statuses(&mut self, scope: Scope) -> Result<Statuses, AppError> {
        self.taxonomies.push(scope);
        self.statuses.clone().expect("a statuses answer scripted")
    }

    async fn tags(&mut self, query: ListQuery) -> Result<Vocabulary, AppError> {
        self.counts.push(query);
        self.vocabulary.clone().expect("a tags answer scripted")
    }

    async fn lint(&mut self, scope: Scope) -> Result<LintReport, AppError> {
        self.linted.push(scope);
        self.report_of_lint.clone().expect("a lint answer scripted")
    }

    async fn tag_schema(&mut self) -> Result<SchemaSummary, AppError> {
        self.schemas += 1;
        self.schema.clone().expect("a tag schema scripted")
    }

    async fn permits(&mut self) -> Result<PermitList, AppError> {
        self.permit_lists += 1;
        self.permit_list.clone().expect("a permit list scripted")
    }
}

/// The importer: an import's answer scripted, its requests recorded. The
/// task commands' service is [`Fake`], which imports nothing.
#[derive(Default)]
struct FakeImporter {
    imports: Vec<ImportRequest>,
    report: Option<Result<ImportReport, AppError>>,
}

impl ImportService for FakeImporter {
    async fn import(&mut self, request: ImportRequest) -> Result<ImportReport, AppError> {
        self.imports.push(request);
        self.report.clone().expect("an import answer scripted")
    }
}

#[cfg(feature = "purge")]
impl PruneService for Fake {
    async fn prune(&mut self, request: PruneRequest) -> Result<Pruning, AppError> {
        self.prunes.push(request);
        self.pruning.clone().expect("a prune answer scripted")
    }
}

impl MergeService for Fake {
    async fn merge(&mut self, request: MergeRequest) -> Result<Merging, AppError> {
        self.merges.push(request);
        self.merging.clone().expect("a merge answer scripted")
    }
}

impl PermitService for Fake {
    async fn permit(&mut self, change: PermitChange) -> Result<Permitted, AppError> {
        self.permits.push(change);
        self.permitted.clone().expect("a permit answer scripted")
    }

    async fn revoke(&mut self, change: PermitChange) -> Result<Permitted, AppError> {
        self.revokes.push(change);
        self.permitted.clone().expect("a revoke answer scripted")
    }

    async fn declare(
        &mut self,
        declaration: tasks_application::Declaration,
    ) -> Result<tasks_application::Declared, AppError> {
        self.declares.push(declaration);
        self.declared.clone().expect("a declare answer scripted")
    }

    async fn schema_init(
        &mut self,
        init: tasks_application::SchemaInit,
    ) -> Result<tasks_application::Declared, AppError> {
        self.inits.push(init);
        self.declared.clone().expect("an init answer scripted")
    }

    async fn import_config(&mut self) -> Result<tasks_application::Declared, AppError> {
        self.imports_of_config += 1;
        self.declared.clone().expect("an import answer scripted")
    }
}

impl SchemaService for Fake {
    async fn schema_export(&mut self, project: Option<String>) -> Result<Vec<String>, AppError> {
        self.schema_reads.push(project);
        self.exported.clone().expect("an export answer scripted")
    }

    async fn schema_check(
        &mut self,
        project: Option<String>,
    ) -> Result<Vec<RuleFinding>, AppError> {
        self.schema_reads.push(project);
        self.checked.clone().expect("a check answer scripted")
    }
}

fn written(task: Task) -> Option<Result<Written, AppError>> {
    Some(Ok(Written {
        dead_letters: Vec::new(),
        shown: tasks_application::Shown::default(),
        project: project(),
        task,
        warnings: Vec::new(),
    }))
}

struct Ran {
    code: u8,
    out: String,
    err: String,
}

impl Ran {
    /// The envelopes stdout holds, one a document, when it holds any: the
    /// structured form of an answer, its notes and its error.
    fn envelopes(&self) -> Vec<serde_json::Value> {
        serde_json::Deserializer::from_str(&self.out)
            .into_iter::<serde_json::Value>()
            .filter_map(Result::ok)
            .filter(|document| document.get("tidemark").is_some())
            .collect()
    }

    /// The value of the answer, in an envelope with no error.
    fn value(&self) -> serde_json::Value {
        let envelopes = self.envelopes();
        let first = envelopes.first().unwrap_or_else(|| {
            panic!(
                "no envelope on stdout: {:?} (stderr {:?})",
                self.out, self.err
            )
        });
        assert_eq!(first["tidemark"], 1);
        assert_eq!(first["source"], "taskloom");
        assert_eq!(first["error"], serde_json::Value::Null, "an answer");
        first["value"].clone()
    }

    /// The one envelope of an answer that is also a failure: its value (the
    /// report) and its error both set, nothing else on stdout.
    fn answered_failure(&self) -> serde_json::Value {
        let envelopes = self.envelopes();
        assert_eq!(envelopes.len(), 1, "one document: {}", self.out);
        let envelope = &envelopes[0];
        assert_ne!(envelope["value"], serde_json::Value::Null, "{envelope}");
        assert_ne!(envelope["type"], serde_json::Value::Null, "{envelope}");
        assert!(!envelope["error"].is_null(), "{envelope}");
        envelope.clone()
    }

    /// The value of the answer, a list.
    fn values(&self) -> Vec<serde_json::Value> {
        match self.value() {
            serde_json::Value::Array(values) => values,
            other => panic!("not a list: {other}"),
        }
    }

    /// The `error` of the failure the command ended with, in an envelope
    /// that has no value.
    fn error(&self) -> serde_json::Value {
        let envelopes = self.envelopes();
        let last = envelopes.last().expect("an envelope on stdout");
        assert_eq!(last["value"], serde_json::Value::Null);
        assert_eq!(last["type"], serde_json::Value::Null);
        assert!(!last["error"].is_null(), "no error: {last}");
        last["error"].clone()
    }

    /// What was said besides the answer, as a person reads it on stderr:
    /// under text stderr itself; under JSON, where stderr is empty, the
    /// notes and the error of the envelopes, a line each after the
    /// program's name.
    fn said(&self) -> String {
        let envelopes = self.envelopes();
        if envelopes.is_empty() {
            return self.err.clone();
        }
        assert_eq!(self.err, "", "everything is on stdout under json");
        let mut said = String::new();
        for envelope in &envelopes {
            let notes = envelope["notes"].as_array().expect("notes");
            let error = &envelope["error"];
            for line in notes.iter().chain(Some(error).filter(|e| !e.is_null())) {
                let message = line["message"].as_str().expect("a message");
                said.push_str(&format!("taskloom: {message}\n"));
            }
        }
        said
    }
}

fn run_on(fake: &mut Fake, terminal: bool, args: &[&str]) -> Ran {
    let context = Context {
        session: "cross-proc-harp".to_string(),
        stdout_is_terminal: terminal,
        version: "1.2.3".to_string(),
        lock_protocol: 2,
        project_from_environment: false,
    };
    run_in(&context, fake, args)
}

/// The command line as a binary mounts these commands: the global flags
/// over `tasks`, `manage` and `loadout`.
#[derive(clap::Parser, Debug)]
#[command(name = super::PROG, about = "Manage the per-project task store")]
struct Cli {
    #[command(flatten)]
    globals: Globals,
    #[command(subcommand)]
    command: Line,
}

#[derive(clap::Subcommand, Debug)]
enum Line {
    #[command(subcommand)]
    Tasks(super::Tasks),
    #[command(subcommand)]
    Manage(Manage),
    Loadout,
}

#[derive(clap::Subcommand, Debug)]
enum Manage {
    #[command(subcommand)]
    Schema(super::Schema),
    #[command(subcommand)]
    Migrate(Migrate),
    Version,
}

#[derive(clap::Subcommand, Debug)]
enum Migrate {
    Tasks,
    Schema,
}

impl Line {
    /// The command the task use cases run, or none for `manage migrate
    /// tasks`, which the importer runs.
    fn command(self) -> Option<Command> {
        Some(match self {
            Line::Tasks(tasks) => Command::Tasks(tasks),
            Line::Manage(Manage::Schema(schema)) => Command::Schema(schema),
            Line::Manage(Manage::Migrate(Migrate::Schema)) => Command::ImportConfig,
            Line::Manage(Manage::Migrate(Migrate::Tasks)) => return None,
            Line::Manage(Manage::Version) => Command::Version,
            Line::Loadout => Command::Loadout,
        })
    }
}

/// `args` (after the program's name) parsed as a binary parses them, and
/// answered by `answer`, or by the parser when they name no command.
fn ran(
    context: &Context,
    args: &[&str],
    answer: impl FnOnce(Line, Globals, &Catalog, &mut dyn Write, &mut dyn Write) -> Exit,
) -> Ran {
    let args = std::iter::once("taskloom")
        .chain(args.iter().copied())
        .map(OsString::from);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let catalog = catalog();
    let code = match parse::<Cli>(args, context, &catalog, &mut out, &mut err) {
        Ok((cli, statuses)) => statuses.code(answer(
            cli.command,
            cli.globals,
            &catalog,
            &mut out,
            &mut err,
        )),
        Err(code) => code,
    };
    Ran {
        code,
        out: String::from_utf8(out).unwrap(),
        err: String::from_utf8(err).unwrap(),
    }
}

fn run_in(context: &Context, fake: &mut Fake, args: &[&str]) -> Ran {
    ran(context, args, |line, globals, catalog, out, err| {
        let Some(command) = line.command() else {
            panic!("not a task command: {args:?}")
        };
        run_with(fake, |use_cases| {
            ready(run(command, globals, context, catalog, use_cases, out, err))
        })
    })
}

/// A task command `args` (the program's name first) parsed.
fn parsed(args: &[&str]) -> (Command, Globals) {
    let cli = <Cli as clap::Parser>::try_parse_from(args).expect("parsed");
    let Some(command) = cli.command.command() else {
        panic!("not a task command: {args:?}")
    };
    (command, cli.globals)
}

fn tagged_task() -> Task {
    let mut task = shapes::task("swift-amber", "To Do");
    task.tags = vec![tag("a"), tag("b")];
    task
}

// ------------------------------------------------------------ add

#[test]
fn test_add_joins_its_words_and_passes_its_flags_and_the_session() {
    let mut fake = Fake {
        written: written(shapes::task("swift-amber", "Deferred")),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &[
            "--project",
            "pinned",
            "tasks",
            "add",
            "Ship",
            "it",
            "--status",
            "Deferred",
            "--trigger",
            "later",
            "--tag",
            "a",
            "--tag",
            "b",
            "--config-set",
            "tag_schema=x",
            "--config-set",
            "homing=home",
        ],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        fake.added,
        [NewTask {
            project: Some("pinned".to_string()),
            text: "Ship it".to_string(),
            status: Some("Deferred".to_string()),
            trigger: Some("later".to_string()),
            tags: vec!["a".to_string(), "b".to_string()],
            origin_session: Some("cross-proc-harp".to_string()),
            request_id: None,
        }]
    );
    assert_eq!(
        ran.said(),
        "taskloom: project /work/tree (jolly-mute-magma), resolved from --project\n"
    );
    assert_eq!(ran.out, "swift-amber\tDeferred\tShip it\n");
}

// A pinned project the registry holds no path for has no root: the notice
// names it by its id alone, with no gap where a root would be.
#[test]
fn test_a_write_to_a_project_with_no_root_is_named_by_its_id() {
    let mut fake = Fake {
        written: Some(Ok(Written {
            dead_letters: Vec::new(),
            shown: tasks_application::Shown::default(),
            project: Project {
                root: None,
                ..project()
            },
            task: shapes::task("swift-amber", "To Do"),
            warnings: Vec::new(),
        })),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &["--project", "pinned", "tasks", "add", "Ship it"],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        ran.said(),
        "taskloom: project jolly-mute-magma, resolved from --project\n"
    );
}

#[test]
fn test_add_with_no_flags_leaves_status_trigger_and_tags_out() {
    let mut fake = Fake {
        written: written(shapes::task("swift-amber", "To Do")),
        ..Fake::default()
    };
    run_on(&mut fake, true, &["tasks", "add", "Ship it"]);
    let added = &fake.added[0];
    assert_eq!(added.project, None);
    assert_eq!(added.status, None);
    assert_eq!(added.trigger, None);
    assert!(added.tags.is_empty());
}

// A flag given empty is given: passed on as given, for the use case to
// refuse, never read as the flag left out.
#[test]
fn test_add_passes_a_flag_given_empty_on_as_given() {
    let mut fake = Fake {
        written: written(shapes::task("swift-amber", "To Do")),
        ..Fake::default()
    };
    run_on(
        &mut fake,
        true,
        &[
            "tasks",
            "add",
            "Ship it",
            "--status",
            "",
            "--trigger",
            "",
            "--tag",
            "",
        ],
    );
    let added = &fake.added[0];
    assert_eq!(added.status.as_deref(), Some(""));
    assert_eq!(added.trigger.as_deref(), Some(""));
    assert_eq!(added.tags, [""]);
}

// CTXLOOM_SESSION set empty is unset, as an empty variable of the
// environment is: no session, never an empty one.
#[test]
fn test_add_in_an_empty_session_is_added_in_none() {
    let mut fake = Fake {
        written: written(shapes::task("swift-amber", "To Do")),
        ..Fake::default()
    };
    let context = Context {
        session: String::new(),
        ..Context::default()
    };
    run_in(&context, &mut fake, &["tasks", "add", "Ship it"]);
    assert_eq!(fake.added[0].origin_session, None);
}

#[test]
fn test_off_a_terminal_add_answers_in_json() {
    let mut fake = Fake {
        written: written(shapes::task("swift-amber", "To Do")),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, false, &["tasks", "add", "Ship it"]);
    let value = ran.value();
    assert_eq!(value["harp_id"], "swift-amber");
}

#[test]
fn test_an_explicit_format_wins_over_the_terminal() {
    let answer = || written(shapes::task("swift-amber", "To Do"));
    for (terminal, args) in [
        (true, &["--format", "json", "tasks", "add", "x"][..]),
        (true, &["tasks", "add", "x", "--format", "json"][..]),
    ] {
        let mut fake = Fake {
            written: answer(),
            ..Fake::default()
        };
        let ran = run_on(&mut fake, terminal, args);
        assert!(ran.out.starts_with('{'), "{args:?}: {}", ran.out);
    }
    let mut fake = Fake {
        written: answer(),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, false, &["--format", "text", "tasks", "add", "x"]);
    assert_eq!(ran.out, "swift-amber\tTo Do\tShip it\n");
}

#[test]
fn test_add_needs_text() {
    let mut fake = Fake::default();
    let ran = run_on(&mut fake, true, &["tasks", "add"]);
    assert_eq!(ran.code, 48);
    assert!(ran.said().contains("required"), "{}", ran.said());
    assert!(fake.added.is_empty());
}

#[test]
fn test_a_failed_add_says_why_on_stderr_and_exits_32() {
    let mut fake = Fake {
        written: Some(Err(AppError::HarpsExhausted { attempts: 100 })),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["tasks", "add", "x"]);
    assert_eq!(ran.code, 32);
    assert_eq!(ran.out, "");
    assert_eq!(ran.said(), "taskloom: no free task id after 100 tries\n");
}

// ------------------------------------------------------------ tag

#[test]
fn test_tag_add_and_remove_pass_their_one_tag_and_answer_with_the_tags() {
    let mut fake = Fake {
        written: written(tagged_task()),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &["tasks", "tag", "add", "swift-amber", "a"],
    );
    assert_eq!(ran.code, 0);
    let ran = run_on(
        &mut fake,
        true,
        &[
            "tasks",
            "tag",
            "remove",
            "swift-amber",
            "c",
            "--request-id",
            "r-9",
        ],
    );
    assert_eq!(ran.code, 0);
    let change = |add: &[&str], remove: &[&str], request_id: Option<&str>| TagChange {
        project: None,
        harp_id: "swift-amber".to_string(),
        add: add.iter().map(ToString::to_string).collect(),
        remove: remove.iter().map(ToString::to_string).collect(),
        request_id: request_id.map(str::to_string),
    };
    assert_eq!(
        fake.tagged,
        [change(&["a"], &[], None), change(&[], &["c"], Some("r-9"))]
    );
    assert_eq!(
        ran.said(),
        "taskloom: project /work/tree (jolly-mute-magma), resolved from the working directory\n"
    );
    assert_eq!(ran.out, "swift-amber\tTo Do\ta,b\n");
}

#[test]
fn test_tag_in_json_is_the_task() {
    let mut fake = Fake {
        written: written(tagged_task()),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        false,
        &["--project", "p", "tasks", "tag", "add", "swift-amber", "a"],
    );
    assert_eq!(fake.tagged[0].project.as_deref(), Some("p"));
    let value = ran.value();
    assert_eq!(value["tags"], serde_json::json!(["a", "b"]));
}

#[test]
fn test_a_failed_tag_exits_32() {
    let mut fake = Fake {
        written: Some(Err(AppError::Vanished {
            harp_id: "x".to_string(),
        })),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["tasks", "tag", "add", "x", "a"]);
    assert_eq!(ran.code, 32);
    assert!(ran.said().starts_with("taskloom: task x"), "{}", ran.said());
}

// ------------------------------------------------------------ status

#[test]
fn test_status_passes_its_id_status_and_trigger_and_answers_like_add() {
    let mut fake = Fake {
        written: written(shapes::task("swift-amber", "Deferred")),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &[
            "--project",
            "p",
            "tasks",
            "set",
            "swift-amber",
            "--status",
            "Deferred",
            "--trigger",
            "the release",
            "--config-set",
            "tag_schema=x",
        ],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        fake.moved,
        [StatusChange {
            project: Some("p".to_string()),
            harp_id: "swift-amber".to_string(),
            status: Some("Deferred".to_string()),
            trigger: Some("the release".to_string()),
            clear_trigger: false,
            request_id: None,
        }]
    );
    assert_eq!(ran.out, "swift-amber\tDeferred\tShip it\n");
    assert_eq!(
        ran.said(),
        "taskloom: project /work/tree (jolly-mute-magma), resolved from --project\n"
    );
    let ran = run_on(
        &mut fake,
        false,
        &["tasks", "set", "swift-amber", "--status", "Done"],
    );
    let json = ran.value();
    assert_eq!(json["harp_id"], "swift-amber");
    assert_eq!(fake.moved[1].trigger, None, "no trigger given");
    run_on(
        &mut fake,
        true,
        &[
            "tasks",
            "set",
            "swift-amber",
            "--status",
            "Done",
            "--trigger",
            "",
        ],
    );
    assert_eq!(fake.moved[2].trigger.as_deref(), Some(""), "given empty");
}

// A trigger alone defers the task; --clear-trigger clears it, alone or with
// a status, and beside a trigger is refused.
#[test]
fn test_status_passes_a_trigger_alone_and_a_clearing_of_the_trigger() {
    let mut fake = Fake {
        written: written(shapes::task("swift-amber", "Deferred")),
        ..Fake::default()
    };
    let change = |status: Option<&str>, trigger: Option<&str>, clear_trigger| StatusChange {
        project: None,
        harp_id: "swift-amber".to_string(),
        status: status.map(str::to_string),
        trigger: trigger.map(str::to_string),
        clear_trigger,
        request_id: None,
    };
    for (args, expected) in [
        (
            &["tasks", "set", "swift-amber", "--trigger", "the release"][..],
            change(None, Some("the release"), false),
        ),
        (
            &["tasks", "set", "swift-amber", "--clear-trigger"][..],
            change(None, None, true),
        ),
        (
            &[
                "tasks",
                "set",
                "swift-amber",
                "--status",
                "Done",
                "--clear-trigger",
            ][..],
            change(Some("Done"), None, true),
        ),
    ] {
        let ran = run_on(&mut fake, true, args);
        assert_eq!(ran.code, 0, "{args:?}: {}", ran.said());
        assert_eq!(fake.moved.last(), Some(&expected), "{args:?}");
    }
    // A trigger given and cleared at once is refused before anything is sent.
    let sent = fake.moved.len();
    let ran = run_on(
        &mut fake,
        true,
        &[
            "tasks",
            "set",
            "swift-amber",
            "--trigger",
            "x",
            "--clear-trigger",
        ],
    );
    assert_eq!(ran.code, 48, "{}", ran.said());
    assert_eq!(fake.moved.len(), sent);
}

#[test]
fn test_status_needs_an_id_and_a_change_and_says_why_it_failed() {
    let ran = run_on(&mut Fake::default(), true, &["tasks", "set", "swift-amber"]);
    assert_eq!(ran.code, 48);
    assert!(
        ran.said().contains("--trigger"),
        "names what it needs: {}",
        ran.said()
    );
    let ran = run_on(&mut Fake::default(), true, &["tasks", "set"]);
    assert_eq!(ran.code, 48);
    let mut fake = Fake {
        written: Some(Err(AppError::NoProject)),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &["tasks", "set", "swift-amber", "--status", "Done"],
    );
    assert_eq!(ran.code, 48);
    assert_eq!(
        ran.said(),
        "taskloom: there is no project here yet, so no task to change\n"
    );
}

// Where the status names no task either, or no status was given, or the
// change failed otherwise, its own error stands.
#[test]
fn test_status_keeps_its_own_error_unless_the_status_is_a_task() {
    let no_task = || Some(Err(tasks_application::no_task_sample()));
    let mut fake = Fake {
        written: no_task(),
        details: Some(Err(AppError::NotFound {
            harp_ids: vec!["Done".to_string()],
        })),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &["tasks", "set", "nope", "--status", "Done"],
    );
    assert_eq!(ran.code, 48);
    assert_eq!(ran.said(), "taskloom: there is no such task\n");
    let mut fake = Fake {
        written: no_task(),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &["tasks", "set", "nope", "--clear-trigger"],
    );
    assert_eq!(ran.said(), "taskloom: there is no such task\n");
    assert_eq!(fake.shows, [], "no status to look up");
    let mut fake = Fake {
        written: Some(Err(AppError::NoProject)),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &["tasks", "set", "nope", "--status", "Done"],
    );
    assert_eq!(fake.shows, [], "not a missing task");
    assert_eq!(
        ran.said(),
        "taskloom: there is no project here yet, so no task to change\n"
    );
}

// ------------------------------------------------------------ edit

#[test]
fn test_edit_joins_its_words_and_answers_like_add() {
    let mut fake = Fake {
        written: written(shapes::task("swift-amber", "To Do")),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &[
            "--project",
            "p",
            "tasks",
            "set",
            "swift-amber",
            "--text",
            "Ship it --now",
        ],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        fake.edits,
        [TextEdit {
            project: Some("p".to_string()),
            harp_id: "swift-amber".to_string(),
            text: "Ship it --now".to_string(),
            request_id: None,
        }]
    );
    assert_eq!(ran.out, "swift-amber\tTo Do\tShip it\n");
    assert_eq!(
        ran.said(),
        "taskloom: project /work/tree (jolly-mute-magma), resolved from --project\n"
    );
    let ran = run_on(
        &mut fake,
        false,
        &["tasks", "set", "swift-amber", "--text", "x"],
    );
    let json = ran.value();
    assert_eq!(json["harp_id"], "swift-amber");
}

#[test]
fn test_edit_needs_text_and_says_why_it_failed() {
    let ran = run_on(&mut Fake::default(), true, &["tasks", "set", "swift-amber"]);
    assert_eq!(ran.code, 48);
    let mut fake = Fake {
        written: Some(Err(AppError::NoProject)),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &["tasks", "set", "swift-amber", "--text", "x"],
    );
    assert_eq!(ran.code, 48);
    assert!(
        ran.said().starts_with("taskloom: there is no project"),
        "{}",
        ran.said()
    );
}

// `tasks set` with a text and a status sends the text edit, then the
// status change, each under a key derived from the one given, and answers
// with the task as the status change left it.
#[test]
fn test_set_sends_the_text_then_the_status_under_distinct_derived_keys() {
    let mut fake = Fake {
        written: written(shapes::task("swift-amber", "Done")),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &[
            "tasks",
            "set",
            "swift-amber",
            "--text",
            "New",
            "--status",
            "Done",
            "--request-id",
            "r-7",
        ],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    let edited: Vec<_> = fake.edits.iter().map(|e| e.request_id.as_deref()).collect();
    let moved: Vec<_> = fake.moved.iter().map(|c| c.request_id.as_deref()).collect();
    assert_eq!(
        (edited, moved),
        (vec![Some("r-7:text")], vec![Some("r-7:status")])
    );
    assert_eq!(fake.edits[0].text, "New");
    assert_eq!(fake.moved[0].status.as_deref(), Some("Done"));
    // Neither step is sent when the request is invalid on its face.
    let ran = run_on(
        &mut fake,
        true,
        &[
            "tasks",
            "set",
            "swift-amber",
            "--text",
            "x",
            "--trigger",
            "t",
            "--clear-trigger",
        ],
    );
    assert_eq!(ran.code, 48);
    assert_eq!((fake.edits.len(), fake.moved.len()), (1, 1));
}

// `--global` is removed: the cross-project case is `--project <id>` per
// project. A stub, refused before anything runs.
#[test]
fn test_global_is_a_removed_flag_refused_with_48() {
    for args in [
        &["tasks", "list", "--global"][..],
        &["--global", "tasks", "summary"],
        &["manage", "schema", "tags", "list", "--global"],
    ] {
        let mut fake = Fake::default();
        let ran = run_on(&mut fake, true, args);
        assert_eq!(ran.code, 48, "{args:?}");
        assert_eq!(ran.out, "", "{args:?}");
        assert!(
            ran.said()
                .contains("removed: use --project <id> per project"),
            "{args:?}: {}",
            ran.said()
        );
        assert!(fake.listed.is_empty() && fake.summed.is_empty() && fake.counts.is_empty());
    }
}

// The old `prune` verb is refused whole, naming `tasks prune`: in the purge
// flavour only (the plain one has no prune to point at).
#[cfg(feature = "purge")]
#[test]
fn test_the_removed_prune_verb_is_refused_naming_tasks_prune() {
    let mut fake = Fake::default();
    let ran = run_on(&mut fake, true, &["prune"]);
    assert_eq!(ran.code, 48, "{}", ran.said());
    assert_eq!(ran.out, "");
    assert!(
        ran.said().contains("removed: use tasks prune"),
        "{}",
        ran.said()
    );
}

// ------------------------------------------------------------ notes

/// A task holding two notes: the first edited, the second added in no
/// session.
fn noted_task() -> Task {
    let at = |seconds| tasks_application::Timestamp { seconds, nanos: 0 };
    let mut task = shapes::task("swift-amber", "To Do");
    task.notes = vec![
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
            text: "And the cache\nand the index".to_string(),
            origin_session: String::new(),
            created_at: at(1_781_058_922),
            edited_at: None,
            edited_session: String::new(),
        },
    ];
    task
}

#[test]
fn test_note_add_joins_its_words_sends_the_session_and_answers_with_the_note() {
    let mut fake = Fake {
        written: written(noted_task()),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &[
            "--project",
            "p",
            "tasks",
            "note",
            "add",
            "swift-amber",
            "And",
            "the",
            "cache",
        ],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        fake.notes_added,
        [NewNote {
            project: Some("p".to_string()),
            harp_id: "swift-amber".to_string(),
            text: "And the cache".to_string(),
            origin_session: Some("cross-proc-harp".to_string()),
            request_id: None,
        }]
    );
    // The note added is the task's last: its id is the one it was given.
    assert_eq!(ran.out, "swift-amber\tnote 3\tAnd the cache\n");
    assert_eq!(
        ran.said(),
        "taskloom: project /work/tree (jolly-mute-magma), resolved from --project\n"
    );
    let ran = run_on(
        &mut fake,
        false,
        &[
            "tasks",
            "note",
            "add",
            "swift-amber",
            "x",
            "--request-id",
            "r-1",
        ],
    );
    assert_eq!(fake.notes_added[1].request_id.as_deref(), Some("r-1"));
    let json = ran.value();
    assert_eq!(json["harp_id"], "swift-amber");
    assert_eq!(json["notes"][1]["id"], 3, "the task, with its notes");
}

#[test]
fn test_note_add_outside_a_session_sends_none() {
    let mut fake = Fake {
        written: written(noted_task()),
        ..Fake::default()
    };
    let context = Context {
        session: String::new(),
        ..Context::default()
    };
    let ran = run_in(
        &context,
        &mut fake,
        &["tasks", "note", "add", "swift-amber", "x"],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(fake.notes_added[0].origin_session, None);
}

#[test]
fn test_note_edit_sends_its_id_text_and_the_session_and_answers_with_the_note() {
    let mut fake = Fake {
        written: written(noted_task()),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &[
            "tasks",
            "note",
            "edit",
            "swift-amber",
            "1",
            "Checked",
            "it",
            "twice",
        ],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        fake.notes_edited,
        [NoteEdit {
            project: None,
            harp_id: "swift-amber".to_string(),
            id: 1,
            text: "Checked it twice".to_string(),
            session: Some("cross-proc-harp".to_string()),
            request_id: None,
        }]
    );
    assert_eq!(ran.out, "swift-amber\tnote 1\tChecked the lock file\n");
}

#[test]
fn test_note_remove_sends_its_id_and_says_it_was_removed() {
    let mut fake = Fake {
        written: written(noted_task()),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &["tasks", "note", "remove", "swift-amber", "2"],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        fake.notes_removed,
        [NoteRemoval {
            project: None,
            harp_id: "swift-amber".to_string(),
            id: 2,
            request_id: None,
        }]
    );
    assert_eq!(ran.out, "swift-amber\tnote 2 removed\n");
    let ran = run_on(
        &mut fake,
        false,
        &["tasks", "note", "remove", "swift-amber", "2"],
    );
    let json = ran.value();
    assert_eq!(json["notes"].as_array().map(Vec::len), Some(2));
}

#[test]
fn test_note_needs_a_task_a_numeric_id_and_text() {
    for args in [
        &["tasks", "note", "add", "swift-amber"][..],
        &["tasks", "note", "add"],
        &["tasks", "note", "edit", "swift-amber", "1"],
        &["tasks", "note", "edit", "swift-amber", "first", "x"],
        &["tasks", "note", "remove", "swift-amber"],
        &["tasks", "note", "remove", "swift-amber", "-1"],
    ] {
        let mut fake = Fake::default();
        let ran = run_on(&mut fake, true, args);
        assert_eq!(ran.code, 48, "{args:?}");
        assert!(fake.notes_added.is_empty() && fake.notes_edited.is_empty());
        assert!(fake.notes_removed.is_empty());
    }
}

#[test]
fn test_a_note_refused_says_why() {
    let mut fake = Fake {
        written: Some(Err(AppError::NoProject)),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &["tasks", "note", "remove", "swift-amber", "1"],
    );
    assert_eq!(ran.code, 48);
    assert!(
        ran.said().starts_with("taskloom: there is no project"),
        "{}",
        ran.said()
    );
}

// ------------------------------------------------------------ show

fn details(reach: Reach, tasks: Vec<Task>) -> Option<Result<Details, AppError>> {
    let listing = listing_in(reach, tasks);
    Some(Ok(Details {
        reach: listing.reach,
        rows: listing.rows,
        shown: listing.shown,
    }))
}

#[test]
fn test_show_in_text_prints_no_plans_line() {
    // A task keeps no plan link: the plans' `governs:` is found with
    // `plans list --governs`.
    let mut fake = Fake {
        details: details(
            Reach::Project(project()),
            vec![shapes::task("swift-amber", "To Do")],
        ),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["tasks", "show", "swift-amber"]);
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert!(!ran.out.contains("plans:"), "{}", ran.out);
}

#[test]
fn test_show_passes_its_ids_and_names_the_project_on_stderr() {
    let mut task = shapes::task("swift-amber", "Deferred");
    task.text = "Ship it\nwith every line".to_string();
    task.trigger = "the release".to_string();
    task.tags = vec![tag("a"), tag("b")];
    let mut fake = Fake {
        details: details(Reach::Project(project()), vec![task]),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &["--project", "p", "tasks", "show", "swift-amber"],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        fake.shows,
        [ShowQuery {
            project: Some("p".to_string()),
            harp_ids: vec!["swift-amber".to_string()],
        }]
    );
    assert_eq!(
        ran.out,
        "[ ] swift-amber  Deferred\n    tags: a, b\n    trigger: the release\n\nShip it\nwith every line\n"
    );
    assert_eq!(
        ran.said(),
        "taskloom: project /work/tree (jolly-mute-magma), resolved from --project\n"
    );
}

// Each note after the text, a blank line before it: its id, who added it
// and when, and who last edited it and when; then its whole text. A task
// with no notes prints none (above).
#[test]
fn test_show_in_text_prints_each_note_after_the_text_with_its_author_and_edit() {
    let mut fake = Fake {
        details: details(Reach::Project(project()), vec![noted_task()]),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["tasks", "show", "swift-amber"]);
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        ran.out,
        "[ ] swift-amber  To Do\n\nShip it\n\n\
         note 1 by calm-otter at 2026-06-10T02:35:21Z, edited by brisk-heron at 2026-06-10T02:35:23Z\n\
         Checked the lock file\n\n\
         note 3 at 2026-06-10T02:35:22Z\n\
         And the cache\nand the index\n"
    );
}

#[test]
fn test_show_in_json_carries_the_notes_and_a_listing_does_not() {
    let mut fake = Fake {
        details: details(Reach::Project(project()), vec![noted_task()]),
        listing: Some(Ok(listing_in(
            Reach::Project(project()),
            vec![noted_task()],
        ))),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, false, &["tasks", "show", "swift-amber"]);
    let shown = ran.value();
    assert_eq!(
        shown[0]["notes"][0],
        serde_json::json!({
            "id": 1,
            "text": "Checked the lock file",
            "origin_session": "calm-otter",
            "created_at": "2026-06-10T02:35:21Z",
            "edited_at": "2026-06-10T02:35:23Z",
            "edited_session": "brisk-heron",
        })
    );
    assert_eq!(shown[0]["project_id"], "jolly-mute-magma");
    let ran = run_on(&mut fake, false, &["tasks", "list"]);
    let listed = ran.value();
    assert!(listed[0].get("notes").is_none(), "{listed}");
}

#[test]
fn test_show_answers_an_array_for_one_id_and_for_several() {
    let mut fake = Fake {
        details: details(
            Reach::Project(project()),
            vec![shapes::task("swift-amber", "To Do")],
        ),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, false, &["tasks", "show", "swift-amber"]);
    let json = ran.value();
    assert_eq!(json.as_array().map(Vec::len), Some(1));
    assert_eq!(json[0]["harp_id"], "swift-amber");
    assert_eq!(json[0]["project_id"], "jolly-mute-magma");
    fake.details = details(
        Reach::Project(project()),
        vec![
            shapes::task("swift-amber", "To Do"),
            shapes::task("calm-otter", "To Do"),
        ],
    );
    let ran = run_on(
        &mut fake,
        false,
        &["tasks", "show", "swift-amber", "calm-otter"],
    );
    let json = ran.values();
    assert_eq!(json[1]["harp_id"], "calm-otter");
}

#[test]
fn test_show_across_projects_heads_each_task_with_its_project() {
    let every = Reach::Every {
        projects: 1,
        fallback: None,
    };
    let mut fake = Fake {
        details: details(
            every,
            vec![
                shapes::task("swift-amber", "To Do"),
                shapes::task("calm-otter", "Done"),
            ],
        ),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &["tasks", "show", "swift-amber", "calm-otter"],
    );
    assert_eq!(
        ran.out,
        "project: /work/tree (jolly-mute-magma)\n[ ] swift-amber  To Do\n\nShip it\n\n\
         project: /work/tree (jolly-mute-magma)\n[ ] calm-otter  Done\n\nShip it\n"
    );
    assert_eq!(ran.said(), "");
}

#[test]
fn test_show_needs_an_id_and_says_which_were_not_found() {
    let ran = run_on(&mut Fake::default(), true, &["tasks", "show"]);
    assert_eq!(ran.code, 48);
    let mut fake = Fake {
        details: Some(Err(AppError::NotFound {
            harp_ids: vec!["nope".to_string()],
        })),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["tasks", "show", "nope"]);
    assert_eq!(ran.code, 48);
    assert_eq!(ran.out, "");
    assert_eq!(
        ran.said(),
        "taskloom: no task holds this harp id: \"nope\" (see `taskloom tasks list`)\n"
    );
}

// ------------------------------------------------------------ summary

fn summary(reach: Reach) -> Option<Result<Summary, AppError>> {
    let rows = listing_in(
        reach.clone(),
        vec![shapes::task("swift-amber", "In Progress")],
    )
    .rows;
    Some(Ok(Summary {
        reach,
        counts: [("To Do".to_string(), 2), ("In Progress".to_string(), 1)]
            .into_iter()
            .collect(),
        in_progress: rows,
    }))
}

#[test]
fn test_summary_counts_each_status_then_names_those_in_progress() {
    let mut fake = Fake {
        summary: summary(Reach::Project(project())),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["--project", "p", "tasks", "summary"]);
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        fake.summed,
        [Scope {
            project: Some("p".to_string()),
        }]
    );
    assert_eq!(
        ran.out,
        "In Progress\t1\nTo Do\t2\n\nIn-progress: swift-amber\n"
    );
    assert_eq!(
        ran.said(),
        "taskloom: project /work/tree (jolly-mute-magma), resolved from --project\n"
    );
    let ran = run_on(&mut fake, false, &["tasks", "summary"]);
    assert_eq!(
        ran.value(),
        serde_json::json!({
            "counts": {"In Progress": 1, "To Do": 2},
            "in_progress": [
                {"harp_id": "swift-amber", "project": "/work/tree (jolly-mute-magma)"}
            ],
        })
    );
    assert_eq!(ran.envelopes()[0]["type"], "taskloom.cli.v1.Summary");
}

#[test]
fn test_summary_across_projects_names_each_task_with_its_project() {
    let mut fake = Fake {
        summary: summary(Reach::Every {
            projects: 2,
            fallback: None,
        }),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["tasks", "summary"]);
    assert_eq!(
        ran.out,
        "Projects: 2 (every project)\n\nIn Progress\t1\nTo Do\t2\n\n\
         In-progress: swift-amber (/work/tree (jolly-mute-magma))\n"
    );
    let quiet = Summary {
        reach: Reach::NoProject,
        counts: Default::default(),
        in_progress: Vec::new(),
    };
    fake.summary = Some(Ok(quiet));
    let ran = run_on(&mut fake, true, &["tasks", "summary"]);
    assert_eq!(ran.out, "");
    assert_eq!(
        ran.said(),
        "taskloom: no project here yet: nothing to list\n"
    );
    let ran = run_on(&mut fake, false, &["tasks", "summary"]);
    assert_eq!(
        ran.value(),
        serde_json::json!({"counts": {}, "in_progress": []})
    );
}

// ------------------------------------------------------------ statuses

fn statuses(reach: Reach, names: &[&str]) -> Option<Result<Statuses, AppError>> {
    Some(Ok(Statuses {
        reach,
        statuses: names
            .iter()
            .enumerate()
            .map(|(order, name)| StatusInfo::of(name, order))
            .collect(),
    }))
}

#[test]
fn test_statuses_are_a_line_each_or_gos_array() {
    let names = ["In Progress", "Deferred", "Done", "Blocked"];
    let mut fake = Fake {
        statuses: statuses(Reach::NoProject, &names),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &["--project", "p", "manage", "schema", "statuses", "list"],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        fake.taxonomies,
        [Scope {
            project: Some("p".to_string()),
        }]
    );
    assert_eq!(
        ran.out,
        "0\tIn Progress\n1\tDeferred\trequires-trigger\n2\tDone\tterminal\n3\tBlocked\trequires-trigger\n"
    );
    assert_eq!(ran.said(), "", "no project: the defaults, nothing to say");
    let ran = run_on(&mut fake, false, &["manage", "schema", "statuses", "list"]);
    let json = ran.values();
    assert_eq!(
        json[1],
        serde_json::json!({"name": "Deferred", "order": 1, "terminal": false, "requires_trigger": true})
    );
    let keys: Vec<&String> = json[0].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["name", "order", "requires_trigger", "terminal"]);
}

#[test]
fn test_statuses_read_across_projects_for_want_of_one_say_so() {
    let every = Reach::Every {
        projects: 1,
        fallback: Some("/tmp/x".to_string()),
    };
    let mut fake = Fake {
        statuses: statuses(every, &["To Do"]),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["manage", "schema", "statuses", "list"]);
    assert!(
        ran.said().starts_with("taskloom: no project here: /tmp/x"),
        "{}",
        ran.said()
    );
    fake.statuses = statuses(Reach::Project(project()), &["To Do"]);
    let ran = run_on(&mut fake, true, &["manage", "schema", "statuses", "list"]);
    assert_eq!(
        ran.said(),
        "taskloom: project /work/tree (jolly-mute-magma), resolved from the working directory\n"
    );
}

// The virtual tags are the same in every project: listed with no store read.
#[test]
fn test_the_virtual_tags_are_listed_with_their_types_and_meanings() {
    let mut fake = Fake::default();
    let ran = run_on(&mut fake, true, &["manage", "schema", "virtual", "list"]);
    assert_eq!(ran.code, 0, "{}", ran.said());
    let lines: Vec<Vec<&str>> = ran.out.lines().map(|l| l.split('\t').collect()).collect();
    assert_eq!(lines.len(), tasks_application::VIRTUAL_TAGS.len());
    assert_eq!(lines[0][..2], ["taskloom:deferred", "duration"]);
    assert!(lines[0][2].starts_with("time since the task was deferred"));
    assert!(lines
        .iter()
        .any(|l| l[..2] == ["taskloom:has-trigger", "flag"]));
    assert!(lines.iter().any(|l| l[..2] == ["taskloom:status", "text"]));
    let ran = run_on(&mut fake, false, &["manage", "schema", "virtual", "list"]);
    let json = ran.values();
    assert_eq!(json.len(), lines.len());
    assert_eq!(json[3]["tag"], "taskloom:status");
    assert_eq!(json[3]["name"], "status");
    assert_eq!(json[3]["type"], "text");
    assert!(json[3]["meaning"].as_str().unwrap().contains("status name"));
    let keys: Vec<&String> = json[0].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["meaning", "name", "tag", "type"]);
}

// ------------------------------------------------------------ tags

fn vocabulary(
    reach: Reach,
    counts: &[(&str, usize, usize)],
) -> Option<Result<Vocabulary, AppError>> {
    Some(Ok(Vocabulary {
        reach,
        tags: counts
            .iter()
            .map(|&(t, active, total)| TagCount {
                tag: tasks_application::parse_tag(t).unwrap().unwrap(),
                active,
                total,
            })
            .collect(),
    }))
}

#[test]
fn test_tags_passes_its_filters_and_aligns_its_counts() {
    let mut fake = Fake {
        vocabulary: vocabulary(
            Reach::Project(project()),
            &[("docs", 1, 2), ("triage:kind=chore", 10, 120)],
        ),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &[
            "--project",
            "p",
            "manage",
            "schema",
            "tags",
            "list",
            "--status",
            "@open,Done",
            "--term",
            "ship",
            "--tag-query",
            "x",
            "--config-set",
            "tag_schema=x",
        ],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        fake.counts,
        [ListQuery {
            project: Some("p".to_string()),
            statuses: vec!["@open".to_string(), "Done".to_string()],
            tag_query: Some("x".to_string()),
            term: Some("ship".to_string()),
            ..ListQuery::default()
        }]
    );
    assert_eq!(
        ran.out,
        "Project: /work/tree (jolly-mute-magma)\n\n\
         docs                 1 active    2 total\n\
         triage:kind=chore   10 active  120 total\n"
    );
    let ran = run_on(&mut fake, false, &["manage", "schema", "tags", "list"]);
    let json = ran.values();
    assert_eq!(
        json[1],
        serde_json::json!({"tag": "triage:kind=chore", "active": 10, "total": 120})
    );
}

#[test]
fn test_tags_with_none_in_use_says_how_to_apply_one() {
    let mut fake = Fake {
        vocabulary: vocabulary(Reach::NoProject, &[]),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["manage", "schema", "tags", "list"]);
    assert_eq!(
        ran.out,
        "(no tags in use \u{2014} apply one with `taskloom tag <harp-id> --add <tag>`)\n"
    );
    assert_eq!(
        ran.said(),
        "taskloom: no project here yet: nothing to list\n"
    );
    assert_eq!(
        run_on(&mut fake, false, &["manage", "schema", "tags", "list"]).values(),
        Vec::<serde_json::Value>::new(),
        "an empty list, not an omitted field"
    );
    fake.vocabulary = vocabulary(
        Reach::Every {
            projects: 3,
            fallback: None,
        },
        &[],
    );
    let ran = run_on(&mut fake, true, &["manage", "schema", "tags", "list"]);
    assert!(
        ran.out
            .starts_with("Projects: 3 (every project)\n\n(no tags"),
        "{}",
        ran.out
    );
}

// ------------------------------------------------------------ lint

fn lint_report(reach: Reach, checked: usize, found: usize) -> Option<Result<LintReport, AppError>> {
    let violation = |harp: &str| Violation {
        project: Some("jolly-mute-magma".to_string()),
        harp_id: harp.to_string(),
        finding: Finding::Rule {
            rule: "not-in-enum".to_string(),
            tags: "area:x=c".to_string(),
            args: "allowed=a, allowed=b".to_string(),
        },
    };
    Some(Ok(LintReport {
        reach,
        violations: ["swift-amber", "calm-otter"][..found]
            .iter()
            .map(|h| violation(h))
            .collect(),
        checked_targets: checked,
    }))
}

#[test]
fn test_lint_says_each_violation_and_exits_49_for_any() {
    let mut fake = Fake {
        report_of_lint: lint_report(Reach::Project(project()), 3, 2),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &[
            "--project",
            "p",
            "tasks",
            "check",
            "--config-set",
            "tag_schema=x",
        ],
    );
    assert_eq!(ran.code, 49);
    assert_eq!(
        fake.linted,
        [Scope {
            project: Some("p".to_string()),
        }]
    );
    assert_eq!(
        ran.out,
        "swift-amber: area:x=c: not-in-enum (allowed=a, allowed=b)\n\
         calm-otter: area:x=c: not-in-enum (allowed=a, allowed=b)\n"
    );
    assert_eq!(ran.said(), "taskloom: project /work/tree (jolly-mute-magma), resolved from --project\ntaskloom: 2 tag-standard violations found\n");
    let ran = run_on(&mut fake, false, &["tasks", "check"]);
    assert_eq!(ran.code, 49);
    let one = ran.answered_failure();
    assert_eq!(one["error"]["code"], code!("lint-violations"));
    assert_eq!(one["error"]["ext"]["args"]["count"], 2);
    let json = one["value"].clone();
    assert_eq!(json["checked_targets"], 3);
    let first = &json["violations"][0];
    assert_eq!(first["harp_id"], "swift-amber");
    assert_eq!(first["project_id"], "jolly-mute-magma");
    assert_eq!(
        first["reason"],
        "area:x=c: not-in-enum (allowed=a, allowed=b)"
    );
    let rule = tasks_application::Finding::Rule {
        rule: String::new(),
        tags: String::new(),
        args: String::new(),
    };
    assert_eq!(first["finding"]["code"], rule.code());
    assert_eq!(first["finding"]["ext"]["args"]["rule"], "not-in-enum");
}

#[test]
fn test_lint_across_projects_names_each_violations_project() {
    let every = Reach::Every {
        projects: 2,
        fallback: None,
    };
    let mut fake = Fake {
        report_of_lint: lint_report(every, 3, 1),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["tasks", "check"]);
    assert_eq!(
        ran.out,
        "swift-amber (jolly-mute-magma): area:x=c: not-in-enum (allowed=a, allowed=b)\n"
    );
}

#[test]
fn test_a_clean_lint_exits_0_and_one_that_checked_nothing_exits_48() {
    let mut fake = Fake {
        report_of_lint: lint_report(Reach::Project(project()), 3, 0),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["tasks", "check"]);
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(ran.out, "no tag-standard violations found\n");
    assert_eq!(
        ran.said(),
        "taskloom: project /work/tree (jolly-mute-magma), resolved from the working directory\n"
    );
    let ran = run_on(&mut fake, false, &["tasks", "check"]);
    assert_eq!(
        ran.value(),
        serde_json::json!({"violations": [], "checked_targets": 3})
    );
    fake.report_of_lint = lint_report(Reach::Project(project()), 0, 0);
    let ran = run_on(&mut fake, false, &["tasks", "check"]);
    assert_eq!(ran.code, 48);
    let one = ran.answered_failure();
    assert_eq!(one["error"]["code"], code!("lint-checked-nothing"));
    let ran = run_on(&mut fake, true, &["tasks", "check"]);
    assert_eq!(ran.code, 48);
    assert_eq!(
        ran.out,
        "0 targets checked: the tag schema declares no enum or range for the check to run on\n"
    );
    assert!(
        ran.said().contains("the check found no target"),
        "{}",
        ran.said()
    );
    fake.report_of_lint = lint_report(Reach::Project(project()), 0, 1);
    let ran = run_on(&mut fake, true, &["tasks", "check"]);
    assert!(ran.out.starts_with("0 targets checked"), "{}", ran.out);
    assert!(
        ran.out.contains("swift-amber: area:x=c"),
        "both: {}",
        ran.out
    );
    assert!(
        ran.said().contains("the check found no target"),
        "{}",
        ran.said()
    );
}

// ------------------------------------------------------------ list

fn listing(tasks: Vec<Task>) -> Option<Result<Listing, AppError>> {
    Some(Ok(listing_in(Reach::Project(project()), tasks)))
}

/// A listing of `tasks`, all in [`project`], as reached by `reach`.
fn listing_in(reach: Reach, tasks: Vec<Task>) -> Listing {
    Listing {
        reach,
        rows: tasks
            .into_iter()
            .map(|task| Row {
                project: project(),
                task,
            })
            .collect(),
        shown: tasks_application::Shown::default(),
        hidden: Hidden::default(),
        searched: false,
        omitted: 0,
        priorities: None,
        now: tasks_application::Timestamp::default(),
        priority_notes: Vec::new(),
    }
}

#[test]
fn test_list_passes_its_filters() {
    let mut fake = Fake {
        listing: listing(Vec::new()),
        ..Fake::default()
    };
    run_on(
        &mut fake,
        true,
        &[
            "--project",
            "p",
            "tasks",
            "list",
            "--status",
            "Done,To Do",
            "--status",
            "Deferred",
            "--all",
            "--tag-query",
            "urgent/not",
            "--term",
            "docs",
            "--sort",
            "priority",
            "--limit",
            "5",
            "--compact",
        ],
    );
    assert_eq!(
        fake.listed,
        [ListQuery {
            project: Some("p".to_string()),
            statuses: vec![
                "Done".to_string(),
                "To Do".to_string(),
                "Deferred".to_string()
            ],
            all: true,
            tag_query: Some("urgent/not".to_string()),
            term: Some("docs".to_string()),
            limit: Some(5),
            sort: Some("priority".to_string()),
        }]
    );
    let mut fake = Fake {
        listing: listing(Vec::new()),
        ..Fake::default()
    };
    run_on(&mut fake, true, &["tasks", "list"]);
    assert_eq!(fake.listed, [ListQuery::default()]);
}

// A filter given empty is given: passed on as given, for the use case to
// refuse, never read as the filter left out.
#[cfg(feature = "purge")]
#[test]
fn test_list_tags_and_prune_pass_a_filter_given_empty_on_as_given() {
    let mut fake = Fake {
        listing: listing(Vec::new()),
        vocabulary: vocabulary(Reach::NoProject, &[]),
        pruning: Some(Ok(pruning(true, &[]))),
        ..Fake::default()
    };
    run_on(
        &mut fake,
        true,
        &[
            "tasks",
            "list",
            "--term",
            "",
            "--tag-query",
            "",
            "--sort",
            "",
        ],
    );
    let given = Some(String::new());
    assert_eq!(fake.listed[0].term, given);
    assert_eq!(fake.listed[0].tag_query, given);
    assert_eq!(fake.listed[0].sort, given);
    run_on(
        &mut fake,
        true,
        &[
            "manage",
            "schema",
            "tags",
            "list",
            "--term",
            "",
            "--tag-query",
            "",
        ],
    );
    assert_eq!(fake.counts[0].term, given);
    assert_eq!(fake.counts[0].tag_query, given);
    run_on(
        &mut fake,
        true,
        &["tasks", "prune", "--tag-query", "", "--yes"],
    );
    assert_eq!(fake.prunes[0].tag_query, given);
}

// A limit of 0 is given: passed on as given, for the use case to refuse as
// blank, never read as no limit (which is the limit left out); the help
// says so.
#[test]
fn test_list_passes_a_limit_of_zero_on_as_given() {
    let mut fake = Fake {
        listing: listing(Vec::new()),
        ..Fake::default()
    };
    run_on(&mut fake, true, &["tasks", "list", "--limit", "0"]);
    assert_eq!(fake.listed[0].limit, Some(0));
    let help = run_on(&mut Fake::default(), true, &["tasks", "list", "--help"]);
    assert!(
        help.out.contains("leave it out for no limit; 0 is refused"),
        "{}",
        help.out
    );
}

#[test]
fn test_list_as_text_names_the_project_then_the_table() {
    let mut fake = Fake {
        listing: listing(vec![shapes::task("swift-amber", "To Do")]),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["tasks", "list"]);
    assert_eq!(ran.code, 0);
    assert_eq!(
        ran.out,
        "Project: /work/tree (jolly-mute-magma)\n\n[ ] swift-amber  To Do        Ship it\n"
    );
    assert_eq!(
        ran.said(),
        "taskloom: project /work/tree (jolly-mute-magma), resolved from the working directory\n"
    );
}

#[test]
fn test_list_as_json_is_an_array_of_tasks() {
    let mut fake = Fake {
        listing: listing(vec![
            shapes::task("swift-amber", "To Do"),
            shapes::task("calm-otter", "To Do"),
        ]),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, false, &["tasks", "list"]);
    let value = ran.values();
    assert_eq!(value.len(), 2);
    assert_eq!(value[1]["harp_id"], "calm-otter");
}

#[test]
fn test_list_where_there_is_no_project_says_so_and_lists_nothing() {
    for (terminal, shown) in [(true, "(no tasks)\n"), (false, "")] {
        let mut fake = Fake {
            listing: Some(Ok(listing_in(Reach::NoProject, Vec::new()))),
            ..Fake::default()
        };
        let ran = run_on(&mut fake, terminal, &["tasks", "list"]);
        assert_eq!(ran.code, 0);
        match terminal {
            true => assert_eq!(ran.out, shown),
            false => assert_eq!(ran.values(), Vec::<serde_json::Value>::new()),
        }
        assert_eq!(
            ran.said(),
            "taskloom: no project here yet: nothing to list\n"
        );
    }
}

#[test]
fn test_list_across_projects_is_headed_by_their_count_and_each_project() {
    let every = Reach::Every {
        projects: 2,
        fallback: None,
    };
    let mut fake = Fake {
        listing: Some(Ok(listing_in(
            every,
            vec![shapes::task("swift-amber", "To Do")],
        ))),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["tasks", "list"]);
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        ran.out,
        "Projects: 2 (every project)\n\n\
         Project: /work/tree (jolly-mute-magma)\n\
         [ ] swift-amber  To Do        Ship it\n\n"
    );
    assert_eq!(ran.said(), "", "a read of every project says nothing");
    let ran = run_on(&mut fake, false, &["tasks", "list"]);
    let rows = ran.values();
    assert_eq!(rows[0]["harp_id"], "swift-amber");
    assert_eq!(rows[0]["created_at"], "1970-01-01T00:00:00Z");
    assert_eq!(rows[0]["project_id"], "jolly-mute-magma");
    assert_eq!(rows[0]["project_dir"], "/work/tree");
}

#[test]
fn test_list_across_projects_for_want_of_one_says_why_on_stderr() {
    let every = Reach::Every {
        projects: 0,
        fallback: Some("/tmp/x".to_string()),
    };
    let mut fake = Fake {
        listing: Some(Ok(listing_in(every, Vec::new()))),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["tasks", "list"]);
    assert_eq!(ran.out, "Projects: 0 (every project)\n\n(no tasks)\n");
    assert!(
        ran.said()
            .starts_with("taskloom: no project here: /tmp/x is in no git repository"),
        "{}",
        ran.said()
    );
}

#[test]
fn test_list_compact_is_each_tasks_headline_in_json() {
    let mut task = shapes::task("swift-amber", "Done");
    task.checked = true;
    task.text = "First line\nmore".to_string();
    task.tags = vec![tag("a")];
    let mut fake = Fake {
        listing: Some(Ok(listing_in(Reach::Project(project()), vec![task]))),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, false, &["tasks", "list", "--compact"]);
    assert_eq!(
        ran.value(),
        serde_json::json!([{
            "harp_id": "swift-amber",
            "status": "Done",
            "checked": true,
            "tags": ["a"],
            "headline": "First line",
        }])
    );
    fake.listing = Some(Ok(listing_in(
        Reach::Every {
            projects: 1,
            fallback: None,
        },
        vec![shapes::task("calm-otter", "To Do")],
    )));
    let ran = run_on(&mut fake, false, &["tasks", "list", "--compact"]);
    let rows = ran.values();
    let keys: Vec<&String> = rows[0].as_object().unwrap().keys().collect();
    assert_eq!(
        keys,
        [
            "checked",
            "harp_id",
            "headline",
            "project_dir",
            "project_id",
            "status",
            "tags"
        ],
        "the compact row and its project"
    );
    let ran = run_on(&mut fake, true, &["tasks", "list", "--compact"]);
    assert!(
        ran.out.contains("[ ] calm-otter"),
        "text ignores it: {}",
        ran.out
    );
}

#[test]
fn test_list_warns_on_stderr_when_its_priority_ranking_means_little() {
    let mut sorted = listing_in(Reach::Project(project()), Vec::new());
    sorted.priorities = Some(Vec::new());
    sorted.priority_notes = vec![PriorityNote {
        project: Some("p".to_string()),
        warning: PriorityWarning::AllTied { scored: 0, live: 2 },
    }];
    sorted.omitted = 4;
    let mut fake = Fake {
        listing: Some(Ok(sorted)),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["tasks", "list", "--sort", "priority"]);
    assert_eq!(
        ran.said(),
        "taskloom: project /work/tree (jolly-mute-magma), resolved from the working directory\n\
         taskloom: project p: --sort priority is meaningless here: every active task ties at the same raw priority score (only 0 of 2 active tasks carry a tag any priority_fn/decay_fn formula actually reads) \u{2014} the ranking reflects nothing\n\
         taskloom: 4 more tasks omitted by --limit: raise or drop it to see them (summary's counts are unaffected)\n"
    );
}

#[test]
fn test_list_says_on_stderr_what_a_search_hid_and_a_limit_left_out() {
    let mut searched = listing_in(Reach::Project(project()), Vec::new());
    searched.searched = true;
    searched.hidden = Hidden {
        completed: 2,
        deferred: 1,
    };
    searched.omitted = 4;
    let mut fake = Fake {
        listing: Some(Ok(searched.clone())),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["tasks", "list", "--term", "x"]);
    assert_eq!(
        ran.said(),
        "taskloom: project /work/tree (jolly-mute-magma), resolved from the working directory\n\
         taskloom: 3 more matching tasks hidden by the default view (2 completed, 1 deferred): add --all to include them\n\
         taskloom: 4 more tasks omitted by --limit: raise or drop it to see them (summary's counts are unaffected)\n"
    );
    searched.searched = false;
    searched.omitted = 0;
    fake.listing = Some(Ok(searched.clone()));
    let ran = run_on(&mut fake, true, &["tasks", "list"]);
    assert_eq!(
        ran.said(),
        "taskloom: project /work/tree (jolly-mute-magma), resolved from the working directory\n",
        "an unsearched listing hides by design"
    );
    searched.searched = true;
    searched.hidden = Hidden::default();
    fake.listing = Some(Ok(searched));
    let ran = run_on(&mut fake, true, &["tasks", "list", "--term", "x"]);
    assert_eq!(
        ran.said(),
        "taskloom: project /work/tree (jolly-mute-magma), resolved from the working directory\n",
        "a search that hid nothing says only the project"
    );
}

#[test]
fn test_a_failed_list_exits_32() {
    let mut fake = Fake {
        listing: Some(Err(AppError::HarpsExhausted { attempts: 1 })),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["tasks", "list"]);
    assert_eq!(ran.code, 32);
    assert!(ran.said().starts_with("taskloom: "), "{}", ran.said());
}

// ------------------------------------------------------------ usage

#[test]
fn test_help_is_written_to_stdout_and_exits_0() {
    let ran = run_on(&mut Fake::default(), true, &["--help"]);
    assert_eq!(ran.code, 0);
    assert!(ran.out.contains("Usage: taskloom"), "{}", ran.out);
    assert_eq!(ran.said(), "");
}

#[test]
fn test_an_unknown_command_is_a_usage_error_exiting_48() {
    let ran = run_on(&mut Fake::default(), true, &["frobnicate"]);
    assert_eq!(ran.code, 48);
    assert_eq!(ran.out, "");
    assert!(ran.said().contains("frobnicate"), "{}", ran.said());
}

#[test]
fn test_a_usage_error_in_text_is_clap_s_own_words_with_its_usage_block() {
    let ran = run_on(&mut Fake::default(), true, &["tasks", "list", "--nope"]);
    assert_eq!(ran.code, 48);
    assert_eq!(ran.out, "");
    assert!(ran.said().contains("--nope"), "{}", ran.said());
    assert!(ran.said().contains("Usage:"), "{}", ran.said());
}

// ------------------------------------------------------------ output

/// A writer that refuses everything.
struct Broken;

impl Write for Broken {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::new(
            std::io::ErrorKind::BrokenPipe,
            "closed",
        ))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn test_output_that_cannot_be_written_fails_with_why() {
    let context = Context {
        stdout_is_terminal: true,
        ..Context::default()
    };
    for args in [
        &["taskloom", "tasks", "add", "x"][..],
        &["taskloom", "tasks", "list"][..],
    ] {
        let mut fake = Fake {
            written: written(shapes::task("swift-amber", "To Do")),
            listing: listing(Vec::new()),
            ..Fake::default()
        };
        let mut err = Vec::new();
        let (command, globals) = parsed(args);
        let code = run_with(&mut fake, |use_cases| {
            ready(run(
                command,
                globals,
                &context,
                &catalog(),
                use_cases,
                &mut Broken,
                &mut err,
            ))
        });
        assert_eq!(code.code(false), 32);
        assert_eq!(
            String::from_utf8(err).unwrap().lines().last(),
            Some("taskloom: cannot write the output: closed"),
            "{args:?}"
        );
    }
    let mut fake = Fake {
        listing: listing(Vec::new()),
        ..Fake::default()
    };
    let mut err = Vec::new();
    let (command, globals) = parsed(&["taskloom", "--format", "json", "tasks", "list"]);
    let code = run_with(&mut fake, |use_cases| {
        ready(run(
            command,
            globals,
            &context,
            &catalog(),
            use_cases,
            &mut Broken,
            &mut err,
        ))
    });
    assert_eq!(code.code(false), 32);
    // The envelope would go where the answer could not.
    assert!(err.is_empty());
}

// ------------------------------------------------------------ errors

#[test]
fn test_a_text_error_is_its_catalog_message_not_its_english() {
    let mut fake = Fake {
        written: Some(Err(tasks_application::no_task_sample())),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["tasks", "add", "x"]);
    assert_eq!(ran.code, 48);
    assert_eq!(ran.said(), "taskloom: there is no such task\n");
}

#[test]
fn test_a_json_error_is_an_envelope_on_stderr_with_its_cause_nested() {
    let mut fake = Fake {
        written: Some(Err(AppError::GaveUp {
            attempts: 10,
            error: Report::new("annals-store-sql-unavailable").arg("ext_err_txt", "locked"),
        })),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, false, &["tasks", "add", "x"]);
    assert_eq!(ran.code, 32);
    assert_eq!(ran.err, "", "everything is on stdout under json");
    let error = ran.error();
    assert_eq!(
        error["code"],
        AppError::GaveUp {
            attempts: 0,
            error: Report::new("")
        }
        .code()
    );
    assert_eq!(
        error["message"],
        "gave up after 10 attempts: annals-store-sql-unavailable ext_err_txt=locked"
    );
    assert_eq!(
        error["ext"]["args"],
        serde_json::json!({
            "attempts": 10,
            "error": {
                "code": "annals-store-sql-unavailable",
                "args": {"ext_err_txt": "locked"},
                // No catalog of this test's knows the store's key: its
                // key and args, never its English.
                "message": "annals-store-sql-unavailable ext_err_txt=locked",
            },
        })
    );
}

#[test]
fn test_a_usage_error_in_json_is_an_envelope() {
    for (terminal, args) in [
        (false, &["frobnicate"][..]),
        (true, &["--format", "json", "frobnicate"][..]),
        (true, &["--format", "json", "frobnicate"][..]),
        (true, &["--format=json", "frobnicate"][..]),
        (
            true,
            &["--format", "json", "--format", "yaml", "tasks", "list"][..],
        ),
    ] {
        let ran = run_on(&mut Fake::default(), terminal, args);
        assert_eq!(ran.code, 48, "{args:?}");
        assert_eq!(ran.err, "", "{args:?}");
        let error = ran.error();
        assert_eq!(error["code"], code!("usage"), "{args:?}");
    }
}

/// Clap's own prose, which a consumer of the envelope must never have to
/// read: its usage block and its pointer to `--help`.
const CLAP_USAGE_MARKERS: [&str; 3] = ["Usage:", "For more information", "--help"];

#[test]
fn test_a_usage_error_in_json_is_a_coded_line_naming_the_argument_with_no_usage_block() {
    for (args, bad) in [
        (
            &["--format", "json", "tasks", "list", "--nope"][..],
            "--nope",
        ),
        (&["--format", "json", "frobnicate"][..], "frobnicate"),
    ] {
        let ran = run_on(&mut Fake::default(), true, args);
        assert_eq!(ran.code, 48, "{args:?}");
        let error = ran.error();
        assert_eq!(error["code"], code!("usage"), "{args:?}");
        let message = error["message"].as_str().expect("a message");
        for marker in CLAP_USAGE_MARKERS {
            assert!(
                !message.contains(marker),
                "{args:?}: the message holds clap's `{marker}`: {message}"
            );
        }
        assert!(!message.starts_with("error: "), "{args:?}: {message}");
        // The bad argument is an arg of its own, and the expected usage
        // another, so a consumer reads them rather than a terminal screen.
        let named = &error["ext"]["args"];
        assert_eq!(named["argument"], bad, "{args:?}: {named}");
        let usage = named["usage"].as_str().unwrap_or_default();
        assert!(usage.contains("taskloom"), "{args:?}: usage arg is {named}");
        assert!(
            named.get("ext_err_txt").is_none(),
            "{args:?}: clap's whole text is still an arg: {named}"
        );
    }
}

#[test]
fn test_a_usage_error_in_text_is_clap_s_own_words() {
    for args in [
        &["frobnicate"][..],
        &["--format", "text", "--json-ish"][..],
        &["--format=text", "frobnicate"][..],
        &["frobnicate", "--", "--format", "json"][..],
        &["frobnicate", "--format"][..],
    ] {
        let ran = run_on(&mut Fake::default(), true, args);
        assert_eq!(ran.code, 48, "{args:?}");
        assert!(
            ran.said().starts_with("error: "),
            "{args:?}: {}",
            ran.said()
        );
    }
}

// ------------------------------------------------------------ import

fn imported(lost: usize) -> ProjectImport {
    ProjectImport {
        project_id: "jolly-mute-magma".to_string(),
        records: 3,
        tasks: 1,
        applied: 3,
        lost: (0..lost)
            .map(|line| tasks_application::Lost {
                line: u32::try_from(line).unwrap(),
                op: "status",
                harp_id: "swift-amber".to_string(),
                text: String::new(),
                why: tasks_application::Why::TaskNotImported,
            })
            .collect(),
        ..ProjectImport::default()
    }
}

fn report(projects: Vec<ProjectImport>) -> Option<Result<ImportReport, AppError>> {
    Some(Ok(ImportReport {
        projects,
        dead_letters: Vec::new(),
    }))
}

/// `args` run as the binary runs them: `manage migrate tasks` mounted beside
/// the task commands, its importer reached only once it is parsed.
fn import_on(importer: &mut FakeImporter, terminal: bool, args: &[&str]) -> Ran {
    let context = Context {
        stdout_is_terminal: terminal,
        ..Context::default()
    };
    ran(&context, args, |line, globals, catalog, out, err| {
        let Line::Manage(Manage::Migrate(Migrate::Tasks)) = line else {
            panic!("not import: {args:?}")
        };
        match globals.format(&context, catalog, out, err) {
            Ok(format) => ready(run_import(
                globals.project,
                format,
                catalog,
                importer,
                out,
                err,
            )),
            Err(exit) => exit,
        }
    })
}

#[test]
fn test_import_imports_every_project_and_says_what_it_did() {
    let mut fake = FakeImporter {
        report: report(vec![imported(0)]),
        ..FakeImporter::default()
    };
    let ran = import_on(&mut fake, true, &["manage", "migrate", "tasks"]);
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(fake.imports, [ImportRequest { project: None }]);
    assert_eq!(
        ran.out,
        "jolly-mute-magma: 3 records, 1 tasks added, 3 records imported\n"
    );
    assert_eq!(ran.said(), "");
}

#[test]
fn test_import_of_one_project_names_it() {
    let mut fake = FakeImporter {
        report: report(vec![imported(0)]),
        ..FakeImporter::default()
    };
    import_on(
        &mut fake,
        true,
        &[
            "manage",
            "migrate",
            "tasks",
            "--project",
            "jolly-mute-magma",
        ],
    );
    assert_eq!(
        fake.imports,
        [ImportRequest {
            project: Some("jolly-mute-magma".to_string())
        }]
    );
}

#[test]
fn test_import_answers_json_off_a_terminal() {
    let mut fake = FakeImporter {
        report: report(vec![imported(0)]),
        ..FakeImporter::default()
    };
    let ran = import_on(&mut fake, false, &["manage", "migrate", "tasks"]);
    let json = ran.value();
    assert_eq!(json["complete"], true);
    assert_eq!(json["projects"][0]["project_id"], "jolly-mute-magma");
}

#[test]
fn test_import_that_left_records_behind_fails_after_saying_which() {
    let mut fake = FakeImporter {
        report: report(vec![imported(2)]),
        ..FakeImporter::default()
    };
    let ran = import_on(&mut fake, true, &["manage", "migrate", "tasks"]);
    assert_eq!(ran.code, 32);
    assert!(ran.out.contains("not imported: line 1"), "{}", ran.out);
    assert_eq!(
        ran.said(),
        "taskloom: not everything was imported: 0 projects stopped, 2 records not imported\n"
    );
}

#[test]
fn test_import_that_stopped_in_a_project_fails() {
    let mut stopped = imported(0);
    stopped.failed = Some(coded_diagnostic::Report::new("x-bad"));
    let mut fake = FakeImporter {
        report: report(vec![stopped, imported(0)]),
        ..FakeImporter::default()
    };
    let ran = import_on(&mut fake, true, &["manage", "migrate", "tasks"]);
    assert_eq!(ran.code, 32);
    assert_eq!(
        ran.said(),
        "taskloom: not everything was imported: 1 projects stopped, 0 records not imported\n"
    );
}

#[test]
fn test_import_that_cannot_start_fails_with_why() {
    let mut fake = FakeImporter {
        report: Some(Err(AppError::NoProject)),
        ..FakeImporter::default()
    };
    let ran = import_on(&mut fake, true, &["manage", "migrate", "tasks"]);
    assert_eq!(ran.code, 48);
    assert_eq!(ran.out, "");
    assert!(
        ran.said().starts_with("taskloom: there is no project"),
        "{}",
        ran.said()
    );
}

// ------------------------------------------------------------ companion

/// The reference loadout document (`fixtures/go/loadout.yaml`, which
/// `scripts/go-companion-fixtures.sh` copies from its source), with the
/// reviewed factual changes applied.
#[path = "../fixtures/reviewed.rs"]
mod reviewed;

#[test]
fn test_version_in_json_is_gos_shape_with_the_lock_protocol() {
    let ran = run_on(
        &mut Fake::default(),
        true,
        &["manage", "version", "--format", "json"],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        ran.value(),
        serde_json::json!({"name": "taskloom", "version": "1.2.3", "lock_protocol": 2})
    );
    assert_eq!(ran.envelopes()[0]["type"], "taskloom.cli.v1.Version");
    assert_eq!(ran.said(), "");
}

#[test]
fn test_version_in_text_is_the_bare_version() {
    let ran = run_on(&mut Fake::default(), true, &["manage", "version"]);
    assert_eq!((ran.code, ran.out.as_str()), (0, "1.2.3\n"));
}

// The VS Code extension probes `--version`: Go's cobra line, the context's
// version, in text whatever the format asked.
#[test]
fn test_the_version_flag_prints_gos_line_with_the_contexts_version() {
    for args in [
        &["--version"][..],
        &["-v"],
        &["--version", "--format", "json"],
    ] {
        let ran = run_on(&mut Fake::default(), false, args);
        assert_eq!(
            (ran.code, ran.out.as_str(), ran.said().as_str()),
            (0, "taskloom version 1.2.3\n", ""),
            "{args:?}"
        );
    }
}

#[test]
fn test_a_version_with_no_lock_protocol_leaves_it_out_as_go_does() {
    let context = Context {
        version: "1.2.3".to_string(),
        ..Context::default()
    };
    let ran = run_in(
        &context,
        &mut Fake::default(),
        &["manage", "version", "--format", "json"],
    );
    let value = ran.value();
    assert_eq!(
        value,
        serde_json::json!({"name": "taskloom", "version": "1.2.3"})
    );
}

#[test]
fn test_the_loadout_is_gos_reviewed_byte_for_byte() {
    let reviewed = reviewed::loadout();
    for args in [&["loadout"][..], &["loadout", "--format", "yaml"]] {
        let ran = run_on(&mut Fake::default(), false, args);
        assert_eq!(ran.code, 0, "{args:?}: {}", ran.said());
        assert!(
            ran.out == reviewed,
            "{args:?}: the loadout differs from Go's, reviewed"
        );
        assert_eq!(ran.said(), "");
    }
}

#[test]
fn test_the_loadout_in_another_format_is_refused_and_prints_nothing() {
    for (args, asked) in [
        (&["loadout", "--format", "json"][..], "json"),
        (&["loadout", "--format", "json"], "json"),
        (&["--format", "text", "loadout"], "text"),
    ] {
        let ran = run_on(&mut Fake::default(), true, args);
        assert_eq!(ran.code, 48, "{args:?}");
        assert_eq!(ran.out, "", "{args:?}");
        assert!(
            ran.said().contains(&format!("not {asked}")),
            "{args:?}: {}",
            ran.said()
        );
    }
}

#[test]
fn test_yaml_is_only_the_loadout_s() {
    for args in [
        &["tasks", "list", "--format", "yaml"][..],
        &["manage", "version", "--format", "yaml"],
    ] {
        let ran = run_on(&mut Fake::default(), true, args);
        assert_eq!(ran.code, 48, "{args:?}");
        assert_eq!(ran.out, "", "{args:?}");
        assert_eq!(
            ran.said(),
            "taskloom: the format yaml is not one of text or json\n",
            "{args:?}"
        );
    }
}

/// What a program reading the JSON sees for a format no command speaks:
/// presentation's code (the owner's move of presentation into
/// angzarr core, decision 36), pinned as the user-visible output it is.
#[test]
fn test_a_format_no_command_speaks_is_presentation_s_code_in_json() {
    let ran = run_on(
        &mut Fake::default(),
        false,
        &["tasks", "list", "--format", "yaml"],
    );
    assert_eq!(ran.code, 48);
    assert_eq!(ran.err, "");
    let error = ran.error();
    assert_eq!(error["code"], "presentation-unknown-format");
    assert_eq!(
        error["ext"]["args"],
        serde_json::json!({"known": "text or json", "value": "yaml"})
    );
    assert_eq!(
        error["message"],
        "the format yaml is not one of text or json"
    );
}

fn tag(key: &str) -> tasks_application::Tag {
    tasks_application::Tag {
        namespace: None,
        key: key.to_string(),
        value: None,
    }
}

// ------------------------------------------------------------ prune

#[cfg(feature = "purge")]
fn pruning(applied: bool, taken: &[&str]) -> Pruning {
    Pruning {
        dead_letters: Vec::new(),
        project: Some(project()),
        statuses: vec!["Done".to_string()],
        before: tasks_application::Timestamp {
            seconds: 1_767_225_600,
            nanos: 0,
        },
        tag_query: None,
        applied,
        pruned: taken
            .iter()
            .map(|harp| tasks_application::Pruned {
                task: shapes::task(harp, "Done"),
                status_set_at: tasks_application::Timestamp::default(),
            })
            .collect(),
        events_removed: 2 * taken.len() as u64,
        tasks_remaining: 1,
        dangling: vec![tasks_application::Dangling {
            harp_id: "keeper".to_string(),
            pruned: "swift-amber".to_string(),
            via: tasks_application::Via::Tag("relates:swift-amber".to_string()),
        }],
        shown: tasks_application::Shown::default(),
    }
}

#[cfg(feature = "purge")]
#[test]
fn test_prune_by_default_reports_done_tasks_older_than_seven_days() {
    let mut fake = Fake {
        pruning: Some(Ok(pruning(false, &[]))),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["tasks", "prune"]);
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        fake.prunes,
        [PruneRequest {
            project: None,
            statuses: vec!["Done".to_string()],
            older_than: "7d".to_string(),
            tag_query: None,
            apply: false,
        }]
    );
    assert_eq!(ran.said(), "", "nothing would be taken: nothing to say");
}

#[cfg(feature = "purge")]
#[test]
fn test_prune_passes_its_flags() {
    let mut fake = Fake {
        pruning: Some(Ok(pruning(true, &["swift-amber"]))),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &[
            "--project",
            "pinned",
            "tasks",
            "prune",
            "--older-than",
            "30d",
            "--status",
            "Done,Archived",
            "--status",
            "To Do",
            "--tag-query",
            "release",
            "--yes",
            "--config-set",
            "tag_schema=x",
        ],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        fake.prunes,
        [PruneRequest {
            project: Some("pinned".to_string()),
            statuses: vec![
                "Done".to_string(),
                "Archived".to_string(),
                "To Do".to_string()
            ],
            older_than: "30d".to_string(),
            tag_query: Some("release".to_string()),
            apply: true,
        }]
    );
    assert_eq!(ran.said(), "", "applied: no preview note");
    assert!(
        ran.out
            .starts_with("Project: /work/tree (jolly-mute-magma)\n"),
        "{}",
        ran.out
    );
}

#[cfg(feature = "purge")]
#[test]
fn test_a_prune_report_that_would_take_something_says_how_to_apply_it() {
    let mut fake = Fake {
        pruning: Some(Ok(pruning(false, &["swift-amber"]))),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &[
            "tasks",
            "prune",
            "--status",
            "To Do",
            "--tag-query",
            "level<=2",
        ],
    );
    assert_eq!(ran.code, 0);
    assert_eq!(
        ran.said(),
        "taskloom: changed nothing: this was a preview; to apply exactly this, run it again \
         with --yes: taskloom tasks prune --older-than 7d --status 'To Do' --tag-query 'level<=2' --yes\n"
    );
}

#[cfg(feature = "purge")]
#[test]
fn test_off_a_terminal_a_prune_is_one_json_document_and_its_notices_are_its_notes() {
    let mut fake = Fake {
        pruning: Some(Ok(pruning(false, &["swift-amber"]))),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, false, &["tasks", "prune"]);
    let value = ran.value();
    assert_eq!(value["pruned"][0]["harp_id"], "swift-amber");
    assert_eq!(
        value["dangling_references"][0]["via"],
        "tag relates:swift-amber"
    );
    assert!(ran.said().contains("changed nothing"), "{}", ran.said());
}

#[cfg(feature = "purge")]
#[test]
fn test_a_prune_where_there_is_no_project_says_so_on_stderr() {
    let mut answer = pruning(false, &[]);
    answer.project = None;
    answer.dangling.clear();
    let mut fake = Fake {
        pruning: Some(Ok(answer)),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["tasks", "prune"]);
    assert_eq!(ran.code, 0);
    assert_eq!(
        ran.said(),
        "taskloom: no project here yet: nothing to prune\n"
    );
    assert_eq!(
        ran.out,
        "Nothing to prune (status Done, last status change before 2026-01-01 00:00 UTC).\n"
    );
}

#[cfg(feature = "purge")]
#[test]
fn test_a_refused_prune_says_why_and_exits_48() {
    let refusal = Report::of(&tasks_application::PruneRefusal::AgeUnreadable {
        age: "soon".to_string(),
    });
    let mut fake = Fake {
        pruning: Some(Err(AppError::Prune(refusal))),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["tasks", "prune", "--older-than", "soon"]);
    assert_eq!(ran.code, 48);
    assert_eq!(ran.out, "");
    assert_eq!(
        ran.said(),
        "taskloom: the age soon is neither an offset (30d, 12w, 720h) nor a date (2026-01-01)\n",
        "the catalog's message"
    );
}

// ------------------------------------------------------------ dead letters

fn dead_letters() -> Vec<tasks_application::DeadLetter> {
    vec![tasks_application::dead_letter_sample("bookkeeping")]
}

const LINE: &str = "taskloom: DEAD_LETTER bookkeeping: ROUTER_REASON_UNHANDLED_HANDLER_ERROR";

// A write's dead letters are said on stderr, after the project, in text; in
// JSON they are notes of the envelope, after the project's, and the task is
// its value as ever.
#[test]
fn test_a_writes_dead_letters_are_said_on_stderr() {
    for terminal in [true, false] {
        let mut written = written(shapes::task("swift-amber", "To Do"));
        if let Some(Ok(w)) = &mut written {
            w.dead_letters = dead_letters();
        }
        let mut fake = Fake {
            written,
            ..Fake::default()
        };
        let ran = run_on(&mut fake, terminal, &["tasks", "add", "Ship it"]);
        assert_eq!(ran.code, 0, "{}", ran.said());
        assert_eq!(
            ran.said(),
            format!("taskloom: project /work/tree (jolly-mute-magma), resolved from the working directory\n{LINE}\n")
        );
        if terminal {
            assert!(!ran.out.contains("DEAD_LETTER"), "{}", ran.out);
        } else {
            assert_eq!(ran.value()["harp_id"], "swift-amber");
        }
    }
}

// A failed write's dead letters are said before its error: on stderr in
// text, as notes of the envelope whose `error` is the failure in JSON.
#[test]
fn test_a_failed_writes_dead_letters_are_said_on_stderr_before_its_error() {
    let failed = AppError::DeadLettered {
        error: Box::new(AppError::NoProject),
        dead_letters: dead_letters(),
    };
    for (terminal, error) in [
        (
            true,
            "taskloom: there is no project here yet, so no task to change\n",
        ),
        (
            false,
            "taskloom: there is no project here yet, so no task to change\n",
        ),
    ] {
        let mut fake = Fake {
            written: Some(Err(failed.clone())),
            ..Fake::default()
        };
        let ran = run_on(
            &mut fake,
            terminal,
            &["tasks", "set", "swift-amber", "--text", "x"],
        );
        assert_eq!(ran.code, 48);
        let said = ran.said();
        let (letter, rest) = said.split_once('\n').unwrap();
        assert_eq!(letter, LINE);
        assert!(rest.contains(error), "{said}");
        assert!(!rest.contains("DEAD_LETTER"), "{said}");
    }
}

#[cfg(feature = "purge")]
#[test]
fn test_a_prunes_dead_letters_are_said_on_stderr() {
    let mut pruning = pruning(false, &[]);
    pruning.dead_letters = dead_letters();
    let mut fake = Fake {
        pruning: Some(Ok(pruning)),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, false, &["tasks", "prune"]);
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(ran.said(), format!("{LINE}\n"));
}

#[test]
fn test_an_imports_dead_letters_are_said_on_stderr() {
    let mut report = report(vec![imported(0)]);
    if let Some(Ok(r)) = &mut report {
        r.dead_letters = dead_letters();
    }
    let mut fake = FakeImporter {
        report,
        ..FakeImporter::default()
    };
    let ran = import_on(&mut fake, true, &["manage", "migrate", "tasks"]);
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(ran.said(), format!("{LINE}\n"));
}

// ------------------------------------------------------------ permit, revoke

fn permitted(permit: &str, changed: bool) -> Option<Result<Permitted, AppError>> {
    Some(Ok(Permitted {
        permit: permit.to_string(),
        changed,
    }))
}

fn change(permit: &str) -> PermitChange {
    PermitChange {
        permit: permit.to_string(),
        ..Default::default()
    }
}

#[test]
fn test_permit_passes_its_permit_on_and_says_what_changed() {
    let mut fake = Fake {
        permitted: permitted("area:cli", true),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &["manage", "schema", "permits", "add", "area:cli"],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(fake.permits, [change("area:cli")]);
    assert_eq!(ran.out, "permitted area:cli\n");
    let mut fake = Fake {
        permitted: permitted("area:cli", false),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &["manage", "schema", "permits", "add", "area:cli"],
    );
    assert_eq!(ran.out, "area:cli was already permitted\n");
    let ran = run_on(
        &mut fake,
        false,
        &["manage", "schema", "permits", "add", "area:cli"],
    );
    let json = ran.value();
    assert_eq!(
        json,
        serde_json::json!({"permit": "area:cli", "changed": false})
    );
}

#[test]
fn test_revoke_passes_its_permit_on_and_says_so() {
    let mut fake = Fake {
        permitted: permitted("area:", true),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &["manage", "schema", "permits", "remove", "area:", "--yes"],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(fake.revokes, [change("area:")]);
    assert!(fake.permits.is_empty());
    assert_eq!(ran.out, "revoked area:\n");
}

// Ruling 4, as a person sees it: the refusal names every task still
// carrying the permit, and the command fails.
#[test]
fn test_a_refused_revoke_names_the_tasks_still_carrying_it() {
    let mut fake = Fake {
        permitted: Some(Err(AppError::PermitInUse {
            permit: "area:cli".to_string(),
            harp_ids: vec!["calm-otter".to_string(), "swift-amber".to_string()],
        })),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &["manage", "schema", "permits", "remove", "area:cli", "--yes"],
    );
    assert_eq!(ran.code, 48);
    assert_eq!(ran.out, "");
    assert_eq!(
        ran.said(),
        "taskloom: area:cli cannot be revoked: these tasks still carry it: \"calm-otter\", \"swift-amber\" (retag them first)\n"
    );
}

// ------------------------------------------------------------ permits

/// A store permitting `area:cli`, `area:mcp`, `relates:` and the flat
/// `urgent`, with two rule targets.
fn listed() -> Option<Result<PermitList, AppError>> {
    Some(Ok(PermitList {
        patterns: ["area:cli", "area:mcp", "relates:*", "urgent"]
            .map(String::from)
            .into(),
        schema_targets: vec!["triage:kind".to_string(), "triage:level".to_string()],
    }))
}

// Ruling 9: a person reads what the store permits, one line a namespace
// (its keys, or that it is open), then the flat tags and the targets the
// store's rules constrain.
#[test]
fn test_permits_lists_the_namespaces_flat_tags_and_schema_targets() {
    let mut fake = Fake {
        permit_list: listed(),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["manage", "schema", "permits", "list"]);
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(fake.permit_lists, 1);
    assert_eq!(
        ran.out,
        "Namespaces:\n  area:     cli, mcp\n  relates:  (open: any key)\nFlat tags: urgent\nConstrained by the store's rules: triage:kind, triage:level\nDerived, never stored or permitted: taskloom: (see `taskloom manage schema virtual list`)\n"
    );
    let mut fake = Fake {
        permit_list: Some(Ok(PermitList {
            patterns: Vec::new(),
            schema_targets: vec!["triage:kind".to_string()],
        })),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["manage", "schema", "permits", "list"]);
    assert_eq!(
        ran.out,
        "Namespaces: (none)\nFlat tags: (none)\nConstrained by the store's rules: triage:kind\nDerived, never stored or permitted: taskloom: (see `taskloom manage schema virtual list`)\n"
    );
}

// In JSON, tasks-presentation's PermitsJson.
#[test]
fn test_permits_in_json_is_the_permits_document() {
    let mut fake = Fake {
        permit_list: listed(),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, false, &["manage", "schema", "permits", "list"]);
    assert_eq!(ran.code, 0, "{}", ran.said());
    let json = ran.value();
    assert_eq!(
        json,
        serde_json::json!({
            "namespaces": [
                {"namespace": "area", "open": false, "keys": ["cli", "mcp"]},
                {"namespace": "relates", "open": true, "keys": []},
            ],
            "tags": ["urgent"],
            "schema_targets": ["triage:kind", "triage:level"],
            "derived_namespaces": ["taskloom"],
        })
    );
}

// ------------------------------------------------------------ schema

/// A target of every facet the schema command reports, and one of
/// formulas alone.
fn declared() -> Option<Result<SchemaSummary, AppError>> {
    Some(Ok(SchemaSummary {
        targets: vec![
            TargetSummary {
                target: "a:x".to_string(),
                scalar: true,
                members: vec!["p".to_string(), "q".to_string()],
                ..TargetSummary::default()
            },
            TargetSummary {
                target: "b:long-name".to_string(),
                ranges: vec!["0.5..2".to_string()],
                kind: "semver".to_string(),
                ..TargetSummary::default()
            },
            TargetSummary {
                target: "c:y".to_string(),
                priority_fn: "{{age_days}} > 1 ? 2 : 1".to_string(),
                decay_fn: "1".to_string(),
                ..TargetSummary::default()
            },
        ],
    }))
}

// The tag rules a write is held to, as a person (or an agent choosing a
// tag) reads them: one line a target, its facets after it, and its
// formulas on lines of their own beneath.
#[test]
fn test_schema_lists_each_target_with_its_facets_and_formulas() {
    let mut fake = Fake {
        schema: declared(),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["manage", "schema", "show"]);
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(fake.schemas, 1);
    assert_eq!(
        ran.out,
        "a:x          scalar; enum: p, q\n\
         b:long-name  range: 0.5 to 2; type: semver\n\
         c:y\n    priority_fn: {{age_days}} > 1 ? 2 : 1\n    decay_fn: 1\n"
    );
}

// `schema` is a group whose default is `show`: both spellings print the
// same.
#[test]
fn test_schema_show_is_what_schema_alone_prints() {
    let mut bare = Fake {
        schema: declared(),
        ..Fake::default()
    };
    let mut shown = Fake {
        schema: declared(),
        ..Fake::default()
    };
    let bare = run_on(&mut bare, true, &["manage", "schema", "show"]);
    let shown = run_on(&mut shown, true, &["manage", "schema", "show"]);
    assert_eq!(shown.code, 0, "{}", shown.err);
    assert_eq!(shown.out, bare.out);
}

// In JSON, one entry a target with every facet it declares, as the
// retired taskloom://tag-schema resource read, and its type: a write is
// held to it.
#[test]
fn test_schema_in_json_is_one_entry_per_target_with_every_facet() {
    let mut fake = Fake {
        schema: declared(),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, false, &["manage", "schema", "show"]);
    assert_eq!(ran.code, 0, "{}", ran.said());
    let json = ran.value();
    assert_eq!(
        json,
        serde_json::json!({"targets": [
            {"target": "a:x", "scalar": true, "enum": ["p", "q"]},
            {"target": "b:long-name", "range": {"min": 0.5, "max": 2}, "type": "semver"},
            {"target": "c:y", "priority_fn": "{{age_days}} > 1 ? 2 : 1", "decay_fn": "1"},
        ]})
    );
}

// Rules declaring no target say so, in text, and are an empty list in
// JSON.
#[test]
fn test_schema_declaring_nothing_says_so() {
    let mut fake = Fake {
        schema: Some(Ok(SchemaSummary::default())),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["manage", "schema", "show"]);
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(ran.out, "No tag rules: the store declares no target.\n");
    let mut fake = Fake {
        schema: Some(Ok(SchemaSummary::default())),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, false, &["manage", "schema", "show"]);
    let json = ran.value();
    assert_eq!(json, serde_json::json!({"targets": []}));
}

// Rules that cannot be read are the command's error, and nothing is
// printed on stdout.
#[test]
fn test_schema_unread_is_an_error() {
    let mut fake = Fake {
        schema: Some(Err(AppError::NoProject)),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["manage", "schema", "show"]);
    assert_eq!(ran.code, 48);
    assert_eq!(ran.out, "");
    assert!(ran.said().starts_with("taskloom: "), "{}", ran.said());
}

// `schema export` prints the store's tags one a line, in tagma's syntax,
// for the --project given: raw under text, and under json the value of one
// envelope: it is what tagma reads, once unwrapped.
#[test]
fn test_schema_export_prints_the_tags_one_a_line() {
    let tags = vec![
        "tagma.keys-per-item:area=1".to_string(),
        r#"tagma.range:"triage:level"=1..5"#.to_string(),
    ];
    let mut fake = Fake {
        exported: Some(Ok(tags.clone())),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &["--project", "p", "manage", "schema", "export"],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        ran.out,
        format!("{}\n{}\n", tags[0], tags[1]),
        "the tags are tagma's to read back: raw under text"
    );
    assert_eq!(fake.schema_reads, [Some("p".to_string())]);
    let mut fake = Fake {
        exported: Some(Ok(tags.clone())),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        false,
        &["manage", "schema", "export", "--format", "json"],
    );
    // Under json the text is the value of ONE envelope, typed: the answer
    // its own reader (tagma, through `declare`) takes `value` from.
    let envelopes = ran.envelopes();
    assert_eq!(envelopes.len(), 1, "one document: {}", ran.out);
    assert_eq!(envelopes[0]["type"], "taskloom.cli.v1.SchemaExport");
    assert_eq!(envelopes[0]["error"], serde_json::Value::Null);
    assert_eq!(envelopes[0]["value"], format!("{}\n{}\n", tags[0], tags[1]));
}

fn finding() -> RuleFinding {
    RuleFinding {
        code: tasks_application::RuleCode::InertFalse,
        tag: tasks_application::RuleTag::parse("tagma.permit:x=false").unwrap(),
        args: vec![("facet".to_string(), "permit".to_string())],
        origin: tasks_application::Origin::Existing,
    }
}

// `schema check` prints tagma's findings and fails on any, as lint fails
// on a violation; a clean check exits 0.
#[test]
fn test_schema_check_prints_tagmas_findings_and_fails_on_any() {
    let mut fake = Fake {
        checked: Some(Ok(vec![finding()])),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["manage", "schema", "check"]);
    assert_eq!(ran.code, 49);
    assert_eq!(ran.out, "inert-false\ttagma.permit:x=false\tfacet=permit\n");
    assert!(
        ran.said()
            .contains("tagma's check of the store's tag rules found 1"),
        "{}",
        ran.said()
    );
    let mut fake = Fake {
        checked: Some(Ok(vec![finding()])),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, false, &["manage", "schema", "check"]);
    let json = ran.answered_failure()["value"].clone();
    assert_eq!(ran.code, 49);
    let one = ran.answered_failure();
    assert_eq!(one["error"]["code"], code!("schema-findings"));
    assert_eq!(
        json,
        serde_json::json!([{
            "code": "inert-false",
            "tag": "tagma.permit:x=false",
            "args": [["facet", "permit"]],
            "origin": "existing",
        }])
    );
    let mut fake = Fake {
        checked: Some(Ok(vec![])),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["manage", "schema", "check"]);
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(ran.out, "The store's tag rules check clean.\n");
}

// `schema import-config` asks the use case once and prints what it left.
#[test]
fn test_schema_import_config_runs_the_import_and_prints_what_it_left() {
    let mut fake = Fake {
        declared: schema_declared(&["tagma.permit:urgent"], true),
        ..Fake::default()
    };
    let ran = run_on(&mut fake, true, &["manage", "migrate", "schema"]);
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(fake.imports_of_config, 1);
    assert_eq!(
        ran.out,
        "declared: the store's tag rules are now\n  tagma.permit:urgent\n"
    );
}

// A write's existing findings are said: on stderr in text, beside the
// task's fields as `warnings` in JSON; a write with none carries no
// `warnings` field.
#[test]
fn test_a_writes_warnings_are_on_stderr_in_text_and_in_the_json_document() {
    let warned = || {
        let mut written = written(shapes::task("swift-amber", "To Do"));
        if let Some(Ok(w)) = written.as_mut() {
            w.warnings = vec![RuleFinding {
                code: tasks_application::RuleCode::TooManyKeys,
                tag: tasks_application::RuleTag::parse("lang:en").unwrap(),
                args: vec![("namespace".to_string(), "lang".to_string())],
                origin: tasks_application::Origin::Existing,
            }];
        }
        written
    };
    let mut fake = Fake {
        written: warned(),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &["tasks", "tag", "add", "swift-amber", "x"],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert!(
        ran.said()
            .contains("warning: lang:en breaks the store's rule too-many-keys (namespace=lang)"),
        "{}",
        ran.said()
    );
    let mut fake = Fake {
        written: warned(),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        false,
        &["tasks", "tag", "add", "swift-amber", "x"],
    );
    let json = ran.value();
    assert_eq!(json["harp_id"], "swift-amber");
    assert_eq!(json["warnings"][0]["code"], "too-many-keys");
    assert_eq!(json["warnings"][0]["origin"], "existing");
    let mut fake = Fake {
        written: written(shapes::task("swift-amber", "To Do")),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        false,
        &["tasks", "tag", "add", "swift-amber", "x"],
    );
    let json = ran.value();
    assert_eq!(json["warnings"], serde_json::json!([]), "{json}");
}

// `--request-id <id>` on every write names the request's key, passed on
// as given (a blank one for the use case to refuse); left out, none. Nothing on the command line mints one.
// `tasks set` sends each of its steps under a key derived from it.
#[test]
fn test_a_write_passes_its_request_id_on_as_given() {
    let mut fake = Fake {
        written: written(shapes::task("swift-amber", "To Do")),
        ..Fake::default()
    };
    for args in [
        &["tasks", "add", "Ship it", "--request-id", "r-1"][..],
        &[
            "tasks",
            "set",
            "swift-amber",
            "--status",
            "Done",
            "--request-id",
            "r-2",
        ],
        &[
            "tasks",
            "tag",
            "add",
            "swift-amber",
            "x",
            "--request-id",
            "r-3",
        ],
        &[
            "tasks",
            "set",
            "swift-amber",
            "--text",
            "New",
            "--request-id",
            "r-4",
        ],
        &["tasks", "add", "Ship it"],
        &["tasks", "set", "swift-amber", "--status", "Done"],
        &["tasks", "tag", "add", "swift-amber", "x"],
        &["tasks", "set", "swift-amber", "--text", "New"],
    ] {
        let ran = run_on(&mut fake, true, args);
        assert_eq!(ran.code, 0, "{args:?}: {}", ran.said());
    }
    let added: Vec<_> = fake.added.iter().map(|t| t.request_id.as_deref()).collect();
    assert_eq!(added, [Some("r-1"), None]);
    let moved: Vec<_> = fake.moved.iter().map(|c| c.request_id.as_deref()).collect();
    assert_eq!(moved, [Some("r-2:status"), None]);
    let tagged: Vec<_> = fake
        .tagged
        .iter()
        .map(|c| c.request_id.as_deref())
        .collect();
    assert_eq!(tagged, [Some("r-3"), None]);
    let edited: Vec<_> = fake.edits.iter().map(|e| e.request_id.as_deref()).collect();
    assert_eq!(edited, [Some("r-4:text"), None]);
    // A blank key is refused before either step is sent.
    let ran = run_on(
        &mut fake,
        true,
        &[
            "tasks",
            "set",
            "swift-amber",
            "--text",
            "New",
            "--status",
            "Done",
            "--request-id",
            " ",
        ],
    );
    assert_eq!(ran.code, 48, "{}", ran.said());
    assert_eq!((fake.edits.len(), fake.moved.len()), (2, 2));
}

// The help says what a request id does, on every write, an add's too.
#[test]
fn test_the_help_says_what_a_request_id_does() {
    for write in [
        &["tasks", "add"][..],
        &["tasks", "set"],
        &["tasks", "tag", "add"],
        &["tasks", "tag", "remove"],
    ] {
        let help = run_on(&mut Fake::default(), true, &[write, &["--help"]].concat());
        assert!(
            help.out
                .contains("resend the same one when retrying it, and a request already applied is not applied again"),
            "{write:?}: {}",
            help.out
        );
    }
    let help = run_on(&mut Fake::default(), true, &["tasks", "add", "--help"]);
    assert!(
        help.out.contains("the task's id derives from it"),
        "{}",
        help.out
    );
    assert!(!help.out.contains("Not yet"), "{}", help.out);
}

// No help teaches a retired tag (the human's ruling of 2026-10-27): urgent
// is retired, priority being derived.
#[test]
fn test_no_help_teaches_the_retired_urgent_tag() {
    for command in [
        &["--help"][..],
        &["tasks", "add", "--help"],
        &["tasks", "tag", "add", "--help"],
        &["tasks", "list", "--help"],
        &["manage", "schema", "tags", "list", "--help"],
        #[cfg(feature = "purge")]
        &["tasks", "prune", "--help"],
        &["manage", "schema", "permits", "add", "--help"],
        &["manage", "schema", "permits", "remove", "--help"],
    ] {
        let help = run_on(&mut Fake::default(), true, command);
        assert!(!help.out.is_empty(), "{command:?}");
        assert!(!help.out.contains("urgent"), "{command:?}: {}", help.out);
    }
}

// ---------------------------------------------- RED: self-hosted schema
//
// red/self-hosted-schema, for the owner's review
// (docs/plans/self-hosted-schema.md): `taskloom manage schema declare` edits the
// store's schema stream; the loadout tells agents never to run it unasked.

fn schema_declared(
    tags: &[&str],
    changed: bool,
) -> Option<Result<tasks_application::Declared, AppError>> {
    Some(Ok(tasks_application::Declared {
        tags: tags.iter().map(|t| t.to_string()).collect(),
        changed,
    }))
}

#[test]
fn test_schema_declare_sends_its_adds_and_removes_as_one_declaration() {
    let mut fake = Fake {
        declared: schema_declared(&["tagma.keys-per-item:lang=1"], true),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        false,
        &[
            "manage",
            "schema",
            "declare",
            "--add",
            "tagma.keys-per-item:lang=1",
            "--remove",
            "tagma.keys-per-item:area=1",
            "--yes",
        ],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        fake.declares,
        [tasks_application::Declaration {
            add: vec!["tagma.keys-per-item:lang=1".to_string()],
            remove: vec!["tagma.keys-per-item:area=1".to_string()],
            ..Default::default()
        }]
    );
    let json = ran.value();
    assert_eq!(
        json,
        serde_json::json!({
            "tags": ["tagma.keys-per-item:lang=1"],
            "changed": true,
            "yes_ignored_by_dry_run": false,
            "would_apply": [],
        })
    );
}

#[test]
fn test_schema_init_previews_by_default_and_names_the_command_that_applies_it() {
    let mut fake = Fake {
        declared: schema_declared(&["tagma.permit:\"area:*\""], true),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        false,
        &[
            "manage", "schema", "init", "--area", "cli", "--area", "my docs",
        ],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        fake.inits,
        [tasks_application::SchemaInit {
            template: tasks_application::Template::General,
            areas: vec!["cli".to_string(), "my docs".to_string()],
            dry_run: true,
        }]
    );
    assert!(
        ran.said().contains(
            "taskloom manage schema init --template general --area cli --area 'my docs' --yes"
        ),
        "{}",
        ran.said()
    );
}

#[test]
fn test_a_schema_declare_preview_prints_the_command_that_applies_it() {
    let mut fake = Fake {
        declared: schema_declared(&["tagma.keys-per-item:lang=1"], true),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        false,
        &[
            "manage",
            "schema",
            "declare",
            "--add",
            "tagma.keys-per-item:lang=1",
            "--remove",
            "my rule",
        ],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert!(
        ran.said().contains(
            "taskloom manage schema declare --add tagma.keys-per-item:lang=1 --remove 'my rule' --yes"
        ),
        "{}",
        ran.said()
    );
}

#[test]
fn test_schema_init_yes_applies_the_template_asked_for() {
    let mut fake = Fake {
        declared: schema_declared(&["tagma.keys-per-item:area=1"], true),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        false,
        &["manage", "schema", "init", "--template", "ctxloom", "--yes"],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        fake.inits,
        [tasks_application::SchemaInit {
            template: tasks_application::Template::Ctxloom,
            areas: Vec::new(),
            dry_run: false,
        }]
    );
    let json = ran.value();
    assert_eq!(
        json,
        serde_json::json!({
            "tags": ["tagma.keys-per-item:area=1"],
            "changed": true,
            "yes_ignored_by_dry_run": false,
            "would_apply": [],
        })
    );
    assert_eq!(ran.said(), "", "an applied init says nothing more");
}

#[test]
fn test_schema_init_dry_run_wins_over_yes_and_says_what_it_would_do() {
    let mut fake = Fake {
        declared: schema_declared(&[], false),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        false,
        &[
            "manage",
            "schema",
            "init",
            "--area",
            "cli",
            "--yes",
            "--dry-run",
        ],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert!(fake.inits[0].dry_run);
    let json = ran.value();
    assert_eq!(json["yes_ignored_by_dry_run"], true);
    assert_eq!(
        json["would_apply"],
        serde_json::json!(["declare the general tag set, area: closed to cli"])
    );
    let mut open = Fake {
        declared: schema_declared(&[], false),
        ..Fake::default()
    };
    let ran = run_on(
        &mut open,
        false,
        &["manage", "schema", "init", "--yes", "--dry-run"],
    );
    let json = ran.value();
    assert_eq!(
        json["would_apply"],
        serde_json::json!(["declare the general tag set, area: open"])
    );
}

#[test]
fn test_schema_init_says_in_text_that_a_preview_changed_nothing_and_an_applied_one_does_not() {
    let answer = || Fake {
        declared: schema_declared(&["tagma.keys-per-item:area=1"], true),
        ..Fake::default()
    };
    let previewed = run_on(&mut answer(), true, &["manage", "schema", "init"]);
    assert_eq!(previewed.code, 0, "{}", previewed.err);
    assert_eq!(
        previewed.out,
        "preview, nothing was changed:\ndeclared: the store's tag rules are now\n  tagma.keys-per-item:area=1\n"
    );
    let applied = run_on(&mut answer(), true, &["manage", "schema", "init", "--yes"]);
    assert_eq!(
        applied.out,
        "declared: the store's tag rules are now\n  tagma.keys-per-item:area=1\n"
    );
}

#[test]
fn test_schema_init_refuses_an_unknown_template_as_a_usage_error() {
    let mut fake = Fake::default();
    let ran = run_on(
        &mut fake,
        false,
        &["manage", "schema", "init", "--template", "nope"],
    );
    assert_eq!(ran.code, 48, "{}", ran.said());
    assert!(fake.inits.is_empty());
}

#[test]
fn test_the_loadout_forbids_agents_every_schema_changing_command_unasked() {
    let loadout = crate::companion::LOADOUT;
    let flowed = loadout.split_whitespace().collect::<Vec<_>>().join(" ");
    for command in [
        "`taskloom manage schema declare`",
        "`taskloom manage schema init`",
        "`taskloom manage schema permits add|remove`",
        "`taskloom manage migrate schema`",
    ] {
        assert!(flowed.contains(command), "{command} not named");
    }
    assert!(
        !loadout.contains("future schema-declaring command"),
        "the command exists now: the loadout names it"
    );
    assert!(loadout.contains("Reading the rules (`taskloom manage schema"));
}

fn never_answers(_: Line, _: Globals, _: &Catalog, _: &mut dyn Write, _: &mut dyn Write) -> Exit {
    unreachable!("the parser answers these")
}

#[test]
fn test_help_and_the_version_exit_0_and_16_under_the_detailed_flag_and_a_usage_error_48() {
    let context = Context::default();
    for (args, plain, detailed) in [
        (&["--version"][..], 0, 16),
        (&["--help"], 0, 16),
        (&["frobnicate"], 48, 48),
        (&["list"], 48, 48),
    ] {
        let mut flagged = args.to_vec();
        flagged.insert(0, "--detailed-exitcode");
        assert_eq!(ran(&context, args, never_answers).code, plain, "{args:?}");
        assert_eq!(
            ran(&context, &flagged, never_answers).code,
            detailed,
            "{flagged:?}"
        );
    }
}

#[test]
fn test_a_detailed_flag_after_the_double_dash_is_no_flag() {
    let context = Context::default();
    let ran = ran(
        &context,
        &["--help", "--", "--detailed-exitcode"],
        never_answers,
    );
    assert_eq!(ran.code, 0);
}

#[test]
fn test_the_detailed_flag_binds_the_statuses_wherever_it_stands() {
    let detailed = |args: &[&str]| {
        let args = args.iter().map(OsString::from);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let Ok((_, statuses)) =
            parse::<Cli>(args, &Context::default(), &catalog(), &mut out, &mut err)
        else {
            panic!("parsed")
        };
        statuses.detailed()
    };
    assert!(detailed(&[
        "taskloom",
        "--detailed-exitcode",
        "tasks",
        "list"
    ]));
    assert!(detailed(&[
        "taskloom",
        "tasks",
        "list",
        "--detailed-exitcode"
    ]));
    assert!(!detailed(&["taskloom", "tasks", "list"]));
}

/// `line`, once as given and once under `--detailed-exitcode`, run against
/// a fake `make`s: the two statuses.
fn statuses_of(make: impl Fn() -> Fake, line: &[&str]) -> (u8, u8) {
    let plain = run_on(&mut make(), false, line).code;
    let mut flagged = vec!["--detailed-exitcode"];
    flagged.extend_from_slice(line);
    (plain, run_on(&mut make(), false, &flagged).code)
}

#[test]
fn test_a_permit_removal_preview_is_would_change_only_when_the_permit_would_go() {
    let fake = |changed| {
        move || Fake {
            permitted: permitted("area:", changed),
            ..Fake::default()
        }
    };
    let remove = ["manage", "schema", "permits", "remove", "area:"];
    let with = |flags: &[&'static str]| -> Vec<&'static str> { [&remove[..], flags].concat() };
    assert_eq!(statuses_of(fake(true), &remove), (0, 17));
    assert_eq!(statuses_of(fake(false), &remove), (0, 16));
    assert_eq!(
        statuses_of(fake(true), &with(&["--yes", "--dry-run"])),
        (0, 17)
    );
    assert_eq!(statuses_of(fake(true), &with(&["--yes"])), (0, 16));
}

#[test]
fn test_a_declaration_preview_is_would_change_only_when_the_rules_would_change() {
    let fake = |changed| {
        move || Fake {
            declared: schema_declared(&["tagma.permit:urgent"], changed),
            ..Fake::default()
        }
    };
    let declare = [
        "manage",
        "schema",
        "declare",
        "--add",
        "tagma.permit:urgent",
    ];
    let with = |flags: &[&'static str]| -> Vec<&'static str> { [&declare[..], flags].concat() };
    assert_eq!(statuses_of(fake(true), &declare), (0, 17));
    assert_eq!(statuses_of(fake(false), &declare), (0, 16));
    assert_eq!(
        statuses_of(fake(true), &with(&["--yes", "--dry-run"])),
        (0, 17)
    );
    assert_eq!(statuses_of(fake(true), &with(&["--yes"])), (0, 16));
}

#[cfg(feature = "purge")]
#[test]
fn test_a_prune_preview_is_would_change_only_when_it_would_take_a_task() {
    let fake = |taken: &'static [&'static str]| {
        move || Fake {
            pruning: Some(Ok(pruning(false, taken))),
            ..Fake::default()
        }
    };
    let prune = ["tasks", "prune"];
    assert_eq!(statuses_of(fake(&["swift-amber"]), &prune), (0, 17));
    assert_eq!(statuses_of(fake(&[]), &prune), (0, 16));
    let applied = || Fake {
        pruning: Some(Ok(pruning(true, &["swift-amber"]))),
        ..Fake::default()
    };
    assert_eq!(statuses_of(applied, &["tasks", "prune", "--yes"]), (0, 16));
}

#[test]
fn test_a_declaration_is_asked_as_a_dry_run_unless_it_is_applied() {
    for (flags, dry_run) in [
        (&[][..], true),
        (&["--yes", "--dry-run"], true),
        (&["--yes"], false),
    ] {
        let mut fake = Fake {
            declared: schema_declared(&["tagma.permit:urgent"], true),
            ..Fake::default()
        };
        let mut line = vec![
            "manage",
            "schema",
            "declare",
            "--add",
            "tagma.permit:urgent",
        ];
        line.extend_from_slice(flags);
        run_on(&mut fake, false, &line);
        assert_eq!(fake.declares.len(), 1, "{line:?}");
        assert_eq!(fake.declares[0].dry_run, dry_run, "{line:?}");
    }
}

// The init interview hook: ctxloom's init reads `init.questions` (an id and
// a prompt, nothing else) and splices `setup_guidance` into its prompt; the
// area question is one, and the guidance maps its answer to the command.
#[test]
fn test_the_loadout_carries_the_area_question_for_the_init_interview() {
    let loadout = crate::companion::LOADOUT;
    let init = loadout.split("\ninit:\n").nth(1).expect("an init section");
    assert!(init.contains("  questions:\n    - id: schema-areas\n"));
    assert!(init.contains(
        "prompt: Do you want to customize this project's areas (components)? Give them, or keep area open."
    ));
    let guidance = init.split("questions:").next().unwrap();
    assert!(guidance.contains("taskloom manage schema init --area <key>"));
    assert!(guidance.contains("`schema-areas`"));
    // Only the fields ctxloom's InitLoadout models are used.
    let keys: Vec<&str> = init
        .lines()
        .filter(|l| l.starts_with("  ") && !l.starts_with("   "))
        .map(|l| l.trim().split(':').next().unwrap())
        .collect();
    assert_eq!(keys, ["setup_guidance", "questions"]);
}

// ------------------------------------------------------------ import

fn merging(applied: bool, tasks: &[(&str, Outcome, usize)]) -> Merging {
    Merging {
        source: Project {
            id: "brisk-tall-oak".to_string(),
            root: None,
            store: PathBuf::from("/home/.ctxloom/projects/brisk-tall-oak/state.db"),
            legacy_dissent: None,
        },
        target: Some(Project {
            id: "jolly-mute-magma".to_string(),
            root: Some("/work/tree".to_string()),
            store: PathBuf::from("/home/.ctxloom/projects/jolly-mute-magma/state.db"),
            legacy_dissent: None,
        }),
        applied,
        tasks: tasks
            .iter()
            .map(|(harp, outcome, events)| Merged {
                harp_id: harp.to_string(),
                outcome: *outcome,
                events: *events,
                differs: match outcome {
                    Outcome::Conflict => vec!["status", "text"],
                    _ => Vec::new(),
                },
            })
            .collect(),
        dead_letters: Vec::new(),
    }
}

#[test]
fn test_import_asks_for_a_report_unless_yes_and_a_dry_run_beats_yes() {
    let mut fake = Fake {
        merging: Some(Ok(merging(false, &[("swift-amber", Outcome::Added, 2)]))),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        false,
        &["--project", "pinned", "tasks", "import", "brisk-tall-oak"],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert_eq!(
        fake.merges,
        [MergeRequest {
            project: Some("pinned".to_string()),
            source: "brisk-tall-oak".to_string(),
            apply: false,
        }]
    );
    assert!(
        ran.said()
            .contains("taskloom tasks import brisk-tall-oak --yes"),
        "{}",
        ran.said()
    );
    let doc = ran.value();
    assert_eq!(doc.get("applied"), None, "the preview note says it");
    let note = &ran.envelopes()[0]["notes"][0];
    assert_eq!(note["code"], "taskloom-previewed");
    assert_eq!(note["severity_text"], "INFO");
    assert_eq!(
        note["ext"]["args"]["apply_command"],
        "taskloom tasks import brisk-tall-oak --yes"
    );
    assert_eq!(doc["tasks_added"], 1);
    assert_eq!(doc["events_applied"], 2);
    assert_eq!(doc["tasks"][0]["outcome"], "added");

    run_on(
        &mut fake,
        false,
        &["tasks", "import", "brisk-tall-oak", "--yes"],
    );
    run_on(
        &mut fake,
        false,
        &["tasks", "import", "brisk-tall-oak", "--yes", "--dry-run"],
    );
    let applies: Vec<bool> = fake.merges.iter().map(|m| m.apply).collect();
    assert_eq!(applies, [false, true, false]);
}

#[test]
fn test_import_under_detailed_exitcode_is_17_when_a_report_would_change_and_16_when_not() {
    let mut fake = Fake {
        merging: Some(Ok(merging(false, &[("swift-amber", Outcome::Added, 1)]))),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        false,
        &["--detailed-exitcode", "tasks", "import", "brisk-tall-oak"],
    );
    assert_eq!(ran.code, 17, "{}", ran.said());
    fake.merging = Some(Ok(merging(false, &[("swift-amber", Outcome::Already, 0)])));
    let ran = run_on(
        &mut fake,
        false,
        &["--detailed-exitcode", "tasks", "import", "brisk-tall-oak"],
    );
    assert_eq!(ran.code, 16, "{}", ran.said());
}

#[test]
fn test_import_with_a_conflict_prints_the_report_then_is_refused_48() {
    let mut fake = Fake {
        merging: Some(Ok(merging(
            true,
            &[
                ("swift-amber", Outcome::Conflict, 0),
                ("calm-otter", Outcome::Added, 1),
            ],
        ))),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        false,
        &["tasks", "import", "brisk-tall-oak", "--yes"],
    );
    assert_eq!(ran.code, 48, "{}", ran.said());
    let doc = ran.answered_failure()["value"].clone();
    assert_eq!(doc["tasks_conflicting"], 1);
    assert_eq!(
        doc["tasks"][0]["differs"],
        serde_json::json!(["status", "text"])
    );
    // The report and the refusal are one envelope.
    let error = ran.answered_failure()["error"].clone();
    assert_eq!(error["code"], CliError::ImportConflicts { count: 1 }.code());
    assert_eq!(error["ext"]["args"]["count"], 1);
}

#[test]
fn test_import_in_text_says_the_counts_and_each_task_but_the_ones_already_there() {
    let mut fake = Fake {
        merging: Some(Ok(merging(
            true,
            &[
                ("swift-amber", Outcome::Added, 2),
                ("calm-otter", Outcome::Already, 0),
                ("brisk-owl", Outcome::Ahead, 0),
            ],
        ))),
        ..Fake::default()
    };
    let ran = run_on(
        &mut fake,
        true,
        &["tasks", "import", "brisk-tall-oak", "--yes"],
    );
    assert_eq!(ran.code, 0, "{}", ran.said());
    assert!(
        ran.out.starts_with(
            "Imported from brisk-tall-oak: 1 added, 0 extended, 1 already there, 1 ahead"
        ),
        "{}",
        ran.out
    );
    assert!(ran.out.contains("swift-amber  added"), "{}", ran.out);
    assert!(ran.out.contains("brisk-owl"), "{}", ran.out);
    assert!(!ran.out.contains("calm-otter"), "{}", ran.out);
}
