//! The tasks command line: the verbs of `tasks` (`add`, `list`, `show`,
//! `set`, `tag add|remove`, `note add|edit|remove`, `summary`, `prune`, `check`), of `manage
//! schema` (`show`, `export`, `check`, `declare`, `permits`, `tags`,
//! `statuses`) and `manage migrate schema`, translated into the
//! application's use cases and their answers rendered through presentation
//! ([`Tasks`], [`Schema`], [`Command`], [`run`]); `manage migrate tasks`, a
//! group of its own ([`ImportGroup`], [`run_import`]), so only it reaches
//! the importer; and the companion contract ctxloom reads, `version` (and `manage version`)
//! and `loadout`. A binary owns the parser: it flattens [`Globals`] and
//! mounts these into its own, beside whatever else it carries, and
//! [`parse`] answers help and usage errors as the task commands do, and
//! refuses the removed spellings ([`removed`]). Text on a terminal, JSON
//! otherwise, unless `--format` says. In text the answer is on stdout and
//! notices, such as the project a write went to, go to stderr. In JSON
//! everything is on stdout, as the family's envelope: the answer is its
//! `value`, the notices its `notes` and a failure its `error`, with no
//! value. Exit 0; 1 when the command ran against state and the answer was
//! negative (no such task, a `check` finding), with the error on stderr in
//! text and in the envelope's `error` in JSON; 2 when the request
//! is invalid on its own content (bad arguments, a tag no permit admits,
//! a removed command).

mod commands;
mod companion;
mod error;
mod import;
mod merge;
mod notice;
#[cfg(feature = "purge")]
mod prune;
mod render;
mod shell;

use std::ffi::OsString;
use std::io::{self, Write};

use clap::{Args, Parser, Subcommand};
use cli_output::{Output, View};
use cli_support::{
    detailed_exitcode_arg, exit_statuses, usage_exit, Exit, ExitClass, ExitStatuses, Failure,
};
use presentation::{Catalog, CatalogError, Format, Render, Source, UnknownFormat};
/// What a service serves beyond the always-there verbs: the prune verb in
/// the `purge` flavour, nothing in the default one.
#[cfg(feature = "purge")]
pub use tasks_application::PruneService as PurgeVerbs;
#[cfg(not(feature = "purge"))]
pub trait PurgeVerbs {}
#[cfg(not(feature = "purge"))]
impl<T> PurgeVerbs for T {}
use tasks_application::{
    dead_letter_line, DeadLetter, MergeService, PermitService, RuleWarning, SchemaService,
    TaskService, Written,
};

pub use companion::{Asked, LOADOUT};
#[cfg(any(test, feature = "test-support"))]
pub use error::diagnostic_samples;
pub use error::{CliError, EN_US};
pub use import::{run_import, ImportGroup};
pub use merge::{ImportArgs, MergeReport};

use companion::VersionJson;
/// Public so that the notices of the `purge` flavour's verbs, which every
/// flavour's catalog holds, are no dead code in the default build.
pub use notice::Notice;
pub(crate) use notice::Via;

/// The program's name: every diagnostic's prefix.
pub const PROG: &str = "taskloom";

/// What the command line reads from its process besides its arguments.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Context {
    /// CTXLOOM_SESSION's harp: the session a task is added in.
    pub session: String,
    /// Whether stdout is a terminal, which picks text over JSON.
    pub stdout_is_terminal: bool,
    /// The binary's version, as `version` reports it.
    pub version: String,
    /// The lock-taking protocol the binary's lock takers follow, as
    /// `version` reports it: ctxloom asks every running binary for it
    /// before it removes a lock file. 0 when the binary takes no shared
    /// lock, and then left out.
    pub lock_protocol: u32,
    /// Whether CTXLOOM_PROJECT_ID names the project (set, and not empty):
    /// what the notice that names the project says resolved it, when no
    /// `--project` was given.
    pub project_from_environment: bool,
}

