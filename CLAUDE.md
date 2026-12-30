# Introduction
Note that this is a port of ctxloom into rust from golang, piece by piece, with architect review of each piece as its ported.

We're starting with the highest risk pieces first and the smallest complete units that can derisk early.

# Working rules

## Tests go in `*.test.rs` files beside the code they test

A source file `foo.rs` keeps its tests in `foo.test.rs` in the same
directory, included at the end of `foo.rs`:

```rust
#[cfg(test)]
#[path = "foo.test.rs"]
mod tests;
```

Not inline `mod tests { ... }`, and not a `tests/` directory. The tests stay
beside the code they test, but out of the source file, so reading the code
does not mean reading its tests too.

## Layout: a crate's directory is its role

Every crate lives at `crates/<ring>/<role>/<crate>`. The ring and role are
the architecture; there is no other table of crates.

- `core/wire`: generated prost types.
- `core/domain`: aggregates (decide, apply): the write side.
- `core/read-model`: projectors: the query side.
- `core/ports`: traits the core needs from outside.
- `core/application`: command and query handlers (a context's use
  cases), and `kernel-runner`, the one way every context runs a command
  through the kernel and catches a project's list up (`ProjectLists`).
- `adapters/driven`: port implementations (stores, clock, git).
- `adapters/driving`: the CLI (and later gRPC): translation only.
  taskloom serves no MCP: agents and people alike use the CLI.
- `root/lib`: the composition root's wiring as a library (`tasks-lib`):
  the use cases over the default adapters, which the binary, any later
  server and ctxloom build from, so no frontend wires an adapter.
- `root/bin`: binaries, the composition root.

This repository is taskloom: the `taskloom` binary and the crates it
composes. ctxloom depends on those crates by git (pinned by commit), so a
crate here is named for its domain or role, and the binaries under
`root/bin` compose the same core, application and adapters. Below
`root/bin`, a crate is named for its domain or role, never for a binary.

### A context's application crate (the template ctxloom-rs copies)

A context's application crate is its use cases, each a unit of its own
over only the ports it uses, and one `Service` composing them.
tasks-application is the example:

- **A unit per use case**, in a module of its own, beside its request and
  answer types: `add.rs` (`Adding`: the project, the kernel and the harp
  mint), `change.rs` (`Changing`: a status change, deferring and reviving
  among them, an edit, a retag, a note added, edited or removed),
  `read.rs` (`Reading`: no kernel),
  `prune.rs` (`Pruner`), `permit.rs` (`Permitting`), `watch.rs`
  (`Watching`: the identity, the change token and a read of the task
  streams from per-stream positions), `schema.rs`
  (the schema stream and its reads), `merge.rs` (`MergeService`, `tasks
  import`: one project's task streams judged page by page against another's
  by the folded task each page leaves, then the new pages replayed as
  commands at their recorded instants under ids derived from the source;
  `docs/plans/task-import.md`), and `import.rs` (`Importer`, a
  service of its own: only it holds the JSONL logs). A unit borrows its
  ports from the service for one call; its `impl` names only the bounds
  it needs.
- **Shared collaborators**, not a shared god type: `project.rs`
  (`Projects`: resolve, open, read the store's rules, refuse a moved
  key), `write.rs` (`Writes`: `Projects` and kernel-runner's `Runner`,
  with seeding, declaring and a commit answered with the task it left),
  `task.rs` (a task's stream), `lists.rs` (the task list caught up per
  project, through kernel-runner's `ProjectLists`), and pure rules
  (`rules.rs`, `tags.rs`, `query.rs`, `priority.rs`, `calendar.rs`).
- **`service.rs`**: the `Service`, which owns the ports once and
  implements the traits a driving adapter calls (`TaskService`,
  `PruneService`, ...) by lending each call's unit its share
  (`Parts`). lib.rs is the crate's map and its published names.
- **One crate per context**, not per use case: a diagnostic's code is
  prefixed with its crate's name and is public (the CLI's JSON carries
  it), so the use cases share the context's `AppError` and codes.

