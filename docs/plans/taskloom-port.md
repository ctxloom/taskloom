# Plan: finishing the taskloom port

`--global` was removed (owner ruling 2026-11-03): read another project with
`--project <id>`, in a shell loop for several; the old flag prints `removed:
use --project <id> per project`. Mentions of it below are history.

Command names below are the port's, Go's own (`list`, `status`, `lint`, `plan`,
...). Since the CLI consolidation the commands are noun-verb: `tasks list`,
`tasks set`, `tasks check`, `plans`, `manage schema ...`, `manage migrate
...`, `manage doctor ...`, `manage project show`, `manage version` (also the top-level `version`, the companion standard's verb); the old
names print `removed: use <new command>` and exit 48.

Written 2026-10-20. The Go taskloom is `cmd/taskloom` and
`internal/shared/tasks` (with `internal/taskloom/{config,engine,workdir}`) in
the Go ctxloom repository; about 12.9k lines. This plan ports it onto annals
and angzarr here.

Superseded in part (2026-10-30): taskloom has since moved off annals onto
angzarr-embedded and angzarr-store-sqlite
(`taskloom-on-angzarr-embedded.plan.md`). What this plan says of annals'
kernel, annals-store-sql, units of work and `PurgingStore` describes the
port as it was; the crates' docs and CLAUDE.md describe it as it is.

Superseded in part (2026-10-30, the owner's ruling): taskloom is CLI-only.
It serves no MCP and registers nothing: `taskloom mcp` (tasks-mcp) and
`taskloom manage` (registration-cli, registration-application,
agent-configs and the `AgentConfigs` port) are gone, and with them their
Go parity fixtures. Agents use the CLI; the loadout's fragment carries the
rules the MCP instructions did, and `taskloom schema` prints the tag
schema the `taskloom://tag-schema` resource did. What this plan says of
them below is struck where it described the port, and left in "Decided"
as the record of what was decided then.

The port lives in `github.com/ctxloom/taskloom` (Decided 16). Steps 1 to 7
are done: the importer, healing and repointing, tags on tagma, the
companion contract, the remaining commands, priority, and `watch` (MCP and
`manage` were done and then dropped, 2026-10-30; `run` was dropped: picking a task and launching an
agent on it is ctxloom's). What remains, in order: project and team data
out of the code, a local build, git dependencies, then parity and the
cutover ("What remains").

## Where it stands

- `proto/ctxloom/tasks/v1/tasks.proto`: the task aggregate, its commands and
  events. Its tags are tagma's `tagma.v1.Tag`. Events carry the values the
  task holds after them, never a change to recompute: apply only assigns
  (angzarr's convention, its `operations/error-recovery.mdx` and
  `FundsDeposited.new_balance`).
- `core/wire/tasks-proto`: the tasks domain's wire types (`ctxloom.tasks.v1`),
  generated from that proto.
- `core/domain/tasks`: decide and apply for add, set-status, edit, retag and
  remove, with localizable rejections.
- `core/read-model/task-lists`: the list projector (it keeps no cursor
  across streams: ruling D7; the watch's per-stream cursor, 2026-11-03,
  is under `WatchService` below),
  caught up over the sync store port, or over the async one's read-only
  unit of work, one moment of the store. It keeps, per stream, its last
  projected sequence and its first event's fingerprint (the cause, a
  command id, and when it was recorded), so a task minted on a harp a
  prune freed, whose stream restarts at sequence 0, is seen as a new
  stream and listed, even when the prune, its purge and the mint all
  landed between two catch-ups; a stream read back with no events lists
  nothing. It names each task a prune removed whose stream is still held
  (`unpurged`), for a prune to finish. A catch-up drops each task whose
  stream the store no longer holds, and forgets the stream: a prune that
  landed whole since a long-lived list last read.
- `core/ports/ports`: project identity and its survey (`ProjectAdmin`), the
  store opener, `PurgingStore` (a store whose store and units of work
  implement annals' opt-in `AsyncPurge`, as SQLite's do), `WatchedStores`
  (a store's change token), names, the clock, command ids, waiting with
  jitter, configuration, Go's task logs (`JsonlTaskLogs`), the store's
  integrity check (`StoreCheck`). Every port future, and every use case's, is `Send`, so
  a server can spawn them; project identity is synchronous and blocks on
  the registry's lock, so an async server calls it through
  `spawn_blocking`.
- `core/application/tasks-application` (since Phase F, each use case a
  unit over only its ports, composed by one `Service`: see CLAUDE.md, "A
  context's application crate"; its commands run through
  `kernel-runner`): add, status, edit, tag, list,
  show, summary, statuses, tags, lint, prune and import, and the tag schema
  (which `tag_schema` answers, resolving no project), write-time
  admission and tag queries. An add mints a harp and re-mints on
  `TaskExists` (100 tries, a fresh command id each); on annals'
  `Recovery::Retry` the same command id runs again in a new unit after
  capped exponential backoff with full jitter (10ms doubling to 1s, 10
  attempts). A status change, an edit and a tag resolve their project as a
  read does (no project, or no store, is no task). Every read goes through
  one scan of the project's live tasks, or with `--global` every project's
  with a store (by project id, then harp id, as Go's); with no project,
  outside any work root (no git repository), it reads
  every project and says why, as Go's does, and inside one it reads
  nothing. A list takes statuses and the classes `@open` and `@terminal`,
  a term, a tag query, `--all`, `--limit` and `--compact`, and hides
  terminal and Deferred tasks unless `--all` or a status is given, saying
  on stderr what a search's default view hid and what a limit left out.
  `show` needs every id found (and, across projects, held once); `summary`
  counts every task whatever a listing would filter; `statuses` is Go's
  five then every other in use; `tags` counts active and total over what
  its filters select, the schema's hidden tags left out; `lint` (Go's
  `internal/shared/tasks/lint`) sweeps every task and the schema's
  formulas, each finding a diagnostic, and exits 49 on a violation (fatal findings) or 48 when
  it checked no target.
  - Prune (`PruneService`, opt-in on a `PurgingStore`) is Go's: it selects
    live tasks by status (at least one; Done by default), by their status
    last changing strictly before a cut (Go's `agebound`: a span in
    jiff's friendly grammar (`duration-text`: `30d`, `12w`, `1h30m`), or a `YYYY-MM-DD` date at
    midnight UTC; 7 days by default), and by an optional tag query, in the
    order added. Without `apply` it reports; with it, each task is removed
    (`TaskRemoved{PRUNED}`) in a unit of work that first reads the task
    and declines if it no longer qualifies (moved, retagged, removed or
    purged since the selection), then its stream is purged in a unit that
    first checks the stream still holds the removed task, so a task minted
    on the freed harp meanwhile is never purged; both retry as a command
    does. It reports the events purged (the removal included, as the store
    counts them; a report predicts the same), the tasks left, and every
    dangling reference a survivor holds: a tag carrying the harp as a word
    (`relates:<harp>`), or the harp as a word of its text or trigger.
  - `WatchService` (its own trait beside `TaskService`): a watch resolves
    its project as a read does and holds the store's change token
    (`WatchedStores`: angzarr-ports' `ChangeToken` and the handle that
    answered it); each poll reads the token, no stream, and answers
    whether it moved. Ruling D7 as the owner cut it (2026-10-30) kept no
    cursor, because nothing outside the process read one; the owner
    reversed that on 2026-11-03 (consolidation slice D): `heads` and
    `after` read the task streams through `EventStore::covers` and
    `read` in one read unit, from a map of stream to next sequence the
    caller holds (`Positions`), and answer each new event with the task
    as it left it, or `Expired` for a stream shorter than its position or
    gone (pruned, and maybe minted again; a stream minted again as long as
    before cannot be told from the old by its sequence). Nothing numbers
    across streams, so lines are ordered per stream only. A commit no
    task stream sees moves the token and writes no line. A project with
    no store is an unknown project to the CLI (exit 48). The binary's
    in-process watch tests force a prune whole, its halves apart, a mint
    on its freed harp and a commit no task sees between polls, tick by
    tick.
- `core/application/project-application`: `show`, `heal`, `repoint` and the
  orphaned databases, planned from the port's survey; it depends on no
  tasks crate. The marker is authoritative and the registry heals toward
  it. A second live tree holding the same id (a clone with the committed
  marker) is the same project (Decided 4): `show` lists it under
  `shared_with`, information and not a problem, and `heal` registers the
  tree beside it. `repoint` onto an id another live tree holds needs
  `--share`, unless the tree already resolves to that id. A change is reported, and made only when asked, under the registry's
  lock and only while a fresh survey matches the one it was planned from.
  `heal` first checks the resolved project's database through the
  `StoreCheck` port and reports damage as an unresolved finding (the
  store's diagnostic), never repaired; no database is no damage, and a
  check that cannot run fails the heal before anything changes.
- `adapters/driven/project-registry`: the work root, `.project-id` (adopting
  Go's `.ctxloom/project-id` on a write), the registry in Go's schema, and a
  mint under `index.yaml.lock` that re-checks first, so racing first writes
  bind one id. A read never mints. Resolution reads the marker first, then
  Go's older marker, then the registry (Decided 8). A linked worktree with
  no marker of its own is its primary checkout's project, found through
  git's common directory (the `.git` file's `gitdir`, then its
  `commondir`), and is bound and marked there, never in the worktree; one
  whose git directory is gone is an error, as in Go. The lock is
  file-lock's (below). It also implements `ProjectAdmin`: the survey, and the
  changes (markers, registry entries, and removing
  `~/.ctxloom/projects/<id>/`, never through a link).
- `adapters/driven/file-lock`: ctxloom's advisory locks, taken as Go's
  `safefs` takes them, for any adapter to use (it is no port's: the
  registry takes it inside its own operations).
  An exclusive `flock(2)` on a lock file, refused when it is not a
  regular file; taken again when what it was granted is no longer the file
  at its path (Go's `takeCurrent`, 16 tries: lock protocol 2); waited for
  at most 10s, then refused naming the lock. Go's `sessions.WithFileLock`
  (the sidecar lock for a file ctxloom does not own, under the reap
  interlock) is not ported: only `manage` took it, and `manage` is gone.
- `adapters/driven/harp-names`: harp-core behind the names port.
- `adapters/driven/jsonl-task-log`: Go's `~/.ctxloom/tasks/<project-id>.jsonl`
  behind the `JsonlTaskLogs` port, read only (not even its lock file). A line
  Go's fold would refuse (malformed, no op, an unknown op) refuses the
  whole log, as Go's fold does.
- `adapters/driven/task-store-sqlite`: annals-store-sql's SQLite store at
  the project's path, opened on first use and held, behind the store
  opener; it purges a stream through annals-store-sql's purge (a
  `PurgingStore`), and answers a watch annals-store-sql's change token
  (`PRAGMA data_version` with `total_changes()`), paired with the opening
  of the store that answered it. And `StoreCheck`, annals-store-sql's
  `integrity_check` (SQLite's `PRAGMA integrity_check`) on a fresh
  read-only open. The port is synchronous, as the project commands are, so
  the check runs on a runtime of its own on a thread of its own (the
  binary's caller is already on a runtime).
- `adapters/driven/system`: the clock, UUIDv7 command ids, tokio's timer and
  jitter.
- `adapters/driven/tasks-config`: taskloom's configuration behind the
  `Configuration` port, as far as the tag schema needs it.
- `adapters/driving/presentation`: the driving edge's presentation for any
  domain (Decided 9 and 10, "Driving adapters").
- `adapters/driving/tasks-presentation`: the tasks domain's shapes on the
  driving edge (`TaskJson`, each tag in its canonical spelling, hidden ones
  kept, and RFC 3339 instants; a compact row, a task with its project, a
  summary and a tag count, each Go's), and the tag schema's document
  (`SchemaJson`), written by the CLI.
- `adapters/driving/tasks-cli`: `add`, `status`, `edit`, `list`, `show`,
  `summary`, `statuses`, `tag`, `tags`, `lint`, `permit`, `revoke`,
  `permits`, `schema` (the resolved tag schema; a group whose default is
  `show`), `prune` (Go's flags and
  defaults, `--yes` to act; Go's report in text, one JSON document in Go's
  `pruneReport` shape, and on stderr, after a report that would take
  something, the exact command that applies it) and `import`, with
  `--config-set`, text and json in Go's shapes, its errors and notices
  rendered from the catalogs. It exports its commands (`Command`, run by
  `run` with the global flags and only the tasks service) and the global
  flags (`Globals`, whose `format` refuses yaml for every command but
  `loadout`) for a binary's own parser to flatten, and `parse`, which
  answers help and renders a usage error as the task commands do. Text hides the tags the schema hides; JSON keeps them, as
  Go does. Also the companion contract: `version` (`--format json` is
  Go's `{name, version, lock_protocol}`, the lock protocol file-lock's
  `LOCK_PROTOCOL`, 2, true of every lock file taskloom takes: the
  registry's, re-checked as Go's `takeCurrent` does) and
  `loadout`, Go's `cmd/taskloom/loadout.yaml` with the reviewed factual
  changes (Decided 11), printed in yaml alone (`--format yaml` is accepted by
  `loadout` only).
- `adapters/driving/tasks-watch`: `taskloom tasks watch [--since <cursor>]
  [--heartbeat <seconds>]` (hidden, as Go's, until the CLI consolidation
  listed it; Go's single `changed` line was replaced by slice D's, 2026-11-03).
  JSON Lines (presentation's `write_json_line`), every line with `v`:
  `primed` (the cursor now, or the one asked for), `changed` (one per task
  event: `stream`, `sequence`, `harp_id`, `task` {text, status, tags,
  removed}, `cursor`), `expired` and `heartbeat`. The cursor is base64url
  of `{"v":1,"project":<id>,"streams":{"tasks/<root>[@edition]":<next>}}`
  (a proposal pending owner review) and covers every line before it on the
  wire. The use case is polled each tick (100ms) and a tick that finds the
  token moved reads the streams. Exit 48 for a cursor that is malformed, of
  another version or another project's (before any state is read), and for a
  project with no store. It ends at SIGINT or SIGTERM (tokio's `signal` feature), as Go's (on
  Windows at Ctrl-C, Ctrl-Break, or the console's close, logoff or
  shutdown, as Go's os.Interrupt and SIGTERM there), never at a closed stdin (the VS Code extension starts it with stdin from
  /dev/null), and with why when a line cannot be written. Its tests drive
  every tick and script every poll; the binary's run it with stdin from
  /dev/null and see a second line from a live process.
- `taskloom run` was dropped (decided 2026-10-22): picking a task and
  launching an agent session on it is ctxloom's, not taskloom's.
- `adapters/driving/project-cli`: the `project` group (`show`, `heal
  [--yes]`, `repoint <project-id> [--share] [--yes]`, `orphans`, `orphans
  remove <id>... [--yes]`), text or one JSON document each, its errors and
  notices rendered from the catalogs, for any binary to mount; taskloom
  does, and ctxloom can, since it names no tasks crate.
- `root/bin/taskloom`: the binary, over annals-store-sql's SQLite store at
  `~/.ctxloom/projects/<project-id>/state.db` (CLAUDE.md, "Storage"). It
  owns the parser (the global flags, the task commands, and each group's
  `Subcommand` flattened beside them), parses first, and builds only what
  the command parsed uses: the tasks service for the task commands and
  `watch`, `Projects` for the `project` group. It mounts the `project` group over the project registry, and `watch`. Its tests are Go's
  `crossprocess_test.go` ported, each process separate on one database,
  and they build the binary themselves: 40 concurrent adds at a project's
  first sight (racing the mint and the migration; one registry entry), 20
  adds among 10 listings of a seeded project (every row a whole task of
  the final listing), the same at first sight, and 40 concurrent tags of
  one task. Reads create nothing: `list --project tpyo` leaves no trace,
  and `tag` where there is no project binds none. `version --format
  json` is fed to a port of Go ctxloom's boot-probe parse and its lock
  reaper's check, and `loadout --format yaml` is compared with Go's byte
  for byte. `prune` reports, then with `--yes` removes and purges, naming
  what dangles, each answer one JSON document.
- The companion text: the loadout document is a fixture
  `scripts/go-companion-fixtures.sh` extracts from the Go source (a Go
  test laid into `cmd/taskloom` with `go test -overlay`); the parity test
  holds Rust's copy to it byte for byte with the reviewed changes applied
  (Decided 11; since 2026-10-30 they include dropping its MCP server and
  carrying the MCP instructions' rules in its fragment), so a change in
  Go fails a test until the copy is taken up deliberately.
- The importer (`taskloom manage migrate tasks`, Decided 2): each Go record becomes the
  command that did what it did, run at the instant Go recorded it (annals'
  `Sampled.now`), so `created_at`, `status_set_at` and `deferred_since`
  keep Go's times with no proto change. Records replay in Go's fold order
  (a byte-identical repeated line once, then a stable sort by time), and a
  port of Go's fold decides what counts: a displaced duplicate add is
  reported unless a `repair` add names it (`repair_of`, Go's
  `anomalyKey`), a record to a harp with no live task is ignored, a retag
  changing nothing records nothing. A record's command id is a UUIDv5 of
  its line (annals' fact namespace, prefixed), so re-running finds what an
  earlier run imported, resumes one that stopped, and picks up what Go
  appended since. It binds no directory: the project is the log's id.
  It exits 32 when it left anything behind, naming each record and why.
  Its acceptance test compares the store task by task with Go's own fold
  (`scripts/go-fold`, laid into Go's package with `go test -overlay`) over
  synthetic fixtures, one per kind of record (`fixtures/jsonl-logs`);
  `scripts/compare-go-import.sh` runs the same comparison over copies of
  real logs. On 2026-10-21's logs (56 files, 23 non-empty, 6241 records)
  all 1162 tasks agreed on every field and a second run applied nothing;
  they held no duplicate add, repair, removal or repeated line, and two
  records out of time order, which the replay order puts right. Re-run
  with tags as tagma's: every task agrees, and all 5200 tags of live
  tasks parse.
- Healing and repointing: `taskloom manage project`, its acceptance tests the
  binary in a temporary home. A copy that forked its own id is repointed
  to the original's and finds its tasks, its own database then reported
  orphaned and removed by name; a lost marker is shown and healed from the
  registry; a linked worktree made by `git worktree add` shares its
  primary checkout's tasks and gets no marker; a second clone given the
  first's marker reads and writes the same tasks at once, `show` names the
  other tree as sharing, and `heal` registers it. `heal` over a database
  whose index was damaged in a copy (annals-store-sql's approach) reports
  the damage, code and args, in text and in the one JSON document, and
  leaves the file as it was; a sound database and a missing one are no
  damage.
- Tags on tagma. tagma's repository (github.com/benjaminabbitt/tagma)
  gains `proto/tagma/v1/tag.proto` (`optional string namespace`, `string
  key`, `optional string value`) and `crates/tagma-proto` (prost 0.14,
  generated at build time, conversions both ways with `tagma_core::Tag`,
  `PROTO_INCLUDE` for importers), and tagma-core a `Display for Tag`, the
  canonical spelling Go's port already had.
  tagma is the one tag model for taskloom, ctxloom and ltk alike: a later
  domain that tags (bundles, sessions, ltk rules) imports `tagma.v1.Tag`
  as `tasks.proto` does. Tags on `TaskState`, `AddTask`, `Retag`,
  `TaskAdded` and `Retagged` are `repeated tagma.v1.Tag`; the domain
  dedupes them by tag and sorts them by canonical spelling, as Go sorted
  its strings.
  - A write parses its tag strings (trimmed, empties dropped) and admits
    each it adds, as Go's `validateTag`, before resolving anything: the
    grammar, the operator words in any case, the reserved `tagma`
    namespace, a declared enum or range (non-finite refused) and
    `type=semver` (a strict SemVer 2.0.0 parser written here). Removed
    tags are never checked. A scalar target's new value displaces the
    task's old one in the application, before `Retag`: the retag is shaped
    from the task as the kernel loads it and sent at that head, STRICT
    (kernel-runner's `Runner::shaped`), so a write landing between is
    stale and the kernel loads and shapes it again, displacing a value
    another process set meanwhile too. Decide never reads the schema.
    Not taken: collapsing in decide, the command naming the scalar targets
    among its tags (`scalar_targets` on `AddTask` and `Retag`; parked in
    ctxloom-rs, `ba448dd`), which fixed a stale removal that a retry
    re-sending one command carried, a retry this shape never makes; and
    the schema as the domain's rules, which are versioned reference data
    whose version is stamped on every event, where the schema is a
    project's mutable configuration.
  - The tag schema (Go's `tagschema`): the seven facets, immutable, the
    default declaring nothing; Go's `DefaultTagSchema` is the baseline a
    project's declarations extend, the last of a facet and target
    winning. It comes through the `Configuration` port from
    `tasks-config`: `~/.taskloom/config.yaml`, then the work root's, then
    `TASKLOOM_CONFIG_*`, then `--config-set`, a layer's `tag_schema`
    replacing the list below it, as Go's does.
  - `list --tag-query`: tagma-core's postfix engine (postfix only, as
    Go's; an infix query is refused), over the listing's candidates
    with Go's presence tag, type declarations and SemVer comparator.
    Every operator agrees with Go's: `fixtures/tag-queries/cases.tsv` is
    answered by Go's own `filterTasks` (`scripts/compare-go-tag-queries.sh`,
    writing `go.tsv`) and tagma-core alike, and no tagma-core change was
    needed.
    An addition to Go's: **virtual tags**, a task's metadata read as tags
    in the reserved `taskloom` namespace (owner request, 2026-11-04), never
    stored. `query::select` is the one place they are derived, for `tasks
    list`, `tags list` and `prune` alike, at the read's clock instant, and
    only the ones the parsed query names (`virtual_tags::mentioned`: each
    `taskloom:<name>` atom, every one for `taskloom:*`; a wildcard
    namespace such as `*:status` names none), so a read that uses none pays
    for none:

    | tag | type | meaning |
    |---|---|---|
    | `taskloom:deferred` | duration | time since the task was deferred (`deferred_since`); absent unless Deferred |
    | `taskloom:in-status` | duration | time since the status last changed (`status_set_at`, the add counts): the span `prune --older-than` cuts |
    | `taskloom:age` | duration | time since `created_at`, by the elapsed time `{{age_days}}` is made from (`task_priority::seconds_since`) |
    | `taskloom:status` | text | the status name (`taskloom:status=Deferred`; quote one with a space, `taskloom:status="In Progress"`); `--status` holds the same set, and `--status` alone takes the classes `@open` and `@terminal` (`taskloom:status=@terminal` is refused as a malformed token) |
    | `taskloom:has-trigger` | flag | present while the revive trigger is non-empty |
    | `taskloom:checked` | flag | present while the checkbox is set (status Done or Archived) |
    | `taskloom:origin` | text | `origin_session`, when non-empty |
    | `taskloom:priority` | number | the derived priority the store's formulas rank the task at; absent when the store declares no `priority_fn`; computed (the project ranked, as `--sort priority` does) only when the query names it, so a formula that does not compile refuses that query alone |

    A duration tag's stored value is the whole seconds since (never
    negative: a future instant is 0), and a query compares it with a
    **duration literal** (owner rulings 2026-11-04). The one rule: `>`,
    `>=`, `<` and `<=` compare the elapsed whole seconds *exactly* with
    the literal's seconds (`taskloom:age>=2d` is at least 172800 s, so
    47h59m is not 2d; no rounding, `now` read once per query). A literal
    is a chain of numbers with units `w` (7 days), `d` (24 hours), `h`,
    `m`, `s`, longest first and each once (`1h30m`), fractions allowed
    (`1.5h`, rounded to the nearest second, a half up), or a date
    (`2026-01-01`, the time since its midnight UTC). `0d` is valid. A bare
    number (`0` too), an unknown unit (`ms`), a misordered or repeated
    unit, an empty literal and a value too large are refused, and so are
    `=`, `!=` and `~` on a duration tag, all as
    `tasks-application-tag-query-duration` naming the atom and the units
    (a window is a pair: `taskloom:age>=1d/taskloom:age<2d/and`). A task
    without the tag (never deferred) matches neither `>=` nor `<`;
    `taskloom:deferred` alone is the presence test. A refusal gives the
    cause's own en-US message (the `duration-text` catalog's: a bare `30`
    says to write `30d`), and names a lone atom once ("the atom X ..."
    where the tag query is only the atom). An atom in the `taskloom`
    namespace whose key is no virtual tag (`taskloom:deferd`) is refused
    as `tasks-application-tag-query-unknown-virtual`, listing the valid
    names (exit 2); `taskloom:*`, `taskloom.internal:` and a stored tag an
    old store still holds in the namespace are unaffected. Literals are read
    by the same `duration-text` crate as `prune --older-than`
    (`calendar::durations`, bound to the read's one instant);
    `query::select` resolves each atom to
    seconds before tagma evaluates the query
    (`virtual_tags::resolve_durations`; `taskloom:deferred>=2d` is
    `taskloom:deferred>=172800`, `<=2d` is `<172801`).
    The names carry no unit (`deferred`, `in-status`, `age`), the owner's
    ruling replacing `-hours`. They compose with every other atom, with
    `--status`, `--term`, `--limit`, and wherever a tag query is taken
    (`tags list`, `prune`, whose `--status Deferred` then selects by
    it). The default view still hides Deferred, so a deferrals query names
    `--status Deferred` (or `--all`). `prune --older-than` cuts at an
    instant (strictly before it, to the nanosecond) and `in-status>=N`
    compares whole seconds, so they agree but at the exact second; both
    read the one `status_set_at` through
    `virtual_tags::changed_before`/`Facts`. The text table says how long
    each Deferred task has been deferred beside its trigger (`(trigger:
    later, deferred 3d)`, the largest whole unit).
    The namespace is reserved: a write (`tasks add --tag`, `tasks tag`) or
    an import with a `taskloom:` tag is refused (`tag-rules-tag-reserved-
    namespace`, as for `tagma:`), no permit can name it, and a tag an old
    store somehow holds there is ignored by a query (the derived tag
    stands, never the stored). `manage schema permits list` prints
    `Derived, never stored or permitted: taskloom:` (JSON
    `derived_namespaces`), and `manage schema virtual list` the table above
    (text a tab-separated line each; JSON `{tag, name, type, meaning}`).
    `manage schema tags list` counts stored tags only, so no virtual tag is
    in it. The `taskloom.internal` namespace is not a virtual tag: its
    `candidate` presence tag lets a tagless task take part in `not`, and its
    `type-config` item carries the schema's `tagma.type` declarations into
    the index; both are query plumbing, indexed whatever the query.
    Not done: `taskloom:governs` (a task a plan governs) crosses into
    plans-application, which is downstream of the tasks, and `trigger` as a
    value (a trigger is free text: a postfix query splits on `/`, which
    triggers hold, and `has-trigger` answers the question asked of it).
  - Display hiding: tagma's `HideConfig` from the schema's hide facts,
    `tagma:*` hidden by default, in text; JSON keeps every tag, as Go's.
  - The importer converts at its boundary: a Go tag that does not parse is
    reported against its record and left out, and a retag takes the task
    from Go's tags before to Go's tags after, as tags, so a tag Go still
    holds under another spelling (`sig:"a.b"` beside `sig:a.b`, in a real
    log) stays.

Where the port differs from Go:

- **Resolution reads the marker first** (Decided 8): `--project`,
  `CTXLOOM_PROJECT_ID`, the marker, Go's older marker, then the registry
  entry for the root. Go looks the path up in the registry first and
  treats the marker as advisory, warning when they disagree.
- Go's `Resolve` heals on its own (a missing marker rewritten, an unknown
  marker adopted, a proven move repointed, a copy forked). A Rust write
  only adopts Go's older marker or mints; the rest is `project heal` and
  `project repoint`, which report what they would change and make it only
  with `--yes`. Go has neither command.
- A linked worktree opts out of its primary checkout's project with a
  marker of its own (`.project-id`, or Go's `.ctxloom/project-id`); in Go,
  with a `.ctxloom` directory of its own.
- Every lock (the registry's) is waited for at most 10s; Go waits without end.
- Concurrent writers are serialized by SQLite itself: `BEGIN IMMEDIATE` per
  unit of work and sqlx's default 5s busy timeout. With retries switched off
  the acceptance tests still pass, so the backoff is a guard, not what makes
  them pass.
- A new database opened by several processes at once failed its migration
  ("table events already exists"): sqlx takes no migration lock on SQLite.
  annals-store-sql now migrates under `BEGIN IMMEDIATE`.
- Lists and prune's selection read through
  annals' read-only unit of work (`AsyncReadStore::begin_read`, one SQLite
  read transaction), which every
  `TaskStores::Store` provides: a domain's `covers` and every stream read
  after it are one moment, so a write or a purge by another process in
  between is not seen (tested by forcing one there).
- A read opens its store read-only (angzarr-store-sqlite's
  `open_existing`) and never creates one; `list` of a project with no
  store yet is empty, and `tag` resolves its project as a read does. A
  store with migrations pending, one a writer is still making included, is
  migrated by the read's own open, as a write's (the owner's ruling,
  2026-10-31: both read and write migrate on startup), angzarr-store-sqlite
  backing it up beside itself first
  (`state.db.pre-<applied level>-<UTC time>`) and waiting on a writer's
  lock (its 5s busy timeout).
- Work roots and registry entries are compared canonical, as Go's
  `cleanPath` (symlinks resolved, else cleaned lexically), and the
  canonical path is registered.
- harp-core has one word list, Go's "long" group, so project ids are three
  words from it, not from Go's smaller default group.
- A read with no project falls back to every project only outside a
  work root, as Go's; inside one (a git repository's first call) Go mints
  the project and lists it empty, and here nothing is minted and the read
  says there is no project yet.
- The importer brings over only what the tasks domain accepts. What Go's
  fold kept but the domain refuses (empty text, Deferred with no trigger,
  a status that is empty or starts with `@`, a blank harp) is reported,
  not imported, as is every later record to a task whose add was refused.
  A Go status is kept raw and a Rust one trimmed, so `" Done "` imports as
  `Done` unreported. Go's empty strings are values left out. Go keeps a
  trigger given with any status and re-defers on the one held; here a task
  holds a trigger only while Deferred, so a trigger logged with another
  status is left out of the command and given to a later deferral that
  names none. An unresolved displaced add is reported and not
  imported: Go's `taskloom repair`, then a re-import, brings it (Decided
  5 drops `repair` here). Go decodes JSON keys case-insensitively; the
  importer reads them as Go writes them. It takes no lock on a Go log, so
  a log Go is mid-way through appending to can end in a torn line, which
  stops that project's import; run it again.
- Priority (`core/read-model/task-priority`, on expr-lang; Decided 12),
  against Go's: an unknown name in a formula is refused when a task is
  scored, not when the formula compiles, and one in a branch no task
  takes is never refused. `--limit` with `--sort priority` keeps the
  highest priorities; Go's single-project listing cuts the page before it
  sorts, so it keeps the first added, re-ordered. Across projects, a tie
  within a project keeps harp-id order (Go's keeps log order). A warning
  is a diagnostic (`tasks-application-priority-*`), a line on stderr or
  one of `priority_warning`'s lines. Every task's JSON, the CLI's too,
  carries `derived_priority`, null unless sorted by it, a whole number
  written without a fraction as Go writes it. It also carries
  `deferred_since` (after `created_at`; an addition to Go's shape, for
  ctxloom's trigger evaluation, which reads the CLI's JSON): the RFC 3339
  instant the task last entered Deferred while it is Deferred, null
  otherwise (a revived task is not deferred since then). The watch lines
  carry no task shape, so none.
- The loadout is Go's document with the reviewed changes (Decided 11),
  without Go's MCP server: taskloom is CLI-only. Its install text is a
  placeholder until the human writes it ("Parity and the cutover").
- Prune, against Go: `--status` refuses `@open`/`@terminal`, which `list`
  takes, until prune takes the classes too. A report counts each task's
  events plus the removal a prune records before it purges, which is what
  the store reports when it acts; Go counted log lines. Go rewrote its log
  under its write lock; here each task is removed and purged in units of
  its own, and one that no longer qualifies when its unit reads it is
  left. A purge that fails for good leaves its task removed, not purged:
  no list shows it, but its stream and harp stay until the next prune,
  which reports it and with `--yes` purges it, whatever that prune
  selects by (the projector names each stream whose last event is a
  prune's removal). Go has no `remove` command (its `Store.Remove` is
  called by none), so none is ported; the domain's removal by name is
  there for one.
- `version` reports the crate's version (`0.1.0`), not Go's versionator
  stamp; its yaml form is not ported.
- `@open` is every status not terminal, a status outside the default set
  included; Go's expands to the default set's non-terminal names only.
  `statuses` lists the default five, then every other status in use where
  the read reaches, by name; Go's lists its five alone. Both read the
  project, so `statuses` takes `--global`, and so does `lint`, which Go
  runs over the one project.
- Across projects a row's `project_dir` is the path the registry holds
  for its project (Go leaves it empty), and each table of a `--global`
  listing is headed by that label rather than the id alone.
- `lint`'s violations carry `project_id` and their finding's envelope
  (`finding`) beside Go's `harp_id` and `reason`, and its reasons are
  catalog messages, not Go's wording. Go's check for a stored tag that
  does not parse has nothing to find: every stored tag here is parsed.
- `show`'s ids not found are named in one message that agrees in number
  (Fluent's plural); the notices for what a search hid always give both
  counts.
- Tags, against Go: a refused write names its first refused tag, where Go
  names every one, and there is no `--degraded` to write past a refusal.
  An enum or range declaration that cannot be read refuses the schema when
  it is parsed (Go refused only when a tag met it). A tag spelled two ways
  is one tag. An `and`/`or`/`not` key is refused however it is quoted. An
  environment or `--config-set` list does not split inside double quotes
  (Go split an enum declaration's members apart), and an override naming
  no key is refused (Go wrote it, and then its schema refused it).
  `--write-upgrades` is not ported: there is no config version to upgrade from.
- `watch` sources changes from the store, not the filesystem: each tick
  reads the store's change token (annals-store-sql's `PRAGMA
  data_version` with `total_changes()`, on the one connection the watch
  holds), and only when it moved reads the task streams from the cursor's
  positions. A token that moves with nothing new answers nothing, so no
  line. A line comes 0-100ms after its commit.
- angzarr-build maps only angzarr's own packages by absolute path
  (`extern_path`), so `tasks-proto` nests its generated module as its
  package is (`ctxloom::tasks::v1`) and re-exports tagma-proto's `v1` at
  `tagma`, where prost's relative path lands; the domain layer finds `Tag`
  re-exported in `tasks_proto::v1`. An `extern_path` argument in
  angzarr-build would retire both.
- A local build (step 9): `just install` installs the binary into a cargo
  root on no PATH (`install_root`, `~/.local/share/taskloom-rs`), so it
  never shadows the Go taskloom other projects run. ctxloom registers a
  companion by name only and resolves it on the PATH a session starts
  with; the first binary of
  that name on PATH is the one that runs. So this repository's `.envrc`
  (direnv) puts the install root's `bin` first, and a session or shell
  started here runs the Rust taskloom; elsewhere nothing changes.

## Open

Each waits on a human decision, or on the step named; none is filed as a
task.

- **JSON escapes no HTML** where Go's encoder escapes `<`, `>` and `&`:
  normalize it when comparing the Go and Rust binaries ("Parity and
  cutover").
- **The acting session is dropped on every command but add.** Go stamps
  `session` on `status`, `text`, `remove`, `tag` and `untag` (`log.go`);
  the domain keeps `origin_session` on `AddTask` alone, and the kernel
  records no actor, so the importer keeps one session per task (Decided
  2 says "sessions"; it is adds' only), and the task-by-task comparison
  with Go's fold cannot see the loss, since Go's `Task` has no acting
  session either. ctxloom's trigger evaluation, the
  one consumer of `deferred_since`, gathers evidence by session. Either an
  actor on the command (an angzarr question, better than a field per
  command) or this written under "Where the port differs from Go".
- **Decided 6 (purge frees the harp) buys the projector's fingerprint,
  `unpurged`, the remove-then-purge re-check, a watch resyncing on a
  freed harp and angzarr's audit hole (a command redelivered after its
  stream is purged is decided again), for a namespace of millions of
  three-word harps against ~1.2k tasks.** Go freed harps because its log
  file grew. A prune that records `TaskRemoved{PRUNED}` and keeps the
  stream would retire all of that; if space is the driver, it is a store
  concern (snapshot and truncate), not the domain's. Say what purge is
  for, or drop it.
- **A same-status `SetStatus` records `StatusChanged` and resets
  `status_set_at`**, so `status Done` on a Done task moves it past prune's
  cut. Go does the same. `Retag` records nothing when nothing changes;
  `SetStatus` has no such rule. Keep the asymmetry and say why, or give
  `SetStatus` the rule and list it under the differences.

## What remains

Per CLAUDE.md: the highest-risk pieces first, each slice the smallest
complete unit that retires a risk, and each reviewed by an architect before
the next. A slice cuts through every layer it needs; the sections after
this one are the reference for what each layer finally holds, not an
order.

8. **Project and team data out of the code.** Whatever a project or team
   would set differently is data, never a Rust constant; calculations
   most of all. The audit found, by symbol:
   - Tag vocabulary: `DEFAULT_TAG_SCHEMA` (the whole triage vocabulary
     and both formulas, prepended to every project's schema and not
     removable); `task_priority::EXPLOITED_IN_WILD`; the formula target
     `triage:kind` a project must reuse to replace a formula (the
     one-formula rule makes any other target ambiguous).
   - Calculation: `task_priority::MAX` (the 0-5 scale), `rank_normalize`
     (percentile), `raw_score`'s Deferred-skips-decay rule, the built-ins
     `age_days` (measured from `created_at`) and `age_factor`,
     `tag_values`' reading of tags as numbers, `THIN_COVERAGE`, and
     `prune::DEFAULT_OLDER_THAN` with `DEFAULT_PRUNE_STATUSES`.
   - Status taxonomy: `TO_DO`, `DEFERRED` (the domain's trigger and
     `deferred_since` rule), `IN_PROGRESS`, `DONE`, `ARCHIVED`,
     `DEFAULT_STATUSES`, `is_terminal`, `is_active` (the default view),
     the classes `@open`/`@terminal`.
   - Served text teaching the triage vocabulary and the statuses
     (`loadout.yaml`, `tools.json`, `instructions.txt`).
   Only `tag_schema` is configurable today (`tasks-config`'s `KEYS`).
   Decided (2026-10-21):
   - Project-wide settings live in `config.yaml`, as typed keys layered
     as `tag_schema` is (home, project, environment, `--config-set`).
   - The defaults are a data file embedded in the binary, written to
     `~/.taskloom/config.yaml` on a run that finds it absent; the binary
     prepends nothing (`DEFAULT_TAG_SCHEMA` goes), so what is configured
     is the whole of it.
   - Per-target tag facts move to structured config too, one entry per
     target, and the `tagma.<facet>:"<target>"=<value>` declarations go;
     the config reader's `schema_version` upgrades an older file.
   - Percentile ranking stays the engine's. The formulas, the scale, the
     coverage threshold, the top-priority tags and how a tag's values
     rank are configuration ("Priority as configuration", below).
   - The served text is vocabulary-neutral; a project's vocabulary is
     served from its configuration, as `taskloom://tag-vocabulary`
     already serves its tags.
   - Every key is documented, and the documentation ships in the
     companion: a skill in the loadout's `run.skills` (the run bundle
     carries skills as it carries fragments), and `init.setup_guidance`
     and `init.questions` for configuring a project at setup.
9. **A local build** is in place for this repository (Where it stands).
   What remains: a release channel, and ctxloom finding a missing or
   stale companion (gorged-jam). An agent ctxloom runs in a container
   gets its companions from the host PATH at image build, but only the
   Go JSONL log is mounted, never `projects/<id>/state.db`: such an agent
   writes tasks the host never sees until ctxloom mounts the database.
10. **Git dependencies**: annals, tagma and angzarr-build (angzarr-cli's
    `rust-cli`) are git dependencies pinned by commit, so a fresh clone
    builds alone (`.cargo/local-deps.toml` patches them onto sibling
    checkouts for co-development). What remains: ctxloom depends on this
    repository's crates the same way. A build needs `protoc` on PATH
    (generated code is never committed).

### Decisions for sign-off (step 8)

1. **The status taxonomy in the domain.** In config, each status is an
   entry with attributes (`requires_trigger`, `terminal`,
   `hidden_by_default`, `decays`, its order), and the project names its
   `initial` status. The application's rules (terminal, the default view,
   `@open`/`@terminal`, order) read it directly. The aggregate decides
   three rules today: entering `Deferred` needs a trigger
   (`TriggerRequired`), it stamps `deferred_since`, and an empty status is
   `To Do`; its decide is a pure function of state and command, so it
   cannot read config. (a) The command carries the status's attributes
   (`requires_trigger`, the initial status on an add), resolved by the
   application; the aggregate enforces them and its events record what
   held when written, so a later config change rewrites no history, and
   the domain no longer names `Deferred`. Recommended. (b) The domain
   reads the taxonomy through a port: decide stops being pure (one
   command decided two ways across a config edit), and annals has no way
   to inject it. (c) The domain drops the rule: it records whatever
   trigger and time it is given, and the application enforces all of it;
   the aggregate guards no invariant about parked tasks. And: is a status
   absent from the config refused (recommended, naming the configured
   ones) or allowed with default attributes, as Go allows any?

   Landed with fix L (a trigger defers the task, 2026-10-27): the domain's
   part of (a). AddTask and SetStatus carry `defers` (the one status a
   trigger defers a task to, which needs a trigger; config marks it
   `defers: true`, exactly one) and `initial`; decide names no status. The
   application resolves both from the default taxonomy (`view::DEFERS`,
   `view::INITIAL`) until the taxonomy is configured. What remains of
   step 8: the configured taxonomy itself (its keys, the validation of
   exactly one `defers` and one `initial`, and refusing a status absent
   from it), resolving `defers` and `initial` from it, and the other
   readers of the built-in names (`tasks::TO_DO`/`DEFERRED`, `view`'s
   constants, `is_terminal`, `is_active`, `StatusInfo::requires_trigger`,
   `task_priority`'s Deferred-skips-decay rule, and the Deferred named in
   `tasks-trigger-required`'s message).

### Priority as configuration (to plan)

A project-wide `priority` section, the formulas no longer attached to a
tag target (which retires the one-formula ambiguity and the reused
`triage:kind` target). A sketch to plan from, not a settled shape:

```yaml
priority:
  scale: 5               # the display scale, [0, scale]
  thin_coverage: 0.5     # warn below this share of live tasks
  formula: "..."         # was priority_fn
  decay: "..."           # was decay_fn; statuses with decays: false skip it
  top:                   # forced to the top of the scale, live tasks only
    - triage:exploited-in-wild           # carrying the tag at all
    - {tag: triage:level, values: ["1"]} # carrying one of these values
  values:                # how a tag's values rank, read by the formulas
    triage:severity: {critical: 4, high: 3, medium: 2, low: 1}
```

To settle while planning:
- `top`: a list (presence, or presence with listed values) or a dict of
  tag to forced priority (letting a tag force a priority below the top,
  or a floor).
- `values`: what "a tag's values rank" means: a value-to-number map a
  formula reads as `{{tag}}` (an enum becomes ordinal), an ordering
  (first is highest) the engine turns into numbers, or a per-value
  override in `top`. Today a non-numeric value reads 0 and only its
  presence key (`{{tag=value}}`) is visible to a formula.
- Whether a `values` map makes the tag's own numeric parse go (one way to
  read a tag) or both stay.
- What the warnings count: coverage of `top` and `values` tags as well
  as the formulas'.

Parity and the cutover:

- Port the behavior Go's tests pin: concurrent processes (no lost write, no
  duplicate harp), every project-scoped read taking `--global`, and
  degraded mode.
- Run both binaries on the same inputs and compare.
- Run the importer over every existing log, then switch the companion
  to the Rust binary on PATH (the human's). Risk retired: ctxloom loading the Rust binary
  as its companion.
- Fill the install placeholder; un-ignore the placeholder test
  (`test_no_served_text_carries_a_placeholder`, Decided 11).
- Reword or delete the served text that names Go (decided 2026-10-21):
  the `import` help, the JSONL importer's and the application's
  Fluent messages (no task log for a project, run Go's `taskloom repair`),
  and `project-cli`'s Go marker lines. They stay as written until then,
  since until the cutover Go writes those logs and owns `repair`.

Loose ends outside the steps:

- `project merge <project-id>`: replay another project's task streams into
  this one, for a fork that gathered tasks on both sides. A harp held on
  both sides is re-minted, and the result says so. Not started: it needs a
  tasks use case reading one project's store into another's, beyond the
  identity ports. It is also Decided 4's remedy: the store is keyed by the
  committed id, so giving a clone an id of its own later means merging
  what it wrote meanwhile; "revisit if that bites" lands here.

## Purging a stream in annals

Done, in the annals repository, for Decided 6: a
purge on the store port, sync and async, deletes a stream's events, its
snapshots and the command ids recorded with them in one unit of work.
Stores that can purge opt in (`Purge`, `AsyncPurge`), so a store with no
purge stays append-only by type; the store contract's purge section,
`InMemoryStore` and annals-store-sql have it. annals'
`docs/design/audit.md` records the cost: a command redelivered after its
stream is purged is decided again, so an `AddTask` redelivered after a
prune re-creates the task. Prune selects only tasks whose status is older
than its cut (7 days by default), so only a redelivery older than that can
do it, and that is accepted. How the task-list projector tells a stream
restarted on a freed harp is under "Where it stands".

## Driven adapters

- Store: annals-store-sql at `~/.ctxloom/projects/<project-id>/state.db`.
- Project identity, from Go `projectid`. Resolution order: `--project`, then
  `CTXLOOM_PROJECT_ID`, then the marker (`.project-id`, adopting Go's
  `.ctxloom/project-id`), then the registry
  (`~/.ctxloom/projects/index.yaml`). A write adopts or mints; a read only
  looks up; heal and repoint are commands. A linked worktree goes to its
  primary checkout unless it has its own marker. The work root is
  the git root above the cwd, else the cwd (taskloom never reads CTXLOOM_ROOT). A project's database is
  keyed by its id, so binding a directory to a different database is a
  change to the marker and the registry, and the database itself is never
  rewritten.
- Configuration (`tasks-config`, as far as the tag schema needs it):
  `~/.taskloom/config.yaml`, then `<root>/.taskloom/config.yaml`, then
  `TASKLOOM_CONFIG_*`, then `--config-set`. It carries `schema_version`
  (`--write-upgrades`, not ported) and `tag_schema` extending the default
  schema, where the last declaration wins. Priority's `priority_fn` and
  `decay_fn` come through it.
- The importer for Go's jsonl logs (Decided, 2): `jsonl-task-log`.
- Harp minting: the same word lists as Go's `harp` (adjective-noun for tasks).
- Clock.

## Driving adapters

- CLI: the Go command set and flags (inventory below). Exit codes by the exit-code convention
  (rust-support's docs/exit-codes.md, 2026-11-22; before it 0/1/2): 0 for every
  success (16 under `--detailed-exitcode`), 32 when the command tried and
  something broke, 48 when the request or the state forbids it (a usage error
  among them), 49 when a `check` found violations.
  Warnings and errors carry a fix line.
- Formats (Decided 9): JSON, for jq and other programs, and UTF-8 text,
  for people; JSON when stdout is not a terminal. Go's yaml, toml and
  markdown (and any ASCII fallback) are dropped until something needs them;
  one more `Format` variant and its render arm would add one. JSON exists
  for jq: stdout carries exactly one document per invocation and nothing
  else (notices such as the project a write went to are on stderr); a
  stream (`watch`) is JSON Lines; field names are stable, in a fixed order,
  with absent values explicit (`[]`, `""`, `null`). The shape follows the
  command's contract, not how many results came back: a command whose
  request can name only one item answers a bare object; a command that can
  take or return several (`show`, `list`, any query) always answers an
  array, even when it holds one. An error in JSON is the
  `error` of the envelope on stdout (a line: code, message, args under
  `ext`; a nested cause stays a `{code, args, message}` arg), and the exit
  code is 32 or 48 by what ended it; in text it is the catalog message on
  stderr.
- Presentation (Decided 10). Formats are not core ports: the core returns
  typed values and `TaskService` is the driving seam (`WatchService` is
  polled for whether the store changed, not pushed into a presenter).
  `adapters/driving/presentation` is domain-free, so ctxloom's binary and
  later domains reuse it (a test keeps every workspace crate but
  annals-diagnostic out of its dependencies). It owns format selection
  (`Format::choose`, from the flags and the terminal), the `Render` trait
  and the JSON writer, the Fluent `Catalog` (each crate exports its
  embedded en-US `.ftl` as `EN_US`; the composition root hands the driven
  adapters' to the CLI's), the diagnostic envelope, and display-width text
  helpers (`unicode-width`). Domain shapes and views stay out of it: a
  task's JSON (`TaskJson`) is `tasks-presentation`'s; the task table and a written task's line are
  `tasks-cli`'s, and the project group's (`ShowJson`, `PlanJson`, the
  orphans) `project-cli`'s, each implementing `Render`; each group is
  handed the binary's catalog by the composition root, so its errors
  render as the task commands' do. Output goes to an injected `&mut dyn Write`.
  annals' crates export their catalogs as ctxloom's do (`annals::EN_US`,
  `annals_store_sql::EN_US`), and the binary's catalog embeds those it
  links, so an annals error renders from its catalog too.
- No MCP (the owner's ruling, 2026-10-30): agents use the CLI.
- Companion: `loadout --format yaml` (hooks, the `taskloom` fragment), and `version --format json` with `lock_protocol`, which
  ctxloom's boot probe parses.
- `watch` (a JSONL event stream with a resume cursor). Go's `run` is dropped: launching an agent on a task is
  ctxloom's.

## Decided

1. **Go ctxloom and taskloom lose capabilities as the rewrite lands, and
   that is accepted.** The cutover does not wait for Go ctxloom to stop
   reading the jsonl log (`run --seed-task`, trigger evaluation, coord,
   isolation mounts, doctor); Rust writes only its own store.
2. **An importer brings existing logs over.** It folds each
   `~/.ctxloom/tasks/*.jsonl` into commands against the new store, keeping
   harps, timestamps, sessions and tags. It must handle duplicate-add
   anomalies (two tasks sharing a harp) and `repair` records, and say what it
   could not bring.
3. **Tasks live in the home directory only; repo homing is dropped.** A
   committed log was growing too large for the repository. `--homing` and
   the `homing` config key go.
4. **A project's store is keyed by its project id**, held in `.project-id`
   at the project root and shared by taskloom and ctxloom. It replaces Go's
   `.ctxloom/project-id`, and unlike Go's marker (gitignored private state)
   it is committed, so a fresh clone keeps the project's id. Two clones on
   one machine then hold the same id, and they are the same project: they
   share its store by design (decided 2026-10-21, "accept sharing as the
   default"). `project show` names the other tree as sharing, and `project
   heal` registers each. The accepted cost: an agent working in a scratch
   clone writes into the shared task list. Revisit if that bites; the
   remedy then is a way to give a clone an id of its own. `project
   repoint`'s refusal still guards a tree with another id (or none) moving
   onto an id a live tree holds, which merges two projects' work, so it
   asks for `--share`; a tree that already resolves to the id is not
   refused. The id is resolved through
   `~/.ctxloom/projects/index.yaml`, and the store is
   `~/.ctxloom/projects/<project-id>/state.db`. It is keyed by the id, not by
   a hash of the root path: the marker survives a move or a fresh clone, and
   the registry already handles moves, forks and worktrees. Where only
   `.ctxloom/project-id` exists, resolution adopts its id into `.project-id`,
   so a project keeps its id and its imported tasks.
5. **`repair` goes.** One stream per harp makes a duplicate add a refused
   command, so the anomaly cannot arise; only the importer meets it.
6. **Prune deletes the task's stream, reclaiming its space and freeing its
   harp**, as Go's prune does; a removed task's stream and harp stay. annals'
   store only appends today, so annals gains a purge (see "Purging a stream
   in annals").

7. **`TaskService` keeps `&mut self`; a server makes a service per call**
   (decided 2026-10-21, step 4; the MCP server it was decided for was
   dropped 2026-10-30, and `Taskloom::services` with it). The MCP server holds a factory, not a
   service: each tool call gets a `Service` of its own (the registry, a
   fresh SQLite opener, names, the system), run to its end on a blocking
   thread (`spawn_blocking`, its future driven there by the runtime's
   handle), because project resolution is synchronous and may wait on the
   registry's lock. Nothing is shared between calls in the process, so no
   call waits on another's mutex while an add retries, and two calls in
   one process contend exactly as two processes do, in SQLite, which the
   cross-process tests already cover. Rejected: `&self` with interior
   mutability, which would put locks around the ports (the store opener
   hands out `&mut` stores) and restructure the service for no gain the
   per-call service lacks; one service behind a mutex, which would stall
   every call during one add's backoff. The cost is a store opened per
   call. `tasks-mcp`'s tests hold one add inside its retry (its first
   commit conflicts, its wait is held open) and show a listing answers
   meanwhile, and that resolution runs off the server's thread.
8. **Resolution reads the marker first** (decided 2026-10-21). The
   committed `.project-id` is authoritative and the registry heals toward
   it: `--project`, `CTXLOOM_PROJECT_ID`, the marker, Go's older marker,
   then the registry entry for the root. Go reads the registry first and
   treats the marker as advisory.
9. **Two formats: JSON and UTF-8 text.** JSON for jq
   and other programs, one document per invocation on stdout (a stream is
   JSON Lines), and the default when stdout is not a terminal; text for
   people. Go's yaml, toml and markdown, and any ASCII fallback, are
   dropped until something needs them (`loadout`'s yaml is its own
   document, not a format of answers).
10. **Presentation is domain-free.** `adapters/driving/presentation`
    knows no domain (no workspace crate but annals-diagnostic, held by its
    tests), so ctxloom's binary and later domains reuse it; a domain's
    shapes live with its driving adapters (a shared `<domain>-presentation`
    crate where the CLI and MCP server both write them). Formats are not
    core ports: the core returns typed values.
11. **The prose Rust taskloom serves is Go's text plus a reviewed factual
    diff** (decided 2026-10-21). The MCP instructions, the tool
    descriptions and the loadout are Go's, with the changes the human
    reviewed and approved where Go's text is false of Rust: the SQLite
    store path in place of the jsonl log, repo homing gone, `--format`
    taking text alone, and where the binary is built from and installed
    (`github.com/ctxloom/taskloom`, `crates/root/bin/taskloom`); and no
    `path` in a tool's output schema (2026-10-22). The
    install text is pending: two placeholders stand in the loadout until
    the human writes it. The parity tests keep Go's fixtures
    (`scripts/go-companion-fixtures.sh`) and hold each change as an exact
    `(old, new)` pair beside them (`fixtures/reviewed.rs` in tasks-mcp and
    tasks-cli), applied to the fixture's raw bytes, each `old` found
    exactly once (or, for a change made to every tool's output schema
    alike, exactly once per tool): a Go rewording of a changed sentence fails the pair, and
    any other Go change fails the byte comparison. Other wording is not
    changed: prompt text is the human's voice. On Windows (decided
    2026-10-28), `manage`'s unresolvable-command warning names the search
    path `%PATH%` where Go's unix recording says `$PATH`
    (`fixtures/reviewed.rs` in registration-cli, applied on Windows
    alone), the no-home errors name USERPROFILE, the variable read
    there, where they said HOME, and `watch --help` names what stops the
    watch there (Ctrl-C or Ctrl-Break, or the console's close, the user's
    logoff or the system's shutdown) where unix's says `Ctrl-C / SIGTERM`
    (`fixtures/reviewed.rs` in tasks-watch, applied on Windows alone).
12. **`manage` keeps no hew records; no hew port for now** (decided
    2026-10-21; moot since 2026-10-30, when `manage` was dropped). `manage` edits with its own byte-preserving JSON patcher
    and reads Go's newest record for one fact (whether Go created
    `mcpServers`). Accepted cost: after a Rust-only install then uninstall,
    an empty `"mcpServers": {}` stays behind, as Go leaves it when its
    record is lost. Revive when Rust ctxloom's own config writers need
    reversible edits (the sized port plan is in the session's plan
    directory, `hew-rust-port.plan.md`).
13. **`@open` means every non-terminal status, custom ones included**
    (decided 2026-10-21). Go's expands to its three default open statuses
    only; the parity comparison must normalize it.
14. **annals keeps WAL** (decided 2026-10-21). Snapshot reads (annals'
    read-only unit) need it: in rollback mode an open read blocks every
    writer. Accepted cost: a WAL store needs a writable directory even to
    read (SQLite code 1544), so an isolation mount must give taskloom a
    writable projects directory; that is the tooling's job.

15. **Priority's formulas run on expr-lang** (decided 2026-10-21), the
    Rust port of the `expr` Go evaluates them with
    (`github.com/jdx/expr.rs`, pinned `=2.1.0`, default features off).
    Its values matched Go's on the shipped formulas and the operators
    they use; it checks names only as a formula runs, and that is
    accepted (above, "Where it stands"). `task-priority` is the one read
    model linking beyond the core's crates (CLAUDE.md).

16. **taskloom is its own repository, `github.com/ctxloom/taskloom`**
    (decided 2026-10-21), imported from the ctxloom-rs workspace with
    fresh history (ctxloom-rs keeps the old). The archived Go taskloom
    that held the name was replaced; a mirror of it is at
    `~/workspace/ctxloom/backups/taskloom-go.git`. ctxloom depends on
    this repository's crates by git, pinned by commit (step 10).

## Decisions still open

1. **Deferred: `plan list` and `plan show`.** They read ctxloom's session
   index, so they wait for that. `gendocs` is dropped.

## Not taskloom's

Trigger evaluation (deciding whether a deferred task's revive condition has
fired) is ctxloom's, run by its triage agent; taskloom only exposes
`deferred_since` (in the task JSON). It ports with ctxloom, not here.

## Inventory of the Go surface

CLI: `list`, `add`, `status`, `edit`, `tag`, `tags`, `summary`, `statuses`,
`show`, `prune`, `repair`, `lint`, `run` (dropped), `plan list|show`, `watch`, `mcp`,
`manage install|uninstall|check`, `loadout`, `version`. Persistent flags:
`--format`, `--json`, `--degraded`, `--project`, `--homing` (dropped),
`--config-set`, `--write-upgrades`. `repair` is dropped too.

Default statuses, in order: In Progress, To Do, Deferred (needs a trigger),
Done and Archived (terminal). The set is open: any name not starting with
`@`.