/// The catalog of every diagnostic the command line prints: its own, the
/// use cases', and `adapters'`, the driven adapters' catalogs, which only
/// the composition root knows.
pub fn catalog(adapters: &[Source]) -> Result<Catalog, CatalogError> {
    let mut sources = vec![EN_US];
    sources.extend(tasks_application::CATALOGS);
    sources.extend_from_slice(adapters);
    Catalog::en_us(&sources)
}

/// The global flags, every command's: a binary flattens them into its
/// parser.
#[derive(Args, Clone, PartialEq, Eq, Debug, Default)]
pub struct Globals {
    /// Output format: text, or json (the default when stdout is not a
    /// terminal).
    #[arg(long, global = true)]
    pub format: Option<Asked>,
    /// Project id to act on (overrides CTXLOOM_PROJECT_ID and the working directory's).
    #[arg(long, global = true)]
    pub project: Option<String>,
    /// Override a configuration key for this run (repeatable).
    #[arg(long = "config-set", global = true, value_name = "PATH=VALUE")]
    pub config_set: Vec<String>,
}

/// The verbs of `tasks`.
#[derive(Subcommand, Debug)]
pub enum Tasks {
    /// Add a task
    #[command(after_help = "Examples:\n  taskloom tasks add 'Fix the parser' --tag area:cli")]
    Add(commands::AddArgs),
    /// List active tasks; --all adds the finished and Deferred
    #[command(
        after_help = "Examples:\n  taskloom tasks list --all --tag-query human:decision\n  taskloom tasks list --status Deferred --tag-query taskloom:deferred>=336/area:cli/and\n\nTasks keep no plan link. To find the plans governing a task, run `taskloom plans\nlist --governs <harp>`; to find the tasks a plan governs, `taskloom plans show\n<plan>` lists its `governs:` harps, then `taskloom tasks show <harp>...`."
    )]
    List(commands::ListArgs),
    /// Show tasks whole
    #[command(after_help = "Examples:\n  taskloom tasks show swift-amber-falcon")]
    Show(commands::ShowArgs),
    /// Change a task's text, status or trigger
    #[command(
        after_help = "Examples:\n  taskloom tasks set swift-amber-falcon --status Done\n  taskloom tasks set swift-amber-falcon --text 'New subject'"
    )]
    Set(commands::SetArgs),
    /// Add or remove a task's tags
    #[command(subcommand)]
    Tag(TagCommand),
    /// Add, edit or remove a task's notes
    #[command(subcommand)]
    Note(NoteCommand),
    /// Count the tasks in each status
    #[command(after_help = "Examples:\n  taskloom tasks summary")]
    Summary,
    /// Remove old finished tasks (a preview unless --yes); taskloom-purge build only
    #[cfg(feature = "purge")]
    #[command(
        after_help = "Examples:\n  taskloom tasks prune --older-than 30d\n  taskloom tasks prune --older-than 30d --yes"
    )]
    #[cfg(feature = "purge")]
    Prune(commands::PruneArgs),
    /// Check every task's tags against the store's rules; exit 49 on a finding
    #[command(after_help = "Examples:\n  taskloom tasks check")]
    Check,
    /// Merge another project's tasks into this one's (a preview unless --yes)
    #[command(
        after_help = "Examples:\n  taskloom tasks import jolly-mute-magma\n  taskloom tasks import ~/.ctxloom/projects/jolly-mute-magma/state.db --yes"
    )]
    Import(ImportArgs),
}

/// The verbs of `tasks tag`.
#[derive(Subcommand, Debug)]
pub enum TagCommand {
    /// Add a tag to a task
    #[command(after_help = "Examples:\n  taskloom tasks tag add swift-amber-falcon area:cli")]
    Add(commands::TagArgs),
    /// Remove a tag from a task
    #[command(after_help = "Examples:\n  taskloom tasks tag remove swift-amber-falcon area:cli")]
    Remove(commands::TagArgs),
}