plans-application is not an aggregate's crate: plans are files, nothing
in the store (the owner's ruling, 2026-11-03). Its `front.rs` finds a
file's frontmatter between the `---` fences, reads it and edits it in
place through angzarr-yaml's editor (the body, comments, ordering and
unknown keys untouched; a file with none gets a fence block; the editor
reads each edit back); `plan.rs` is a plan as read (with `superseded`
derived across files, never written); `watch.rs` what differs between two
snapshots of the files; `service.rs` the `PlanService`, the use cases over
the `PlanFiles`, `Tasks` (a task exists; the store's tag rules), `Mint`
and `Configuration` (`plan_roots`) ports. A plan's tags are held to the
store's rules by `tag-rules`, the crate tasks share.

The domain crates keep their hand-written markup (`aggregate.rs` beside
the rules in `lib.rs`) rather than blackjack's generated adapter over a
pure domain crate (owner ruling Q8): angzarr-build's Rust adapter has no
natural-key root (`rooted_by`) and hands an applier no `PageContext`, and
the task aggregate needs both (its harp is its root; its instants are its
pages' `recorded_at`). The move waits on the generator.

`crates/core/clippy.toml` holds the core's purity rules (no I/O, clock, env,
threads or hash-ordered collections) and reaches every core crate, because
clippy reads the nearest `clippy.toml`. A crate's own `clippy.toml` would
replace it, so none has one. It repeats the root `clippy.toml`'s settings,
and `just lint` refuses to run if they disagree.

The libraries adapters build on are the platform crates of rust-support
(https://github.com/benjaminabbitt/rust-support, pinned by full commit; they
were angzarr's, and before that this repository's): `os`, everything that
differs between operating systems; the `file-system` seam over it; and
`file-lock`'s advisory locks over both. They implement no port.

All file I/O goes through the `file-system` seam: an `Arc<dyn Fs>`, the
real `Os` in the binary, a temp-rooted `Rooted` in tests (`Rooted::temp`;
where a real process must see the files, an `Os` under a directory a
`Rooted` owns). SQLite and lock files take their path from it
(`Fs::real_path`, `Fs::open`), so a test's databases are sandboxed too.
The root `clippy.toml` disallows `std::fs`, `Path`'s filesystem methods
and `tempfile` everywhere, tests included; only the seam crate, in
angzarr, calls them.

Everything that differs between operating systems is in the `os` crate:
`Flavor` (Unix | Windows), the logic (PATH and PATHEXT, environment
names, the home variable, path display and comparison keys, lock-file
records) as pure functions both flavors test on every host; and the `Os`
trait, the host's syscalls (modes, directory links, file identity,
directory sync, advisory locks, the stop signal), made once by
`os::host()` and reached through the seam (`Fs::os`). Nothing here names
an OS: no `cfg(unix|windows|target_os|target_family)`, `cfg!(`,
`std::os::`, `split_paths` or target-specific dependency, tests included
(a test that needs a unix tool asks `os::host().flavor()` at run time).
`just lint-os` checks it, with an allowlist (`scripts/os-cfg-allow.txt`),
and `just lint` runs it. `just check-windows` compiles the adapters that use
it, with it, for Windows, a quick check from Linux; CI (`.github/workflows/ci.yml`)
builds and tests the whole workspace natively on a Windows runner. So a
test names a path that must be absolute through `os::fixture` (`/tree`,
`C:\tree` on Windows; os's `test-support` feature, on through a
dev-dependency), never a unix literal, and builds an expected path
the way the code does, joined component by component.

## Architecture: hexagonal around CQRS/ES (checked in review)

Dependencies point inward; a review refuses a change that breaks these:

- The core depends on nothing outside it. A domain or read model links only
  angzarr-embedded (the in-app runtime: `TaskAggregate` is its aggregate,
  the task list its projection), angzarr-embedded-macros (the aggregate's
  markup), coded-diagnostic, prost, its wire crate (generated
  over angzarr-proto), and tagma's tagma-core (the tag grammar and query
  engine) and tagma-proto (its `Tag` message): no I/O, async runtime or
  clock in decide, apply or a projection. The ports link angzarr-ports,
  whose store traits they lend. One read model
  links more: `task-priority` evaluates the tag schema's priority formulas with
  expr-lang (the Rust port of the language Go's taskloom evaluates them
  in), which is computation and nothing else.
- A driven adapter may depend on a platform crate (rust-support's;
  that is not one adapter depending on another).
- A driven adapter sees only ports (and wire types), never a use case. A
  driving adapter sees only the application layer, never a domain's
  internals. Adapters never depend on each other, with one exception:
  driving adapters share the presentation crates, rust-support's
  `presentation` (domain-free; rust-support's now: its codes are
  `presentation-*`) and a domain's own, such as
  `tasks-presentation` (the task JSON the CLI writes).
- A domain never depends on a read model (the write side reads no
  projection); a read model never depends on the application layer (a query
  issues no command).
- Contexts depend one way, downstream on upstream. Plans are downstream of
  the tasks (a plan's `governs:` names task ids; a task names no plan, and
  `tasks show` prints no plans line): plans-application depends on the
  tasks' application crate for its `Tasks` port (`ProjectTasks`: whether a
  task exists, and the store's rules) and on `tag-rules`, and no tasks
  crate names a plan. The task-to-plan lookup is `plans list --governs`,
  which reads the plan files.
- Entities are aggregates; anything listed is a projector's read model,
  never an aggregate. Nothing numbers across streams (ruling D7). A watch
  holds the store's change token to know when to look, and since the
  owner's ruling of 2026-11-03 (consolidation slice D, which reverses
  D7's cut of 2026-10-30) it reads the task streams from a cursor of one
  position per stream (`tasks-watch`'s `cursor.rs`; `tasks-application`'s
  `WatchService::heads` and `after`, over `EventStore::covers` and
  `read`, no port of its own): the use case keeps none, the driving
  adapter holds the positions and every line carries them. No order
  across streams is promised.

## Generated code is never committed

Wire and domain types are generated into `OUT_DIR` by `angzarr-build` from
`proto/`. A core crate's `build.rs` is one call (`angzarr_build::wire` or
`angzarr_build::domain`): angzarr-build reads the build environment itself,
so the core's clippy rules hold in build scripts too. Change the `.proto`,
never generated output. A tag is tagma's message, `tagma.v1.Tag`, imported
from tagma-proto's `PROTO_INCLUDE`; the generated domain layer gives it a
domain `Tag` that converts to `tagma_core::Tag` and spells itself
canonically.

## Storage is angzarr-store-sqlite

