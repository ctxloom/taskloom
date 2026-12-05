# Blocked: a status that needs a recorded blocker

Status: ACCEPTED by the owner with all seven recommendations (2026-11-28)
and IMPLEMENTED on `spec/blocked-status` (task viselike-thesis, moved from
ctxloom's store 2026-11-28). Read the sections below as the spec the build
follows; "proposed" means "as built". The row was written against the Go
taskloom (`internal/shared/tasks/task.go`); this is the re-check against
the Rust one and the design that follows from it.

## 1. The ask, and what the re-check found

The row (ruled 2026-08-23): Blocked joins the status taxonomy, not
terminal, with a REQUIRED reason, enforced in the store exactly as Deferred
is, so no path bypasses it; the reason rides the EXISTING `trigger` string
(no new persisted field); `@open` picks it up with no change to the class
expansion; existing logs are unaffected. The source must not learn the
meaning of the data it stores (the status taxonomy is the one accepted
exception), so the `human` and `needs-decision` tags are NOT interpreted.

Each point below says whether it is verified (read in this tree) or
inferred.

| Row's claim | Rust today | Verdict |
|---|---|---|
| Taxonomy in `internal/shared/tasks/task.go`, `defaultStatusOrder`, `tasks.Statuses()` | Gone. The taxonomy is `tasks_application::view::DEFAULT_STATUSES` (`[In Progress, To Do, Deferred, Done, Archived]`) with `is_terminal` and `is_active`, `StatusInfo::of` (`requires_trigger: name == DEFERRED`), listed by `manage schema statuses list`. | verified; moot as named, same shape |
| `tasks.validateStatusTrigger` in the store | Gone. The rule is in the domain, `tasks::lib.rs` (`added`, `changed`, `moved`), decided by the aggregate (`TaskAggregate`, `add_task`/`set_status`), refused `tasks-trigger-required`. The domain names NO status: each command carries `defers` and `initial`, resolved by the application (`view::DEFERS`, `view::INITIAL`). | verified. The enforcement point is the aggregate, which is stronger than Go's store function: the CLI is the only writer (taskloom is CLI-only, ruled 2026-10-30, no MCP), and any future writer goes through the same aggregate |
| Blocked "rides on the trigger string Deferred uses" | `TaskState.trigger` is one string; a task holds one exactly while Deferred, and a trigger given alone DEFERS the task (`tasks set --trigger X`). The state also holds `prior_status` (what clearing returns to) and `deferred_since`. | verified. Reuse is possible, but the existing rule "a trigger means Deferred" and `deferred_since` need generalizing (section 3) |
| "`@open` picks it up with no code change" | True and already so: `StatusFilter::holds` is `open && !is_terminal(status)`; any non-terminal name, Blocked included, is in `@open` today. | verified. The row's test (point 3) passes today for a free-form Blocked; it is kept as a guard |
| Existing logs unaffected | Any status name is storable today (the set is open), so a store may already hold a Blocked task with no trigger (an imported Go task, or one set before this). Events are never rewritten. | verified for the mechanism; whether a given store holds such tasks is inferred (this repo's own store holds none) |
| Go-era "kill a mutation: drop Blocked from the validation condition" | The equivalent is the new `blocks` branch of `added`/`moved` in the domain. | inferred; kept as the build's mutation check |

Moot or changed: Go's `defaultStatusOrder`/`Statuses()` names; the "store,
not just the CLI" test (the aggregate is the store's rule, and the red
tests drive the real binary, so they cannot be satisfied by a CLI-only
check); the Go repository. A larger fact the row could not know: the port
plan (`docs/plans/taskloom-port.md`, "Decisions for sign-off (step 8)")
already decides that the taxonomy becomes CONFIGURATION (each status an
entry with `requires_trigger`, `terminal`, and so on; exactly one
`defers`). Blocked is the first second status that requires a trigger, so
the design below is shaped to survive that move.

## 2. User-visible behaviour

Commands are unchanged; Blocked is a new status name.

```
taskloom tasks set <harp> --status Blocked --trigger "waiting on the legal sign-off"
taskloom tasks add "Ship it" --status Blocked --trigger "waiting on the vendor"
taskloom tasks set <harp> --trigger "the vendor's reply"   # blocker replaced, still Blocked
taskloom tasks set <harp> --clear-trigger                  # unblocked: back to the status it was blocked from
taskloom tasks set <harp> --status Done                    # leaves Blocked, trigger cleared
```

- `manage schema statuses list` gains the row `2  Blocked  requires-trigger`
  (order: In Progress, To Do, Blocked, Deferred, Done, Archived; json
  `requires_trigger: true`, `terminal: false`).
- Entering Blocked (add or set) needs a trigger, given in the command or
  held. Without one: refused `tasks-blocker-required` (exit 48), nothing
  written.
- While Blocked the task holds a trigger and only then; leaving Blocked by
  any status clears it (as Deferred's does). `--clear-trigger` returns the
  task to `prior_status`, the status it was parked from (`To Do` for a task
  added Blocked).
- `--trigger X` alone: on a task that is Blocked or Deferred it replaces the
  held trigger and keeps the status; on any other task it DEFERS it, as
  today (a trigger alone has always meant Deferred; it does not mean
  Blocked, which must be named).
- Moving between the two trigger statuses (Blocked to Deferred or back)
  needs the NEW trigger given (a revive condition is not a blocker, and
  carrying one across would record a lie). `prior_status` is kept: leaving
  both returns to the status before either.
- `tasks list` shows a Blocked task by default (it is "active": listed,
  scored, decaying); Deferred stays hidden. `@open` and `--status Blocked`
  select it; `@terminal` does not.
- Text output names the trigger the same for both statuses:
  `(trigger: waiting on the legal sign-off)`; a Deferred task adds
  `, deferred 3d`, a Blocked task never does (its age is `taskloom:in-status`,
  already there). `show` prints `trigger: ...`.
- The virtual tags: `taskloom:has-trigger` matches both; `taskloom:status=Blocked`
  works as for any status; `taskloom:deferred` stays Deferred's alone.
- Served text (`loadout.yaml`) teaches the status and the sentence cost.

Accepted cost, from the row: entering Blocked always costs a sentence, so
hurried triage may leave a task To Do and lose the signal. Watch for it;
do not soften the rule pre-emptively.

## 3. Domain and wire changes

Proposed, additive on the wire (`proto/ctxloom/tasks/v1/tasks.proto`); the
Rust API changes (new required command field) but no stored event changes
shape.

Commands (`AddTask`, `SetStatus`): add `string blocks = 9;` / next free
number. As `defers` and `initial`, it is resolved by the application
(`view::BLOCKS = "Blocked"` until the taxonomy is configured) and REQUIRED:
empty is refused `Unresolved { field: "blocks" }`. decide names no status.
The aggregate's rule becomes "a status in {`defers`, `blocks`} needs a
trigger":

- add/set to `defers` or `blocks` with no trigger given or held:
  `TriggerRequired` for `defers` (unchanged) and the NEW `BlockerRequired`
  for `blocks`;
- a trigger given with a status that is neither: `TriggerWithStatus`,
  unchanged wording and args (its message still names `defers` only; see
  Q4);
- a trigger given with `blocks` is valid;
- trigger alone: on a task holding a trigger, replace it, status kept;
  otherwise defer (as now);
- moving from one trigger status to the other with no new trigger:
  refused with the destination's refusal (`TriggerRequired` /
  `BlockerRequired`), the held trigger NOT carried;
- clearing: `--clear-trigger` with no status returns to `prior_status`;
  with `--status <blocks>` is `BlockerRequired`, as `defers` is
  `TriggerRequired`.

Events: NO change. `TaskAdded` and `StatusChanged` already record `status`,
`trigger` and `prior_status`; a Blocked task is a `StatusChanged{status:
"Blocked", trigger: "...", prior_status: "To Do"}`. Old events fold
unchanged.

State: `deferred_since` today is stamped whenever an event leaves a trigger
held (`apply`, `deferred_since()` in `lib.rs`), which for Blocked would
stamp a deferral that did not happen. `apply` cannot tell the statuses (it
names none and events carry no `defers`). Proposed (Q2): leave the stamp as
"entered a trigger status at" and have the READ side show `deferred_since`
only while the status is `view::DEFERS` (`Task::of`, `virtual_tags`), as it
already filters on a held trigger. No new field, no event change.

Application: `DEFAULT_STATUSES` gains Blocked at index 2; `StatusInfo::of`
`requires_trigger` becomes `name == DEFERRED || name == BLOCKED`;
`is_active` stays "neither terminal nor Deferred" (Blocked active);
`add.rs`, `change.rs` and `import.rs` pass `blocks`; `task_priority`'s
Deferred-skips-decay rule is untouched (Blocked decays like any live task,
so a long-blocked task rises; Q3); lint gains one finding (below).

Config: none now. When the taxonomy is configured (port plan step 8), each
status gets `requires_trigger` and the command carries the SET of such
statuses; `defers` stays the one a bare trigger defers to. `blocks` is then
a second configured entry, not a constant (Q1).

## 4. Migration of existing stores

None. No event, table or proto message changes shape; replay is unchanged
(a guard test pins that an old Blocked event with no trigger still folds).
What changes is what NEW commands may do:

- A task already Blocked with no trigger (possible today: the status set is
  open) stays readable, listable and editable (text, tags). Setting it
  `--status Blocked` again with no trigger is refused like any entry; a
  `--trigger X` repairs it (a trigger alone on a task holding none would
  DEFER it, so repair is `--status Blocked --trigger X`).
- `taskloom tasks check` (lint) reports each Blocked task with no trigger,
  one finding per task, so such rows are findable. Not auto-repaired
  (nothing in taskloom invents a blocker). Q5 asks whether to ship the
  finding.
- Go JSONL import: a Go task with status Blocked and a trigger imports as
  Blocked holding it (Go keeps a trigger with any status; import keeps it
  only where the new rule allows, as it does for Deferred); one with no
  trigger imports as Blocked with none, and is reported incomplete the way
  a Deferred-with-no-trigger already is. This follows `import.rs`'s existing
  treatment of `defers` and is inferred, to be confirmed in build.

## 5. Refusals and codes

| Code | When | Status | Args | Message (a DRAFT) |
|---|---|---|---|---|
| `tasks-blocker-required` (NEW, `BlockerRequired`) | entering `blocks` with no trigger given or held; `--status Blocked --clear-trigger` | FAILED_PRECONDITION (as `TriggerRequired`), CLI exit 48 | none | `a Blocked task needs a blocker: what it is waiting on` |
| `tasks-trigger-required` | unchanged, Deferred | | | unchanged |
| `tasks-trigger-with-status` | unchanged: a trigger with a status that takes none | | `status`, `defers` | unchanged |
| `tasks-unresolved` | `blocks` empty on a command | | `field: "blocks"` | existing |

A separate refusal, not a generalized `TriggerRequired`, because the
existing refusal has no args and its golden message
(`refusals.test.rs`) is Deferred's; a new type leaves every existing
golden and envelope byte-identical, and "blocker" is the word a person
needs. Each new diagnostic needs its catalog line and a
`diagnostic_samples()` entry (the catalog/sample test is two-way), a code
in `codes.test.rs`, and a golden in `refusals.test.rs` at build.

## 6. Tests (red now)

`crates/root/bin/taskloom/src/blocked.test.rs` (real binary, the interface
as a person types it) and `crates/core/application/tasks-application/src/view.test.rs`
(taxonomy values). One guard in `crates/core/domain/tasks/src/lib.test.rs`
passes today and must keep passing (old events fold). Domain-level tests of
the new command field (`blocks`, `BlockerRequired`, the transitions above)
are NOT written: they cannot compile before the field exists, which would
turn the whole crate's test build red; they are written first at build,
from section 3. Existing tests the build must update (they pin the old
five-status list): `main.test.rs` (`names`, the five statuses) and
`grammar.test.rs` (around the same list).

The row's done-when, mapped: (1) the statuses list test and
`test_blocked_is_a_default_status...`; (2) the refusal test drives add, set
and clear through the binary, and the build's mutation check is dropping
`blocks` from the aggregate's condition (this suite must go red); (3)
`test_open_lists_a_blocked_task...` (already green for `@open` alone, red
on its other assertions until Blocked exists); (4) the fold guard and the
untouched event shapes.

## 7. Open questions for the owner

Q1. Shape of the new command input. Options: (a) singular `blocks`, mirror
of `defers`, resolved by the application (recommended: matches the port
plan's "one `defers`" step 8 text, smallest change, generalizes later);
(b) a repeated `requires_trigger` set carrying every status needing a
trigger now (more general; but then `defers` is the one distinguished
member and the two overlap; better done with the configured taxonomy).

Q2. `deferred_since` for Blocked. Options: (a) keep the stamp, mask it on
read unless the status is Deferred (recommended: no new field, no event
change, honors "reuse, add no persisted field"); (b) a `blocked_since`
beside it (new field, new virtual tag `blocked`, a second stamp rule);
(c) stop stamping for non-`defers` (needs events to carry `defers`: a
wire change). Note the row's ruling forbids a new persisted FIELD for the
reason; (b) is that, so (a).

Q3. Is Blocked "active" (default view, scored, decays)? Options: (a) yes
(recommended: a blocked task still needs someone's attention and its age
should rise; the whole point of the sentence is visibility); (b) hidden by
default like Deferred, skipped by decay (the Deferred contract: "not now").
This is a product call on how the backlog reads.

Q4. `tasks-trigger-with-status` wording. It says "a trigger defers the task
to Deferred, so it cannot be given with Done": true, but incomplete now
(Blocked also takes one). Options: (a) leave it (recommended: golden
unchanged, still correct for what it names); (b) reword to list both
statuses (changes a golden and the envelope args).

Q5. Ship the lint finding for a Blocked task with no trigger? (a) yes
(recommended: cheap, makes pre-rule rows findable); (b) no: legacy rows
stay silent.

Q6. A flag spelling for the blocker. The rule says reuse the trigger field;
the flag need not be named so. (a) `--trigger` only (recommended: one
word, one rule, nothing to teach twice); (b) add `--blocker` as an alias
(nicer to read: `--status Blocked --blocker "..."`, but two spellings of
one field, and `--clear-trigger` would want a twin).

Q7. Relation to the `human` / `needs-decision` tags. Not decided here and
NOT interpreted by the source (ruled). Recommendation: no code reads those
tag names; the build's served text only says Blocked is the status for
"waiting on" and the tags classify WHO or WHAT, so both can appear on one
task. Migrating existing tagged tasks to Blocked is a triage activity, not
a command.

## 8. Build order (after review)

1. Proto: `blocks` on the two commands, `BlockerRequired`; catalog line,
   sample, `refuse!` arm and `refuses(...)` entries in `aggregate.rs`.
2. Domain tests first (section 3), then `lib.rs` rules.
3. Application: constants, `StatusInfo`, `add/change/import` pass `blocks`,
   the `deferred_since` read mask, lint finding.
4. CLI: render (no change expected), loadout text.
5. Update the two five-status tests; turn this suite green; mutation check.