/// The verbs of `tasks note`. A note is numbered within its task, from 1,
/// and records the session (CTXLOOM_SESSION) that added and last
/// edited it; `tasks show` prints them.
#[derive(Subcommand, Debug)]
pub enum NoteCommand {
    /// Add a note to a task
    #[command(
        after_help = "Examples:\n  taskloom tasks note add swift-amber-falcon 'Checked the lock file'"
    )]
    Add(commands::NoteAddArgs),
    /// Replace a note's text
    #[command(
        after_help = "Examples:\n  taskloom tasks note edit swift-amber-falcon 1 'Checked the lock file twice'"
    )]
    Edit(commands::NoteEditArgs),
    /// Remove a note
    #[command(after_help = "Examples:\n  taskloom tasks note remove swift-amber-falcon 1")]
    Remove(commands::NoteRemoveArgs),
}

/// The vocabulary groups of `manage schema`.
#[derive(Subcommand, Debug)]
pub enum Vocabulary {
    /// The tag permits: what the store admits
    #[command(subcommand)]
    Permits(PermitsCommand),
    /// The tags in use
    #[command(subcommand)]
    Tags(TagsCommand),
    /// The statuses
    #[command(subcommand)]
    Statuses(StatusesCommand),
    /// The virtual tags: task metadata a tag query reads in the taskloom namespace
    #[command(subcommand)]
    Virtual(VirtualCommand),
}

/// The verbs of `manage schema virtual`.
#[derive(Subcommand, Debug)]
pub enum VirtualCommand {
    /// List the virtual tags: derived when a query names them, never stored
    #[command(after_help = "Examples:\n  taskloom manage schema virtual list")]
    List,
}

/// The verbs of `manage schema permits`.
#[derive(Subcommand, Debug)]
pub enum PermitsCommand {
    /// List what the store permits
    #[command(after_help = "Examples:\n  taskloom manage schema permits list")]
    List,
    /// Permit a tag, a key or a namespace (a person's command)
    #[command(after_help = "Examples:\n  taskloom manage schema permits add area:cli")]
    Add(commands::PermitArgs),
    /// Remove a permit (a preview unless --yes; a person's command)
    #[command(
        after_help = "Examples:\n  taskloom manage schema permits remove area:cli\n  taskloom manage schema permits remove area:cli --yes"
    )]
    Remove(commands::RemovePermitArgs),
}

/// The verbs of `manage schema tags`.
#[derive(Subcommand, Debug)]
pub enum TagsCommand {
    /// List the tags in use, with how many tasks hold each
    #[command(after_help = "Examples:\n  taskloom manage schema tags list --status @open")]
    List(commands::TagsArgs),
}

/// The verbs of `manage schema statuses`.
#[derive(Subcommand, Debug)]
pub enum StatusesCommand {
    /// List the statuses, in display order
    #[command(after_help = "Examples:\n  taskloom manage schema statuses list")]
    List,
}

/// The commands of `manage schema`: [`commands::SchemaCommand`] and the
/// [`Vocabulary`] groups, as one set to mount.
#[derive(Subcommand, Debug)]
pub enum Schema {
    #[command(flatten)]
    Rules(commands::SchemaCommand),
    #[command(flatten)]
    Vocabulary(Vocabulary),
}

/// What [`run`] runs: the commands the task use cases answer.
#[derive(Debug)]
pub enum Command {
    Tasks(Tasks),
    Schema(Schema),
    /// `manage migrate schema`.
    ImportConfig,
    /// `version` and `manage version`.
    Version,
    /// `loadout`.
    Loadout,
}

impl Globals {
    /// The format asked for, else text on a terminal and JSON off one; or,
    /// when it is yaml, which only `loadout` speaks, the exit of refusing
    /// it on `err`.
    pub fn format(
        &self,
        context: &Context,
        catalog: &Catalog,
        out: &mut dyn Write,
        err: &mut dyn Write,
    ) -> Result<Format, Exit> {
        let asked = match self.format {
            Some(Asked::Yaml) => {
                let refused = CliError::Format(UnknownFormat {
                    value: "yaml".to_string(),
                });
                let output = Output::new(PROG, self.fallback(context), catalog);
                return Err(finish(Err(refused), &output, out, err));
            }
            Some(Asked::Format(format)) => Some(format),
            None => None,
        };
        Ok(Format::choose(false, asked, context.stdout_is_terminal))
    }