A project's database is angzarr-store-sqlite's `SqliteStore` (in the
angzarr workspace's `angzarr-embedded` crate), opened at
`~/.taskloom/projects/<project-id>/state.db` by task-store-sqlite's
`SqliteStores`. ctxloom writes no SQL of its own. A store from before
angzarr-embedded (annals-store-sql's) is refused, naming its backup
(`state.db.pre-embedded`), never migrated in place (the owner's ruling
D2). A store any older build wrote is in a format this build cannot open
(angzarr spec 2715504 changed a stored page's `sequence`, and angzarr
rewrote migrations 0008 and 0010): its ledger lacks this format's first
migration (0011, `import`). Every open, the check and the export refuse it
before opening anything, left byte for byte: `task-store-sqlite-needs-export`
(`path`, and the `export` and `digest` that build writes beside it,
`state.db.export.jsonl` and `state.db.digest.jsonl`), or, once both are
there, `task-store-sqlite-needs-import`, each inside
`angzarr-ports-store-unavailable`. It crosses by `manage store import`
(below). A store of this format whose ledger is behind the build's is
migrated when it is opened, by a read as by a write (the owner's ruling,
2026-10-31): angzarr-store-sqlite does it on every open, through
angzarr-ports' `Migrations`, after backing the store up beside itself
through its `Backup` (`state.db.pre-<applied level>-<UTC time>`); one newer
than the build, or one a migration failed or changed in, is refused
untouched.

A store is its owner's alone (the owner's ruling, 2026-11-12): every open
of it, to write or to read, sets its directory 0700 and the file, its
`-wal` and its `-shm` 0600 through the seam, whatever the umask, so an
existing store open to others is tightened on its next open; the
directories an open makes, and those project-registry's save and lock make
under `~/.taskloom`, are made 0700. A mode that cannot be set fails the open
(`task-store-sqlite-restrict`, naming the path), the store closed. On
Windows the seam sets no mode: the profile's ACL holds the store.

A store is closed, never dropped, wherever its file matters after (ruling
131): angzarr-store-sqlite's `SqliteStore::close` waits for the
connection's close, so the last close's WAL checkpoint and the log's
removal are over when it returns (a drop leaves them to sqlx's thread,
which an exiting process may never let run, leaving the log holding the
command's commits). `SqliteStores` closes a store it gives up for another
and, through tasks-lib's `Close` (Tasks, Import, Plans), the one it holds
when the binary's command is done; the check and the export close their
own. A read's connection is read-only, and SQLite leaves an empty log and
index beside the file after it. A test looks at the files the moment the
close returns, never polling for the log's removal.

The judgement is the crate's `stand`, on a read-only connection to the
ledger alone (`immutable` where no log holds commits, so nothing is made
beside the file).
The one SQL this crate runs is the ledger read.

The data directory (the registry, the stores, the JSONL logs) is
`TASKLOOM_HOME` (`tasks_lib::HOME_VARIABLE`; empty counts as unset), as
CARGO_HOME names `~/.cargo`: the directory that holds `projects/<id>/state.db`,
`<HOME>/.taskloom` when it is unset (HOME, USERPROFILE on Windows). The
system's own answer for the account's home (`Os::user_home`) is used only
where HOME itself is unset. An agent's session sets HOME to a home of its
own, so a launcher that does that must pass TASKLOOM_HOME (ctxloom does);
tests set TASKLOOM_HOME or HOME. The home's config (`~/.taskloom/config.yaml`)
follows TASKLOOM_HOME's parent when it is set (so a relocated HOME moves neither), else HOME. `project_registry::Environment` carries `home` (config)
and `data_dir`; `tasks_lib::Builder::home` implies `<home>/.taskloom` unless
`data_dir` names one.

taskloom's data has a directory of its own, `~/.taskloom` (the owner's
ruling, 2026-12-30), and no longer lies among ctxloom's files in
`~/.ctxloom`, which keeps ctxloom's sessions, locks and worktrees per
project. A container is mounted `~/.taskloom/projects/<project>/` and nothing
else of it. `TASKLOOM_HOME=~/.taskloom` and no variable at all find the same
files, the config's too. `tasks_lib::Taskloom::older_dir` is `<HOME>/.ctxloom`
(the account's home where HOME is unset), whatever TASKLOOM_HOME says.

`taskloom manage migrate home [--dry-run] [--from DIR]` is the one thing
that moves a list there (`tasks-lib`'s `migrate.rs`, its translation in the
binary's `migrate_home.rs`); no other command runs it, the first command of
a new build included. It is ALL OR NOTHING (the owner's ruling, 2026-12-30),
and only one place is ever valid: `~/.taskloom/projects` is made by one
rename, last.
1. Everything is looked at and locked (the older registry's lock and every
   list's `state.db.lock`, held to the end): a list in use, a link where a
   list or a project directory is, a name that is no id holding a list, a
   directory that cannot be read, a directory registered for two projects, a
   registry this build cannot read, something already in the new place, a
   list and a list set aside both. Every obstacle is named in one answer
   and nothing is changed (exit 48). Room is not asked up front (the seam
   has no way): a full disk fails step 2, before any old list is touched.
2. Each list is copied whole as committed (`SqliteStores::copy_store`: never
   opened through the library, so an older format or a ledger behind this
   build's is copied as it is, never migrated or backed up on the old side)
   into `~/.taskloom/.projects.preparing`, and checked: read back equal,
   SQLite's integrity check, the records of EVERY table equal in the source
   and the copy (whatever the format), and the export of old and copy equal where
   this build can export the old list. The answer says for each list which
   (`checked`): every list the installed build wrote has its ledger behind
   this build's, so only bytes and integrity were compared. Side files that
   are taskloom's (`state.db.pre-*` and their log files, the export and
   digest of a crossing) are copied, never moved; the lock, its holder's
   record and a list's own log and shared memory are not. The registry with
   its old names is written new. A prepared directory a killed run left is
   removed and made again whole.
3. The old registry is set aside first (`index.yaml.moved-<UTC time>`, a
   note directory `index.yaml` in its place), so an older build fails at
   every project, those without a list included. Then each old list is
   renamed `state.db.moved-<UTC time>` (and its log and shared memory
   `state.db-wal.moved-<UTC time>`, `-shm`) and a DIRECTORY `state.db` with a
   `README.txt` naming the new place put there at once (made whole
   beforehand; it also says how to go back by hand). Only the exact names a
   move writes are read as a list set aside (`state.db.moved-` and 16
   characters): SQLite's own `state.db.moved-<time>-wal` is not; more than one
   file set aside, one of no bytes, one with no migrations ledger, or one that
   is a link is a named obstacle, never a choice. A build that opens that
   path meets the directory: this build refuses it as
   `task-store-sqlite-moved`, an older one fails in SQLite; neither starts
   an empty list.
4. One rename makes the prepared directory `~/.taskloom/projects`.
Once the new place is there, `project-registry` refuses the older directory
by name (`project-registry-moved-away`), whatever TASKLOOM_HOME says. Until
then it refuses every way in
(`project-registry-not-moved`, naming both places and the command):
resolving a project, a survey, every writer through the registry's lock and
write (`manage doctor heal` and the rest), a rename; where the data
directory is a `.taskloom` whose `projects` is not there while
`.ctxloom/projects` holds `index.yaml` or any project directory with a
`state.db` of any kind (a link and a directory count; an older directory
that cannot be read is refused, not read as empty). A `TASKLOOM_HOME` that
is no `.taskloom` is not concerned. A move run again after a kill takes as
a list's source its `state.db` where that is a file, else the file set
aside, and goes on from step 1. How each kill ends: the prepared directory
is rebuilt; an old taskloom that wrote to a list before it was set aside is
in the copy made then; an old taskloom that made a list in the gap between a
file's setting aside and its note leaves a project with both, which is
named (`tasks-lib-migrate-both-lists`) and decided by nobody; a connection
that ignores the lock can still write into `state.db.moved-*` after the
move, and the answer says so. A move finished is run again in no time: it
opens no note directory. Nothing is deleted; ctxloom's `sessions`, `locks`,
`worktrees`, `keys` and `seal.key` are never entered. `--from` names the
older directory, an error where it is not there (the default not there is
"nothing to move", exit 0); a `TASKLOOM_HOME` still naming the older
directory is the same place and is refused (`tasks-lib-migrate-same-place`).
The JSONL task logs (`<data dir>/tasks`, Go's) are not moved. The project-
registry crate is kept byte-identical on the pin branch
`ctxloom/own-home-on-9aec7f7` (angzarr 82f01b8), which ctxloom's installer
compares.

### The project registry, `<data dir>/projects/index.yaml`

Taskloom's file, and every write to it is taskloom's: ctxloom changes it
only through taskloom's verbs (`manage doctor unbind`), never by editing the
text. It is a tidemark-versioned YAML file (`project-registry`'s `index.rs`,
through rust-support's `tidemark-yaml`), the stamp under the root key
`schema_version`, at version 2.

- A file with no stamp is version 0 (tidemark's rule); the steps 0 -> 1 and
  1 -> 2 are the stamp alone (version 2 adds the optional `aliases` table, old
  id to current id, empty in every older file). A newer version is refused,
  typed: `tidemark-files-migrate`, the file left as it is.
- A read migrates in memory and never writes (owner ruling, 2026-12-05). A
  write taskloom makes anyway (registering a project, `doctor heal`,
  `repoint`, `unbind`) edits the file in place, keeping every byte it does not
  change (comments, layout) and stamping the current version; a file carried
  up a version is first copied to `index.yaml.pre-<version>`. A registry that
  is not there is made through tidemark's create path.
- `manage doctor rename <old> <new> [--yes] [--dry-run]` renames a project's
  id: its whole directory under `projects/` and its registry entries move to
  `<new>`, and `<old>` stays an alias that resolves to it (pinned, in
  CTXLOOM_PROJECT_ID, or in a marker); the marker is not rewritten. Refused
  (48) while a store is open (`state.db.lock`, probed with a try-exclusive that
  lets go at once) or a session's lock under `locks/` is held (probed shared,
  never exclusive). The directory moves first, the registry is written second
  and a failed write moves it back; running it again finishes an interrupted
  one. Any write of the registry carries a version 1 file up to 2. It moves
  taskloom's directory only: with the data in `~/.taskloom` ctxloom's own
  directory of the project (`~/.ctxloom/projects/<id>`: sessions, locks,
  worktrees) is ctxloom's to move and to look at for sessions in use (a
  `locks/` under taskloom's directory exists only while the data is still
  at the older place), and removing a project whose directory is gone
  (`manage doctor orphans remove`) deletes taskloom's directory alone.
- Strict: a key this version does not know is refused, never kept.
- A new entry's timestamps are written quoted (a string, as the form writes
  one); entries already in the file keep their bytes.
- `manage doctor unbind <project-id> [--yes] [--dry-run]` takes out every
  entry for this directory's identity root that names a project other than
  `<project-id>` (which need not be registered), under the registry's lock:
  the marker, `<project-id>`'s entries and other trees' entries stay. A
  preview unless `--yes`; nothing is written when no other project is
  registered for the root. It is ctxloom's re-bind of a root whose repository
  was deleted and made again.

Every open of a store to write takes `state.db.lock`, beside it, SHARED, and
holds it while the store is open, waiting up to 10 s for an exclusive holder;
a migration takes it EXCLUSIVE (`ExclusiveLock`) and never waits. A refusal is
`task-store-sqlite-held` (args `lock`, `holder`: the holder's pid and command
line from `state.db.holder`, or `unknown`; the record is advisory and the
latest taker's) inside the envelope's `angzarr-ports-store-unavailable`; a
lock that cannot be taken at all is `task-store-sqlite-lock` (`path`,
`ext_err_txt`). Read-only opens (`open_existing`, the check, the export) take
no lock and make no file, and the lock is taken after the refusals,
so a refused store stays byte for byte. `flock` conflicts between open file
descriptions even within one process: a process holding the exclusive lock
opens the store through it (`SqliteStores::open_through`), never by taking it
again. Stop every taskloom before a migration: a process of a build without
the lock is not seen.

`taskloom manage store export` writes a project's database whole to stdout
as angzarr-store-transfer's records (every row in proto3's JSON mapping, the
tasks' payloads expanded through `tasks_lib::DESCRIPTOR_SETS`), for carrying
it to a build of another proto generation. Under json each record is one
envelope line (`taskloom.cli.v1.StoreRecord`, the record as its `value`);
under `--format text` each is a human line, never JSON. Nothing is said on
stderr but a failure under text; under json a failure is the error envelope.
`manage store fold-digest` writes one line per stream (the task streams, then
the schema stream, in the store's order: cover, head and, for a domain that
takes a snapshot, state), as angzarr-embedded's `Kernel::fold_digest` folds
it: an envelope line (`taskloom.cli.v1.FoldDigest`) under json, a human line
under text, after a header line (angzarr's `{"header": {"format":
"angzarr-fold-digest", "schema_version": N}}`); two builds' digests of one
store's crossing must agree in their values. `manage schema export` is tagma's syntax as text, and under json one
`taskloom.cli.v1.SchemaExport` envelope whose value is that text. Plans are
files, so they have no stream and no line.
The export is `store-cli` over `project-application`'s `Projects::export`
and the `StoreExport` port, which task-store-sqlite implements: core's
`Export` port is the store's own (every row, as a list), and `StoreExport`
is the path-level command around it (the refusals of every open, then the
ledger, then the read-only open), so the two are not duplicates. Before it
opens anything the export refuses what every open refuses (an older build's store, one from before angzarr-embedded), and then a ledger
that is not exactly this build's migration set
(`angzarr-store-transfer-ledger-not-the-builds`); it migrates, backs up and
writes nothing. Run it on a copy (`VACUUM INTO`): a store with outbox
entries still to deliver is refused.

`manage store import` is the crossing (the owner's P1 ruling, 2026-12-11):
for every project the registry names (each once, in its order; `--project`
crosses that one alone), a store an older build wrote is carried to this
build's format from that build's `manage store export` and `manage store
fold-digest`, written beside the store as `state.db.export.jsonl` and
`state.db.digest.jsonl` (its json envelopes, unwrapped on reading). The
export is checked whole, landed in a fresh store (`state.db.crossing`),
folded as `fold-digest` folds, and compared with the older digest through
angzarr-store-transfer's `compare_digests`; only when every stream agrees
(`all_equal`: a stream with no state to compare never counts) is the old
store moved aside whole (`state.db.pre-crossing`, with its `-wal` and
`-shm`; never overwritten: `task-store-sqlite-backup-exists`) and the fresh
one moved into its place. Anything short of that removes the fresh store and
leaves the old one as it was (`tasks-application-digests-differ`, 48). A
store of this format, or none, is left as it is. A line a project
(`taskloom.cli.v1.StoreCrossing`: `project`, `store`, `outcome` crossed,
current, absent or not-crossed, and for a crossing its `backup`, `records`
and `streams`), a failure on its own line; every project is tried, and the
exit is the worst. The port is `StoreCrossing` (task-store-sqlite), the use
case tasks-application's `CrossingService`, the projects
project-application's `Projects::stores_to_cross`. taskloom's aggregates
take no snapshot, so neither digest holds a state and no stream compares
equal yet: a real crossing refuses until the owner decides how the
digests are to agree.

There is no unit of work: each handling step is one atomic write. The
kernel owns retries (angzarr's owner ruling, 2026-10-31): a command that
loses the race at its write is re-run on the new head, and a store that
could not say is tried again, under angzarr-embedded's `OnRetryable`
(`KERNEL_RETRY`, in taskloom's shape: `kernel_runner::backoff`), its waits
on taskloom's `Delay` and `Jitter` ports (`Ported`), so tests stay exact.
Every context sends its commands through kernel-runner's `Runner`, which
gathers the dead letters each call answers (angzarr-embedded's
`DeadLetter`) and hands back the domain's refusal typed, or why the
command was not decided (`Unrun`), for the context to report as its own
error. A command that depends on the task
as it is is sent at the head it read, so a write landing between is the
kernel's stale answer, and taskloom reads and shapes it again. Domain, projector and use-case tests run through
angzarr-embedded's kernel over angzarr-ports' `MemoryStore`, as the binary
runs over SQLite.

## Co-developing angzarr or tagma

angzarr (one workspace: core, angzarr-embedded,
angzarr-build, the markup domain layer generator, with angzarr-codegen;
github.com/angzarr-io/angzarr) and tagma are git
dependencies pinned by full commit in Cargo.toml, so a fresh clone builds
with no sibling checkouts. To change a backend and this workspace together,
use `cargo local-pins` (a separate tool): it writes the gitignored
`.cargo/local-pins.toml` (`[patch."<url>"]` path entries) onto the sibling
checkouts' working trees, found through `~/.config/angzarr-dev/repos.toml`
(tagma's checkout is `~/workspace/kvtag`,
so both are registered there) or the usual places. CI, a fresh clone and the
pre-commit gates never read it. `cargo local-pins clear` removes it and restores
Cargo.lock, which cargo rewrites while the patch is on: never commit it that
way. `cargo local-pins repin` moves the pins (every manifest's rev and
Cargo.lock) to the siblings' HEADs. The shared dev module (rust-support's
`tools/dev`; its README is the reference; link it once per clone with
`tools/dev/install.sh <this checkout>`: `.dev`, gitignored; the justfile's
`mod? dev '.dev'` is optional) does the rest: `just dev::doctor` says what was
found, `just dev::land` prints (and with `--go` performs) the push order, and
`just dev::pins-check` (pre-commit) and `just dev::pins-reachable` (pre-push)
refuse a path-based commit and a pin that is not on its remote.

The angzarr pins are one commit of one repository, 70b81a4 of
github.com/angzarr-io/angzarr (main: ports, yaml, store-transfer, embedded and its
router, angzarr-build). The generic substrate is rust-support's, every crate
at one full commit, 3d2555a: `coded-diagnostic`, `presentation`, `os`,
`file-system`, `file-lock`, `cli-support`, `exit-code` and `duration-text`.
They move together; the lock holds one of each.

## Exit codes follow rust-support's convention

Every command ends with an `Exit` of rust-support's `exit-code` (re-exported
by `cli-support`); there is no other exit-code table. Every success exits 0,
or 16 under the global `--detailed-exitcode`; a failure (the command tried
and something broke: a store, a write, an output) 32; a decline (a usage
error, a removed spelling, a request the content or the state forbids: no
such task, a permit in use) 48; a `check` that examined the store and found
violations 49. A preview (`--dry-run`, or no `--yes`) that would change
something is the success "would change" (17 under `--detailed-exitcode`,
0 without): `manage schema declare` when the rules would change, `manage
schema permits remove` when the permit would go, `tasks prune` when a task
would be taken, and `manage doctor heal`, `repoint`, `unbind` and `orphans remove`
when the plan holds changes; a preview that would change nothing is ok. A
usage error is 48, never clap's 2; help, `--version` and a
bare group's help are successes. Each error type says its class by
implementing `ExitClass` (the core's in the application crates, with
`exit-code`; the adapters' in the CLI crates); a new error variant is
classified in its `exit()`, which every match must name. The convention's
text is rust-support's `docs/exit-codes.md`.

## A new store's tag rules are the general default

A store's schema stream is seeded at its first write with `GENERAL_SCHEMA`
(`tag-rules`' `template.rs`, also exported as `SEEDED_SCHEMA`): the small,
project-neutral tag set, `area:` open. The ctxloom project's set is the
named template `CTXLOOM_SCHEMA`, and `taskloom manage schema init
[--template general|ctxloom] [--area <key>]... [--yes]` (a person's
command, a preview unless `--yes`) declares one on a store, adding only
what it lacks; `--area` closes `area:` to those keys. It records the same
`SchemaRetagged` event as `schema declare`. A store with a schema stream
is read as it holds it, so changing a template never changes an existing
store; the pre-F6 migration (`StoreRules::allowlisted`) is pinned to
`CTXLOOM_SCHEMA`'s permits, the set every store was then seeded with. A
test that needs the ctxloom vocabulary (`triage:exposed`, `landed:`,
`sig:`, `repo:`) declares `CTXLOOM_SCHEMA` on its store
(`FakeStores::permitting_every_tag` does).

## Errors are localizable: a code, args, and an en-US message

Every error and rejection implements `coded_diagnostic::Diagnostic`.
No English crosses (angzarr decision 14.37): an error's `Display` is its
code and args (`coded_diagnostic::display`: ` name=value`, a
text value quoted where it would not parse back), a third party's text
(the OS's, a parser's, clap's, Fluent's) is the arg `ext_err_txt`, and
presentation shows a diagnostic no catalog knows as its code and args.
English is the catalogs' alone: a test that holds it to Go's renders it
from them (presentation's `english_for!`, behind its
`test-support` feature, on through a dev-dependency). No code
spells its crate's name (the owner's ruling, 2026-11-02: names by
reflection): a code is written `code!("suffix")` (coded-diagnostic's
macro, which prefixes `CARGO_PKG_NAME` and a dash), so a renamed crate's
codes follow it. A new variant needs a stable code, an en-US message in
the crate's `locales/en-US/messages.ftl` under the code's suffix alone,
using exactly its args, and a sample in the crate's `diagnostic_samples()`.
The crate's `build.rs` calls `coded_diagnostic::build::catalogs()` (a
build-dependency on coded-diagnostic with its `build` feature), which
writes the catalog to `OUT_DIR` with every id under the package name. The
crate's catalog tests check messages and samples both ways, and that every
code is under its name (`coded_diagnostic::catalog::check`). A test asks
which error it has by its typed variant (`matches!`), or by the code of a
typed error of another crate's (`TaskRejection::NoTask.code()`), never by
a code spelled out.

`diagnostic_samples()` is test-only API, so it is no part of a binary:
`#[cfg(any(test, feature = "test-support"))]` on the function and its
re-export, where `test-support` is the crate's own feature (declared in
its Cargo.toml, enabling nothing else). The crate's tests see it through
`cfg(test)`; another crate's tests (tasks-lib's and the binary's
every-diagnostic catalog tests) list the crate again under
`[dev-dependencies]` with `features = ["test-support"]`, which no build of
a binary turns on. Any other API only tests use goes behind the same
gate: `#[cfg(test)]` when only its own crate's tests use it, the
crate's `test-support` feature when another crate's do (os's `fixture`,
`Mode::PRIVATE_DIR`, `Flavor::program_file`, `Flavor::startup_vars`,
`own_group` and `ctrl_break`).

Each crate with diagnostics exports its embedded en-US catalog as `EN_US`:
`(env!("CARGO_PKG_NAME"), include_str!(concat!(env!("OUT_DIR"),
"/en-US.ftl")))`, its name and the generated catalog. The composition root assembles the binary's
catalog from every crate's `EN_US` (presentation's `Catalog`), and the
driving adapters render with it: a diagnostic's catalog message in text; in
JSON everything an invocation says is one envelope on stdout (rust-support's
`presentation::Envelope`, through `cli-output`'s `Output`): the answer is its
`value`, notices its `notes`, a failure its `error` (a `Line`, `value` null);
a preview is the answer plus an INFO note coded `taskloom-previewed`. An answer that is also a failure (a check that found problems) is one
envelope with both `value` and `error` (`Output::answer_failed`). A new core or driven
crate's `EN_US` (or a platform crate's) joins tasks-lib's `catalog()` (beside
angzarr-embedded's, the angzarr-ports errors it forwards and
angzarr-store-sqlite's), and its samples tasks-lib's and the binary's
every-diagnostic catalog tests; a driving adapter's joins the frontends
the binary hands that `catalog()` (`catalog()` in its `main.rs`).

## Use `just`

`just build`, `just test` (cargo-nextest, required: a missing nextest fails
the gate), `just lint` (clippy, warnings denied) and `just lint-deps`
(cargo-deny) are the checks. Every gate is terse: a pass prints one `ok
<gate> (<scope>) <duration>` line; a failure prints `FAIL <gate>: <summary>
(full log: target/logs/<gate>.log)` and only the relevant extract (failing
tests' output, short clippy messages, the files rustfmt would change, deny's
errors, the mutation verdict and survivors). Read the log for the rest;
`VERBOSE=1 just <gate>` shows the full output. `just fmt` and `just
fmt-check` cover this workspace's crates only, never angzarr's crates
or tagma, whether pinned or patched onto local checkouts.

## Two flavours: default and `purge`

Purging a stream is behind angzarr's cargo feature `purge` (off by default:
a default angzarr build has no Purge API), and taskloom's own `purge`
feature, off by default, turns it on through the chain `taskloom` ->
`tasks-cli`, `tasks-lib` -> `tasks-application`, `task-store-sqlite` ->
`ports`, `angzarr-embedded`. The default flavour has NO prune verb (`tasks
prune` and the old `prune` are unknown subcommands, not refusals) and its
`TaskStores::Store` has no Purge bound; the `purge` flavour has the verb.
Gated: tasks-application's `prune` module (the use case, `PruneService`, its
requests and reports), tasks-cli's `tasks prune` command and its report,
and every test that purges a stream or runs the verb. Not gated: reading a
tombstone (the list projection, the watch) and the vocabulary (`PruneRefusal`,
the prune notices and their catalog messages, which every flavour's one
catalog holds: coded-diagnostic builds a catalog from one text per crate).

