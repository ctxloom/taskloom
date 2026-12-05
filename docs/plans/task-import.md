# Plan: importing one project's tasks into another's

Task `gory-washday` (taskloom: import tasks from another project's log).
Written 2026-11-28 as SPEC AND RED TESTS ONLY, for the owner's review; the
build follows the review. Nothing below is implemented. The red tests are
`crates/root/bin/taskloom/src/task_import.test.rs`.

The row was written against the Go taskloom, where a project's log was a
JSONL file and "import = replay the source's events into the target" was a
loop over lines. The Rust taskloom keeps a project's tasks as event streams
in `~/.ctxloom/projects/<id>/state.db`. Each claim below is marked
VERIFIED (read in this tree) or INFERRED (reasoned, to confirm in the
build).

## What of the ask exists already (re-checked against Rust)

- VERIFIED: `taskloom manage migrate tasks` imports GO's JSONL logs
  (`~/.ctxloom/tasks/<id>.jsonl`) into the store of the project the log is
  named for (`tasks-application`'s `import.rs`, `Importer`). It cannot move
  tasks between two Rust projects: its source is a Go log keyed by the
  target's own id, it holds the JSONL port and nothing else, and it applies
  no dedupe against a store that holds tasks from elsewhere (a taken harp is
  `import-harp-taken`, lost). It stays as it is.
- VERIFIED: nothing reads one project's store while writing another's.
  `--project <id>` reads or writes ONE project per command. There is no
  cross-project merge, preview or report.
- VERIFIED: the machinery a merge needs exists. A task is the stream of its
  harp id (`Cover::natural("tasks", harp)`); every event carries the values
  the task holds after it (so an event maps back to one command with no
  prior state); an event's instant is its page's `recorded_at`, which the
  importer's `At` clock already sets from the source record, so a replayed
  task keeps `created_at`, `status_set_at` and `deferred_since`; the
  command id is the dedupe key (`find_command` on the stream);
  `kernel-runner`'s `Runner` retries and gathers dead letters.
- VERIFIED: no proto change is needed. `AddTask` already takes
  `origin_session`, `status`, `trigger` and tags; `SetStatus`, `EditText`,
  `Retag` and `RemoveTask` cover every other event.
- INFERRED, MOOT FROM THE ROW: "report ... conflicting" on `status`/`history`
  is richer than the Go log allowed; the Rust stream makes it exact (below).
- MOOT: the row's `.jsonl` source. In Rust the log is not a JSONL file. The
  nearest thing, `taskloom manage store export`, writes angzarr-store-transfer
  JSONL, whose crate holds the EXPORT half only (VERIFIED: its docs say the
  import comes later). Not a source in this spec (open question 1).
- STILL TRUE: the late-tough-prune drift and the phantom worktree project
  (`.claude/worktrees/agent-adea629d584a870f9`) are real uses; `manage doctor
  orphans` lists such databases (VERIFIED: the verb exists) and `repoint`
  moves a directory to an existing project, but nothing moves tasks.

## Behaviour

    taskloom tasks import <SOURCE> [--yes] [--dry-run]

A write to the target project, resolved as `tasks add` resolves it (the
working directory's project, or `--project`; a target with no project yet is
minted, as an add mints it). A preview unless `--yes`, as `tasks prune`
(`--dry-run` wins over `--yes`; under `--detailed-exitcode` a preview that
would change something exits 17, one that would not 16).

`<SOURCE>` is read, never written:

- a path to a project's `state.db`: anything holding a path separator or ending `.db` (the application does no I/O, so it cannot ask whether a file exists; a path with no store is `no-source` all the same);
- else a project id: the store `~/.ctxloom/projects/<id>/state.db` (the
  registry is not consulted: a phantom project whose path is gone is a
  directory under `projects/` and imports like any other).

A source that is the target itself is refused. A store older than this
build is migrated when opened, with its backup, as every open does
(VERIFIED, CLAUDE.md "Storage"); a newer or foreign one is refused by the
open's own codes.

### What a merge does, per task

Every task stream of the source (its harp id), judged against the target's
stream of the same harp, by comparing the two page lists, page by page:

| outcome | when | writes |
|---|---|---|
| `added` | the target has no stream for the harp | the whole source stream is replayed |
| `already` | the streams are the same | nothing |
| `extended` | the target's pages are a prefix of the source's, the source has more | only the source's later pages |
| `ahead` | the source's pages are a prefix of the target's, the target has more | nothing (the target moved on) |
| `conflict` | both have a page past their common prefix, or the common prefix itself differs | nothing for that task |
| `removed` | the source task is removed and the target has no stream | nothing (see question 4) |

"The same page" is: an event of the same type, value and instant at the
same sequence, OR an event caused by this import's command id for that
source page. The first clause recognises a project that was COPIED (the
forked-id case `manage doctor` heals: the copy's events are the
original's byte for byte, so an import of the fork merges as `already` /
`extended` rather than as conflicts); the second recognises what an earlier
import wrote (INFERRED: a replayed event's bytes may differ from the
source's only in ways apply controls, so the command id is the reliable
test, and the value test the fallback).

A conflict never writes and never aborts the rest: the other tasks are
merged, the report lists the conflicts, and the command exits 48
(`tasks-import-conflicts`) AFTER the report, so a script sees it. Each
conflict names the fields that differ (`status`, `text`, `trigger`, `tags`,
`origin_session`) from the two folded states.

### How a page is replayed (INFERRED, the importer's own technique)

Each source event becomes the command that does what it did, run through the
kernel at the instant the page was recorded:

| event | command |
|---|---|
| `TaskAdded` | `AddTask` (harp, text, tags, `origin_session` if any; `status` when it holds no trigger, else the `trigger`; `initial` the event's `prior_status` when it holds one, else the taxonomy's initial; `defers` the taxonomy's) |
| `StatusChanged` | `SetStatus`: the `trigger` when the task is Deferred after it, else the `status` |
| `TextEdited` | `EditText` |
| `Retagged` | `Retag`, adding and removing against the target's current tags to reach the event's list |
| `TaskRemoved` | `RemoveTask` with the event's reason |

A page recorded before the owner's instant rulings carries its own `at` or
`deferred_since`; those are read in preference, as apply reads them.

The command id is UUIDv5 of `import:<source project id>:<harp>:<source
sequence>` (the importer's `record_command_id` is the model: a record
already imported is found in its stream and skipped, a run that stopped
resumes, and a source that grew is imported to its new end). The task a
replay leaves must fold to the source's state, field for field; the
acceptance tests compare the listings, and the build adds a unit test that
folds both streams and compares `TaskState`, `status_set_at` included (the
listing does not show it).

Both stores cannot be held at once (VERIFIED: `TaskStores::open` lends
`&Store` from `&mut self`), so the use case reads the source's pages whole
first, closes it, then opens the target. Nothing in the source is touched.

### Output

`--format json`, one document (prune's style):

    {"applied": false,
     "source": {"project_id": "...", "store": "..."},
     "target": {"project_id": "..."},
     "tasks_added": 3, "tasks_extended": 1, "tasks_already": 0,
     "tasks_ahead": 0, "tasks_removed": 0, "tasks_conflicting": 0,
     "events_applied": 5,
     "tasks": [{"harp_id": "...", "outcome": "added", "events": 1},
               {"harp_id": "...", "outcome": "conflict",
                "differs": ["status", "text"]}],
     "dead_letters": []}

Text is a line per outcome count and a line per non-`already` task. A
preview says on stderr `imported nothing: this was a report, not an import`
and the command that applies it (`taskloom tasks import <source> --yes`).

### Tags

A replay is not judged by the target's tag schema (the JSONL importer does
the same: `tags::schema_free` only; VERIFIED in `import.rs`), because the
domain's decide reads no schema. Tags the target's rules would refuse are
imported and left for `taskloom tasks check`, which already reports them
(exit 49). Open question 3.

## Wire and stored events

None. No proto, no new event, no new command. Provenance of an imported
event is its causation: the command id above is derived from the source, so
the stream shows the page was imported and from where, without a field
(open question 5 weighs an explicit marker).

## Migration of existing stores

None. A store needs nothing from this feature.

## Refusals and codes (each prefixed with its crate's name, as every code is; wording a draft)

| code | exit | args | when |
|---|---|---|---|
| `tasks-application-import-no-source` | 48 | `source` | no store at the path, none of that project id |
| `tasks-application-import-same-project` | 48 | `project` | the source is the target |
| `tasks-cli-import-conflicts` | 48 | `count` | after the report, when any task conflicted |

A source or target store the open refuses (newer, from before
angzarr-embedded, held by another process) reports the open's own code. A
failure partway is 32 as the importer's, and a re-run resumes (the command
ids make it idempotent).

## Open questions for the owner

1. Source forms. The row asked for "another project id, or a path to a
   .jsonl". Options: (a) project id and `state.db` path only, as above;
   (b) also a `manage store export` JSONL file, which needs a READER of
   angzarr-store-transfer's format (its crate has none yet), so it waits
   for angzarr; (c) also a Go task log, which `manage migrate tasks`
   already imports (an `--as <id>` there would cover relocating one).
   RECOMMEND (a) now; (b) when angzarr's import half exists, since an
   export is how a store moves between machines.
2. Preview by default. As prune, `--yes` applies. The row said nothing;
   import writes many tasks and cannot be undone by an unimport (no remove
   verb outside the purge build). RECOMMEND preview-by-default.
3. Tags the target's schema refuses. Options: (a) import them and let
   `tasks check` report (as above, as the Go importer did); (b) refuse the
   task; (c) import the task without the tag and report it. RECOMMEND (a):
   the tasks are not lost, and the schema is the target's to tighten.
4. Source tasks that are removed (only the purge-free path leaves one, and
   no verb makes one outside a prune that purges them: VERIFIED, no
   `tasks remove`). Options: (a) skip a removed source task the target
   never held, follow a removal of one it holds (as above); (b) replay
   removed tasks whole, reserving the harp in the target. RECOMMEND (a).
5. Provenance. Options: (a) none beyond the derived command id; (b) an
   additive `imported_from` on `TaskAdded` (a proto change; the event would
   carry what no fold uses); (c) an `import` note in the CLI's report only.
   RECOMMEND (a): the command id already names the source, and a new field
   would touch every consumer of the stream for an audit nobody reads.
6. Conflict resolution. This spec only reports. Options: (a) report only;
   (b) `--prefer source|target` per run; (c) `--rekey` imports a conflicting
   task under a fresh harp id so neither side is lost. RECOMMEND (a) now:
   a conflict needs both sides to have changed a task after a shared
   history, which the three uses in the row (drift, phantom worktree,
   split) rarely produce; (c) is the likelier want, later.
7. Command name. The row wrote `taskloom import`; the Rust CLI is
   noun-verb and a bare `import` is refused as removed. RECOMMEND `tasks
   import`; `manage migrate tasks` keeps Go's logs.
8. Exit on conflict. 48 after the report (as above) versus 32 (the
   importer's `import-incomplete`, "something was left behind"). A conflict
   is a state that forbids a merge, which this repo codes 48. RECOMMEND 48.
9. Selection (`--status`, `--tag-query`, a harp list) to move part of a
   project when a repo is split. RECOMMEND not in the first cut; the
   merge is idempotent, so a later selection adds without changing it.
10. Moving rather than copying: should the source's tasks be removed after
    an import (a `--move`)? RECOMMEND no: removal is the purge build's
    prune, and `manage doctor` already removes an emptied phantom project's
    database.

## Tests

Red acceptance tests drive the real binary (`task_import.test.rs`, in the
binary's conventions: two work roots in one temporary home):

- a report changes nothing, `--dry-run` beats `--yes`, `--yes` brings each
  task whole (text, status, trigger, tags, origin session, `created_at`,
  `deferred_since`) and the source is unchanged;
- 17 under `--detailed-exitcode` when a preview would change, 16 when not;
- a second import adds nothing; a third brings only what the source did
  since (`extended`, `added`);
- `ahead` leaves a task the target moved on;
- a conflict is reported, left alone, exits 48 after the rest merged;
- a `state.db` path is a source as an id is;
- a target with no project is minted;
- same-project and unknown-source refusals, their envelopes.

Unit tests of the build, not written red here because their module does not
exist yet (a red unit test of a missing module breaks its whole crate's
build): the event-to-command table per event, the page comparison's six
outcomes over `MemoryStore`, the folded-state equality including
`status_set_at`, a copied (forked) project merging as `already`, a legacy
page with `at`, and the command ids' stability.