    /// The format an error is reported in when `--format` gave none: JSON
    /// off a terminal.
    pub fn reporting_format(&self, context: &Context) -> Format {
        self.fallback(context)
    }

    fn fallback(&self, context: &Context) -> Format {
        Format::choose(false, None, context.stdout_is_terminal)
    }
}

/// The format `args` ask for, read without parsing them: for a usage
/// error, where clap parsed nothing.
fn asked_format(args: &[OsString], context: &Context) -> Format {
    let mut asked = None;
    let mut words = args.iter().skip(1).map(|a| a.to_str().unwrap_or_default());
    while let Some(word) = words.next() {
        let value = match word {
            "--" => break,
            "--format" => words.next(),
            _ => word.strip_prefix("--format="),
        };
        asked = value.and_then(|v| v.parse().ok()).or(asked);
    }
    Format::choose(false, asked, context.stdout_is_terminal)
}

/// Whether `args` ask for `--detailed-exitcode`, read without parsing them:
/// for a command line that never parses, whose status the flag still sets.
fn asked_detailed(args: &[OsString]) -> bool {
    args.iter()
        .skip(1)
        .take_while(|word| *word != "--")
        .any(|word| word == "--detailed-exitcode")
}

/// The command line `args` (the program name first) parsed as `P`, with the
/// statuses its `--detailed-exitcode` flag binds, or the
/// process's status for answering it without a command: help (asked for,
/// or a group given no command) and `--version` (or `-v`) on `out`, a
/// success (0, or 16 under `--detailed-exitcode`); a usage error, or a
/// removed spelling ([`removed`]), on `err`, refused (48) (in the format
/// the words ask for, since clap parsed nothing).
/// `--version` prints Go's cobra line, `<prog> version <version>`, the
/// version `manage version` reports, in text whatever the format: the VS
/// Code extension's probe reads the word after `version` on its first line.
pub fn parse<P: Parser>(
    args: impl IntoIterator<Item = OsString>,
    context: &Context,
    catalog: &Catalog,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(P, ExitStatuses), u8> {
    let args: Vec<OsString> = args.into_iter().collect();
    if let Some(refusal) = removed(&args) {
        let output = Output::new(PROG, asked_format(&args, context), catalog);
        let exit = refusal.exit();
        let _ = report(refusal, &output, out, err);
        return Err(ExitStatuses::new(asked_detailed(&args)).code(exit));
    }
    let command = without_help_command(
        P::command()
            .version(context.version.clone())
            .disable_version_flag(true)
            .arg(detailed_exitcode_arg())
            .arg(
                clap::Arg::new("version")
                    .short('v')
                    .long("version")
                    .help("Print the taskloom version")
                    .action(clap::ArgAction::Version),
            ),
    );
    let parsed = command.try_get_matches_from(&args).and_then(|mut matches| {
        let statuses = exit_statuses(&matches);
        P::from_arg_matches_mut(&mut matches).map(|parsed| (parsed, statuses))
    });
    parsed.map_err(|e| {
        use clap::error::ErrorKind;
        let exit = match e.kind() {
            ErrorKind::DisplayVersion => {
                let _ = writeln!(out, "{PROG} version {}", context.version);
                Exit::OK
            }
            // A group given no command prints its help, as `--help` does: a
            // success, though clap words it as an error.
            ErrorKind::DisplayHelp | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
                let _ = write!(out, "{}", e.render());
                Exit::OK
            }
            _ => {
                let usage = CliError::usage(&e, PROG);
                let output = Output::new(PROG, asked_format(&args, context), catalog);
                let _ = report(usage, &output, out, err);
                usage_exit(&e)
            }
        };
        ExitStatuses::new(asked_detailed(&args)).code(exit)
    })
}

/// `command` and every command under it with no `help` subcommand: help
/// is `-h` and `--help`, and a group given no command prints its own.
fn without_help_command(command: clap::Command) -> clap::Command {
    let names: Vec<String> = command
        .get_subcommands()
        .map(|c| c.get_name().to_string())
        .collect();
    let mut command = command;
    if !names.is_empty() {
        command = command.disable_help_subcommand(true);
    }
    for name in names {
        command = command.mut_subcommand(name, without_help_command);
    }
    command
}