THE LOCAL DEFAULT IS `purge` (owner ruling 2026-11-27): `just
<build|lint|test|test-pkg>` build and test `--features purge` (and
`feature_rules` for the test run); `TASKLOOM_FLAVOUR=plain just <...>` runs a
gate in the plain flavour, which locally is for a diff that touches the
purge/plain split (build-flavours: tests are built with purge by default and
the plain flavour is tested on the purge diff). CI runs every suite in both (`.github/
workflows/ci.yml`). The binary's acceptance tests build the binary they run
with the flavour's feature (`main.test.rs`'s `binary()`), and
`test_the_default_build_has_no_prune_verb` holds the default build to having
none. Mutation runs are of the plain flavour (gates.just refuses a feature
rule there), so they need `TASKLOOM_FLAVOUR=plain`. There is no release
machinery in this repository: `just install` installs the flavour asked for,
purge by default, as plain `taskloom` (no suffix).

## The version is VERSION's, stamped by versionator

`VERSION` (no prefix) and `.versionator.yaml` (prefix `v`,
`dirty.ignoreUntracked: true`, `updates:` keeping the binary's
`crates/root/bin/taskloom/Cargo.toml` `package.version` in step) hold it;
`just show-version`, `set-version <v>`, `bump-patch|minor|major` and `bump`
change it. The binary's `build.rs` runs versionator (v0.3.0 or newer: `go
install github.com/benjaminabbitt/versionator@v0.3.0`) and passes the stamp to
rustc as `TASKLOOM_VERSION_STAMP`, so THE BUILD NEEDS VERSIONATOR ON PATH. The
stamp is the ctxloom family's one pattern (owner ruling 2026-11-27, a copy of
ctxloom's `stamp.rs`, `build.rs` and `unstamped.rs`), three forms: `v0.1.0`
for a TAGGED release (HEAD is the tag `v<VERSION>`, the tree clean);
`v0.1.0-<ShortHash>` for an untagged clean tree; `v0.1.0-<ShortHash>-
<YYYYMMDDTHHMMSS>` (the build's UTC time) for a tree with a TRACKED change (an
untracked file is no change). No `-dirty` word. versionator names no tag, so
`build.rs` also asks `git tag --points-at HEAD`. `taskloom --version` and
`taskloom version` and `taskloom manage version` (text and json) say the stamp, and the binary
refuses to start with one not of the shape (`taskloom-unstamped`, exit 32).
Anything that compares versions reads the `MAJOR.MINOR.PATCH[-pre]` alone, not
the hash or the time (ctxloom's `run_ports::newer`, its probe of this binary).
CI installs versionator (ctxloom/ci's `setup-versionator`); the mutation
run is made in a throwaway worktree that keeps `.git`, so a mutant's build
can stamp.

## This repository's tasks are in the Rust taskloom

The Rust taskloom is the global taskloom (the owner's switch,
2026-10-31): `just install` puts it in `~/.local/share/taskloom-rs/bin`,
which must come first on PATH, as `~/.zshrc` puts it; `.envrc` (direnv)
puts it first here too. On Linux the program installed is the static one
(musl, built by cargo-zigbuild; `scripts/static-binary-check.sh` refuses one
that names an interpreter or a shared library), so the same program runs in
any container image; it needs zig, cargo-zigbuild and the musl target. It
serves no MCP. Run `taskloom` and not
`~/go/bin/taskloom`, which writes a log the Rust store never reads.

## The git-hook gates are in gates/; the justfile gives their parameters

The gates and their recipes are `gates/gates.just` and
`gates/lefthook.yml`: the justfile imports the one and lefthook.yml extends
the other. The justfile keeps taskloom's parameters for them
(`mutation_thresholds`, `workspace_wide`, `staged_tree`, `feature_rules`,
`features_prepare`) and its own `build` and `lint`; their tool configs are
`deny.toml`, `.gitleaks.toml` and `.cargo/mutants.toml`. `just
hooks-install` installs the hooks, once per clone (every worktree shares
them), and again after a change to the gates names a new hook
(`gates/MIGRATING.md`). They came from the shared gates repository that
annals and ctxloom-rs still link; a change here does not reach them.

lefthook runs the gates one at a time, stopping at the first failure, and
shows each gate's pass line and any failure's extract. Gates 1 to 5 run at
pre-commit, and pre-push runs the push's tests (`just push-check`).
Mutation (6) runs in no git hook: it runs while tests are written and
judged, at the end of an unattended run, and in the scheduled CI full pass.
A failing gate is a
finding: fix the cause and commit again; never `--no-verify`, and never
weaken a gate to get through.

1. **fmt** formats the staged `*.rs` files in the index (`just
   fmt-staged`) rather than refusing an unformatted commit. A fully staged
   file's working copy gets the same content; a partially staged file's
   working copy is left exactly as it was, and named (`partially staged:
   <file> is committed formatted; its working copy is left as it was`).
   `just fmt-check` is the check for CI and manual runs.
2. **secrets**: gitleaks over the staged changes (`.gitleaks.toml`). A fake
   secret in a test ends its line with `gitleaks:allow`.
3. **clippy**: `just lint`, including the core's purity rules
   (`crates/core/clippy.toml`).
4. **deps**: `just lint-deps`, cargo-deny (`deny.toml`).
5. **tests**: `just test-staged` tests the changed crates and their
   dependents in the staged tree (HEAD plus the staged diff, a sibling
   worktree of the checkout); a staged `workspace_wide` file tests the whole
   workspace.
6. **mutants** (no hook; by hand and in scheduled CI): `just mutants-push`
   mutation-tests what each ref given on stdin, as git's pre-push refs,
   adds with Cherenkov (debugger-driven mutation testing,
   `~/.cargo/bin/cherenkov`, gdb 14 or later; owner ruling 2026-11-27, the
   shape angzarr's gate has) over the non-test `.rs` files changed from the
   remote's tip of that ref, or for a new branch from its merge base with
   the default branch, to the commit pushed, holding new logic to its
   tier: every
   hand-written tier (domain, read models, ports, application and adapters)
   90% or more; the composition root is listed but not held (the justfile's
   `mutation_thresholds` has every tier); the generated wire code is
   excluded (`.cargo/mutants.toml`). Each mutant runs only its own crate's
   tests (`--test-workspace false`, under libtest's `cargo test` in the
   debugger): a dependent's tests, the binary's acceptance tests included,
   kill nothing, so a crate kills its own mutants. The run is scoped BY
   FILE, a `-f` for each changed file, never `--in-diff` (seen to mutate
   files outside its diff): `_cherenkov-judge` converts Cherenkov's events
   with `gates/cherenkov-outcomes.sh` (killed is caught, timeout counts
   killed; survived, `not-called` and `not-reached` are missed; unviable and
   `unsupported` count neither way, the latter listed and said) and FAILS,
   never passes, on a mutant judged outside the changed files (exit 5), an
   `error` or unknown verdict (1), a tree changed beyond `target/` (7), a
   changed file planned by `cherenkov plan` but not by the run (8, not
   built), a red baseline (4), a Cherenkov that fails before a verdict (1) or
   one missing from PATH. `*.test.rs` is excluded by `.cargo/mutants.toml`;
   its conversion's self-test is `scripts/cherenkov-outcomes.selftest.sh`. A mutant judged equivalent or untestable gets
   `#[cfg_attr(test, mutants::skip)]` on its function, with `mutants` a
   dev-dependency (`mutants.workspace = true`, so nothing new is linked)
   and a one-line comment above it saying why; never an exclude in
   `.cargo/mutants.toml` or a lowered threshold. Cherenkov runs in a
   session of its own (`setsid`), and whatever it leaves running (a
   process a test spawned whose stop a mutant broke) is killed and named
   in the gate's log; the verdict does not change. The last run's events and converted mutants.out (outcomes.json,
   missed.txt) are kept in target/logs/mutants-push/. Red
   tests fail it on every branch (no mutant can be judged against failing
   tests), as does a run that found mutants and tested fewer, and a run
   that found mutants and judged none of them at all (every one unviable):
   a mutation run that judged nothing has shown nothing. A tier all
   unviable beside one that judged passes, its row saying "none judged"
   (ctxloom rulings 120, 124: the whole run's rule). The verdict is
   `_mutants-verdict` in `gates/gates.just`, inline jq over the converted
   `outcomes.json` (cargo-mutants' shape) (`outcomes[]`, `total_mutants`) and its exit code, no
   log read; its self-test is `scripts/mutants-verdict.selftest.sh` (`just
   selftest`). No feature rule reaches a mutation run: every mutation
   recipe refuses a non-empty `feature_rules`, and a crate whose tests need
   a feature of its own turns it on through a dev-dependency on itself
   (ctxloom rulings 99/105).
   `just mutants-staged` runs the same judgement over the staged diff, by
   hand, before committing, and `just mutants-all` over the whole workspace
   at HEAD (the full pass; weekly in CI, `.github/workflows/mutation.yml`).
   `just mutants-purge BASE` is the purge flavour's own mutation run (owner's
   ruling, 2026-11-27: not a step of any gate, CI or the close-out): Cherenkov
   with `--features=purge` over the files of BASE..HEAD that
   `scripts/purge-files.sh` lists, in HEAD's tree checked out alone (non-test files with `cfg(feature =
   "purge")` and the modules they gate), judged by `_mutants-verdict` as the
   rest (it takes no extra argument now: `cherenkov plan` lists mutants).