/// The global flags that take a value, as a word.
const VALUED_FLAGS: [&str; 3] = ["--format", "--project", "--config-set"];

/// What replaced the spelling `args` use, if it is one that was removed:
/// the old verbs (`add`, `status`, `plan`, ...), and the `--json` flag. A
/// removed spelling is refused whole, before anything is read: no alias
/// (ruling 4), a message saying what to use.
pub fn removed(args: &[OsString]) -> Option<CliError> {
    let instead = |instead: &str| CliError::Removed {
        instead: instead.to_string(),
    };
    let words: Vec<&str> = args
        .iter()
        .skip(1)
        .map(|a| a.to_str().unwrap_or_default())
        .take_while(|w| *w != "--")
        .collect();
    if words.contains(&"--json") {
        return Some(instead("--format json"));
    }
    if words.contains(&"--global") {
        return Some(instead("--project <id> per project"));
    }
    let mut rest = words.iter().copied();
    let mut positional = Vec::new();
    while let Some(word) = rest.next() {
        if VALUED_FLAGS.contains(&word) {
            rest.next();
        } else if !word.starts_with('-') {
            positional.push(word);
        }
        if positional.len() == 2 {
            break;
        }
    }
    let (first, second) = (positional.first()?, positional.get(1).copied());
    let replaced = match (*first, second) {
        ("add", _) => "tasks add",
        ("list", _) => "tasks list",
        ("show", _) => "tasks show",
        ("status" | "edit", _) => "tasks set",
        ("tag", _) => "tasks tag",
        ("tags", _) => "manage schema tags list",
        ("summary", _) => "tasks summary",
        ("statuses", _) => "manage schema statuses list",
        ("lint", _) => "tasks check",
        #[cfg(feature = "purge")]
        ("prune", _) => "tasks prune",
        ("permit", _) => "manage schema permits add",
        ("revoke", _) => "manage schema permits remove",
        ("permits", _) => "manage schema permits list",
        ("schema", Some("check")) => "manage schema check",
        ("schema", Some("declare")) => "manage schema declare",
        ("schema", Some("import-config")) => "manage migrate schema",
        ("schema", _) => "manage schema",
        ("import", _) => "manage migrate tasks",
        ("project", Some("heal")) => "manage doctor heal",
        ("project", Some("repoint")) => "manage doctor repoint",
        ("project", Some("orphans")) => "manage doctor orphans",
        ("project", _) => "manage project show",
        ("plan", Some("import")) => return Some(CliError::PlanImportRemoved),
        ("plan", Some(verb)) if verb.chars().all(|c| c.is_ascii_lowercase()) => {
            return Some(instead(&format!("plans {verb}")))
        }
        ("plan", _) => "plans",
        ("watch", _) => "tasks watch",
        _ => return None,
    };
    Some(instead(replaced))
}

/// Run `command` under the global flags against `use_cases`, writing to
/// `out` and `err` with messages from `catalog`; the exit it ends with.
pub async fn run<S>(
    command: Command,
    globals: Globals,
    context: &Context,
    catalog: &Catalog,
    service: &mut S,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Exit
where
    S: TaskService + PurgeVerbs + PermitService + SchemaService + MergeService,
{
    if let Command::Loadout = command {
        // Printed in its own format.
        let printed = companion::loadout(globals.format, out);
        let output = Output::new(PROG, globals.fallback(context), catalog);
        return finish(printed, &output, out, err);
    }
    let format = match globals.format(context, catalog, out, err) {
        Ok(format) => format,
        Err(code) => return code,
    };
    let output = Output::new(PROG, format, catalog);
    let via = Via::resolving(globals.project.is_some(), context.project_from_environment);
    let ctx = commands::Ctx {
        project: globals.project,
        via,
        output: &output,
        session: &context.session,
    };
    let result = match command {
        Command::Tasks(tasks) => match tasks {
            Tasks::Add(args) => done(commands::add(args, ctx, service, out, err).await),
            Tasks::Set(args) => done(commands::set(args, ctx, service, out, err).await),
            Tasks::Show(args) => done(commands::show(args, ctx, service, out, err).await),
            Tasks::Check => commands::check(ctx, service, out, err).await,
            Tasks::Import(args) => merge::import(args, ctx, service, out, err).await,
            Tasks::Summary => done(commands::summary(ctx, service, out, err).await),
            Tasks::Tag(TagCommand::Add(args)) => {
                done(commands::tag(args, true, ctx, service, out, err).await)
            }
            Tasks::Tag(TagCommand::Remove(args)) => {
                done(commands::tag(args, false, ctx, service, out, err).await)
            }
            Tasks::Note(NoteCommand::Add(args)) => {
                done(commands::note_add(args, ctx, service, out, err).await)
            }
            Tasks::Note(NoteCommand::Edit(args)) => {
                done(commands::note_edit(args, ctx, service, out, err).await)
            }
            Tasks::Note(NoteCommand::Remove(args)) => {
                done(commands::note_remove(args, ctx, service, out, err).await)
            }
            Tasks::List(args) => done(commands::list(args, ctx, service, out, err).await),
            #[cfg(feature = "purge")]
            Tasks::Prune(args) => commands::prune(args, ctx, service, out, err).await,
        },
        Command::Schema(Schema::Rules(command)) => {
            commands::schema(command, ctx, service, out, err).await
        }
        Command::Schema(Schema::Vocabulary(vocabulary)) => match vocabulary {
            Vocabulary::Permits(PermitsCommand::List) => {
                done(commands::permits(ctx, service, out).await)
            }
            Vocabulary::Permits(PermitsCommand::Add(args)) => {
                done(commands::permit(args, ctx, service, out).await)
            }
            Vocabulary::Permits(PermitsCommand::Remove(args)) => {
                commands::revoke(args, ctx, service, out, err).await
            }
            Vocabulary::Tags(TagsCommand::List(args)) => {
                done(commands::tags(args, ctx, service, out, err).await)
            }
            Vocabulary::Statuses(StatusesCommand::List) => {
                done(commands::statuses(ctx, service, out, err).await)
            }
            Vocabulary::Virtual(VirtualCommand::List) => done(commands::virtual_tags(ctx, out)),
        },
        Command::ImportConfig => done(commands::import_config(ctx, service, out).await),
        Command::Version => done(version(context, &output, out)),
        // Answered above: it has its own format.
        Command::Loadout => Ok(Exit::OK),
    };
    finish_with(result, &output, out, err)
}

/// A command that ends well, ends ok.
fn done(result: Result<(), CliError>) -> Result<Exit, CliError> {
    result.map(|()| Exit::OK)
}

/// The exit of `result`, its error reported through `output`, after any
/// dead letters the use case that failed carries.
pub(crate) fn finish(
    result: Result<(), CliError>,
    output: &Output<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Exit {
    finish_with(done(result), output, out, err)
}

/// [`finish`], for a command that ends well with an exit of its own (a
/// preview that would change something).
pub(crate) fn finish_with(
    result: Result<Exit, CliError>,
    output: &Output<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Exit {
    match result {
        Ok(exit) => exit,
        Err(error) => {
            // A failed use case's dead letters are said before its error.
            if let CliError::App(failed) = &error {
                let _ = dead_lettered(failed.dead_letters(), output, err);
            }
            let exit = error.exit();
            let _ = report(error, output, out, err);
            exit
        }
    }
}

/// A failure of the binary's own, after its command line was parsed (the
/// wiring that could not be built, a store that would not close), said as
/// every command's is: on stderr in text, in JSON the envelope on stdout.
pub fn fail(
    cause: impl coded_diagnostic::Diagnostic + 'static,
    exit: Exit,
    format: Format,
    catalog: &Catalog,
) {
    let output = Output::new(PROG, format, catalog);
    let failure = Failure::new(cause, exit);
    let _ = output.failed(&failure, &mut io::stdout().lock(), &mut io::stderr().lock());
}

/// `error`, the command's failure: in text on stderr, its catalog message
/// after the program's name (a usage error as clap words it); otherwise
/// the envelope that carries it as its `error`.
fn report(
    error: CliError,
    output: &Output<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> io::Result<()> {
    match (output.format(), &error) {
        (Format::Text, CliError::Usage { words, .. }) => write!(err, "{words}"),
        _ => output.failed(&Failure::of(error), out, err),
    }
}

/// Name the project a call was in and how it was resolved, and warn when a
/// retired marker of its work root names another project than the marker.
pub(crate) fn named_project(
    project: &tasks_application::Project,
    via: Via,
    output: &Output<'_>,
    err: &mut dyn Write,
) -> io::Result<()> {
    output.notice(&Notice::project(project, via), err)?;
    match &project.legacy_dissent {
        Some(dissent) => output.notice(&Notice::LegacyMarkerDiffers(dissent.clone()), err),
        None => Ok(()),
    }
}

/// Say each dead letter the kernel wrote, as its line
/// ([`dead_letter_line`]: keys and values, never English): almost
/// certainly a bug, so never left unsaid.
pub(crate) fn dead_lettered(
    letters: &[DeadLetter],
    output: &Output<'_>,
    err: &mut dyn Write,
) -> io::Result<()> {
    letters.iter().try_for_each(|letter| {
        let line = dead_letter_line(&letter.letter);
        output.notice(&Notice::DeadLetter { line }, err)
    })
}

/// Name the project, and any dead letter, then render the task. What the
/// store's rules found already wrong with it (tagma's `Existing` findings,
/// which never refuse a write) is said too, one a line, as every notice is;
/// and in JSON in the value as well, as `warnings` (`[]` for none), tagma's
/// §13 shape.
pub(crate) fn wrote<V: View>(
    written: &Written,
    view: &V,
    via: Via,
    output: &Output<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), CliError> {
    named_project(&written.project, via, output, err)
        .and_then(|()| dead_lettered(&written.dead_letters, output, err))
        .and_then(|()| {
            written
                .warnings()
                .iter()
                .try_for_each(|w| output.notice(&RuleWarning(w.clone()), err))
        })
        .and_then(|()| {
            let warned = Warned {
                view,
                warnings: tasks_presentation::FindingJson::all(written.warnings()),
            };
            output.answer(out, &warned)
        })
        .map_err(output_failed)
}

/// A written task's document with the warnings beside its fields.
struct Warned<'a, V> {
    view: &'a V,
    warnings: Vec<tasks_presentation::FindingJson>,
}

#[derive(serde::Serialize)]
struct WarnedJson<'a, T: serde::Serialize> {
    #[serde(flatten)]
    doc: T,
    warnings: &'a [tasks_presentation::FindingJson],
}

impl<V: View> Render for Warned<'_, V> {
    fn json(&self) -> impl serde::Serialize + '_ {
        WarnedJson {
            doc: self.view.json(),
            warnings: &self.warnings,
        }
    }

    fn text(&self, out: &mut dyn Write) -> io::Result<()> {
        self.view.text(out)
    }
}

impl<V: View> View for Warned<'_, V> {
    const TYPE: &'static str = V::TYPE;
}

/// The version, as ctxloom's boot probe reads it.
fn version(context: &Context, output: &Output<'_>, out: &mut dyn Write) -> Result<(), CliError> {
    let version = VersionJson {
        name: PROG,
        version: &context.version,
        lock_protocol: context.lock_protocol,
    };
    output.answer(out, &version).map_err(output_failed)
}

/// `view`, the answer, with `failure` in the same document when the answer
/// is also a failure (a check that found problems): the exit is the
/// failure's, or ok.
pub(crate) fn answered<V: View>(
    view: &V,
    failure: Option<CliError>,
    output: &Output<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Exit, CliError> {
    match failure {
        None => output
            .answer(out, view)
            .map(|()| Exit::OK)
            .map_err(output_failed),
        Some(error) => {
            let exit = error.exit();
            output
                .answer_failed(out, view, &Failure::of(error), err)
                .map_err(output_failed)?;
            Ok(exit)
        }
    }
}

pub(crate) fn output_failed(error: io::Error) -> CliError {
    CliError::Output {
        detail: error.to_string(),
    }
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
