//! What taskloom's loadout is: the reference document (`go/loadout.yaml`,
//! which `scripts/go-companion-fixtures.sh` regenerates from its source),
//! with the factual changes the human reviewed and approved applied.
//!
//! Each change is an exact `(old, new)` pair on the fixture's raw bytes, and
//! each `old` must occur exactly once: if the source rewords a sentence a
//! pair changes, the pair no longer matches and the parity tests fail until
//! the pair is reviewed again; if the source changes any other text, the
//! expected text changes and the byte comparison fails, as it would with
//! no pairs at all. The numbers are the review's (the port plan's Decided:
//! "The prose Rust taskloom serves"; 12 on, the owner's ruling of
//! 2026-10-30 that taskloom serves no MCP). The install placeholder awaits
//! the human.

/// The reference loadout document, reviewed.
pub fn loadout() -> String {
    applied(
        &applied(
            &applied(
                &applied(
                    &applied(
                        &applied(
                            &applied(
                                &applied(
                                    &applied(
                                        &applied(
                                            &applied(include_str!("go/loadout.yaml"), LOADOUT),
                                            CONSOLIDATION,
                                        ),
                                        PURGE_BUILD_ONLY,
                                    ),
                                    PLANS_AS_FILES,
                                ),
                                PARKING_FLAGS,
                            ),
                            REVIEW_TAG,
                        ),
                        SCHEMA_INIT,
                    ),
                    TASK_NOTES,
                ),
                TASKLOOM_HOME,
            ),
            BLOCKED_STATUS,
        ),
        SESSION_BIND_RETIRED,
    )
}

/// Task notes (the owner's request, 2026-11-27, task used-elite), applied
/// after the changes above: the CLI's verbs name `tasks note add|edit|remove`,
/// and a task's text keeps its subject as its first line while provenance
/// and progress go in its notes. Each `old` is the text above's result.
pub const TASK_NOTES: &[(&str, &str)] = &[
    (
        concat!(
            "    first line is what the task IS (list views show only that line,\n",
            "    truncated at 80 characters); provenance goes on a later line.\n",
        ),
        concat!(
            "    first line is what the task IS (list views show only that line,\n",
            "    truncated at 80 characters); provenance and progress go in the task's\n",
            "    notes (`taskloom tasks note add <harp> <text>`).\n",
        ),
    ),
    (
        concat!(
            "        `--trigger`), `tasks set <harp>` (`--text`, `--status`, `--trigger`)\n",
            "        and `tasks tag add|remove <harp> <tag>`. A bare group (`taskloom\n",
            "        tasks`) prints its help, as `<command> --help` does: that is the\n",
        ),
        concat!(
            "        `--trigger`), `tasks set <harp>` (`--text`, `--status`, `--trigger`),\n",
            "        `tasks tag add|remove <harp> <tag>`, `tasks note add <harp> <text>`,\n",
            "        `tasks note edit <harp> <id> <text>` and `tasks note remove <harp>\n",
            "        <id>`. A bare group (`taskloom\n",
            "        tasks`) prints its help, as `<command> --help` does: that is the\n",
        ),
    ),
    (
        concat!(
            "        ~80 characters: lists show only that line); provenance goes on a\n",
            "        later line.\n",
        ),
        concat!(
            "        ~80 characters: lists show only that line), and it stays the subject:\n",
            "        provenance and progress go in NOTES, not the text. `tasks note add\n",
            "        <harp> <text>` adds one, numbered within its task from 1 and recording\n",
            "        the session that added it and when; `tasks note edit <harp> <id>\n",
            "        <text>` replaces one's text, recording who edited it and when; `tasks\n",
            "        note remove <harp> <id>` removes one. `tasks show` prints them (and\n",
            "        `--format json` carries them as `notes`); `tasks list` does not, but\n",
            "        `--term` matches their text.\n",
        ),
    ),
];

/// The Blocked status (the owner's acceptance of the spec,
/// `docs/plans/blocked-status.md`): the status line names it, and a
/// paragraph says it needs a blocker given as the trigger. Applied after the other changes.
pub const BLOCKED_STATUS: &[(&str, &str)] = &[(
    "        (~/.ctxloom/projects/<project-id>/state.db) and are keyed by harp IDs\n        (e.g. `swift-amber-falcon`). Statuses: `In Progress`, `To Do`,\n        `Deferred`, `Done`, `Archived`.\n",
    concat!(
        "        (~/.ctxloom/projects/<project-id>/state.db) and are keyed by harp IDs\n        (e.g. `swift-amber-falcon`). Statuses: `In Progress`, `To Do`,\n",
        "        `Blocked`, `Deferred`, `Done`, `Archived`.\n",
        "\n",
        "        `Blocked` means waiting on something, and the task must say what: set\n",
        "        it with `--status Blocked --trigger \"<what it waits on>\"` (a Blocked\n",
        "        task with no `--trigger` is refused). It stays in the default list;\n",
        "        `--clear-trigger` unblocks it, back to the status it was blocked from.\n",
        "        A bare `--trigger` on a task not Blocked defers it, as ever.\n",
    ),
)];

/// The owner's ruling of 2026-11-27 ("we should describe, in the
/// deletion/destructive features, that they're only available in the
/// appropriate build"): the one loadout text, shared by both builds, says
/// `tasks prune` exists only in the `taskloom-purge` build. Applied after
/// `LOADOUT`, whose result is each `old`.
pub const PURGE_BUILD_ONLY: &[(&str, &str)] = &[(
    "        `taskloom tasks prune` removes old finished tasks from the log for good (by\n",
    concat!(
        "        `taskloom tasks prune` (only in the taskloom-purge build) removes old finished\n",
        "        tasks from the log for good (by\n",
    ),
)];

/// The parking flags (the owner's request, 2026-11-12, "add icebox,
/// someday-maybe to the vocabulary, default schema, and document in
/// taskloom", and the owner's correction of their meanings the same day:
/// "icebox is something that is acknowledged as something that we want to
/// do, but complexity is such that its frozen. someday-maybe is a maybe
/// status"), applied after the changes above: `icebox` and `someday-maybe`
/// are seeded flat tags, each said beside the tag axes with its meaning,
/// its pairing with Deferred and a trigger, and its prior art. Each `old`
/// is the text above's result.
pub const PARKING_FLAGS: &[(&str, &str)] = &[(
    concat!(
        "        - `triage:blocks-release=<semver>` \u{2014} the one way to say a release\n",
        "          waits on this. No `release`, version or milestone tags.\n",
    ),
    concat!(
        "        - `triage:blocks-release=<semver>` \u{2014} the one way to say a release\n",
        "          waits on this. No `release`, version or milestone tags.\n",
        "        - `icebox` \u{2014} acknowledged as something we WANT to do, but frozen:\n",
        "          its complexity is such that it is parked, not dropped. A flat tag.\n",
        "          Pair it with status `Deferred` and a `--trigger` naming what would\n",
        "          thaw it (a prerequisite landed, the capacity found). (Prior art:\n",
        "          Pivotal Tracker's Icebox.)\n",
        "        - `someday-maybe` \u{2014} a MAYBE: it is uncertain whether it is wanted at\n",
        "          all, including what would be built only if someone asked. Weaker\n",
        "          than `icebox`, which says \"we want it, but it is hard\"; this says\n",
        "          \"we might not want it\". A flat tag; it too can be `Deferred`, its\n",
        "          `--trigger` the request or evidence that would show it is wanted.\n",
        "          (Prior art: GTD's Someday/Maybe list.) Both flags are seeded in\n",
        "          every new store; a store made before them admits them once a\n",
        "          person runs `taskloom manage schema permits add`.\n",
    ),
)];

/// The illuminated review's tag (the owner's request, 2026-11-12, "we'll
/// want to add a tag to the default schema for the illuminated code
/// review, probably by datetime"), applied after the changes above:
/// `review:illuminated=<YYYYMMDDHHMM>` is said beside the parking flags,
/// with its value's form, that one review's findings share it, and the
/// range enforced. Each `old` is the text above's result.
pub const REVIEW_TAG: &[(&str, &str)] = &[(
    concat!(
        "          every new store; a store made before them admits them once a\n",
        "          person runs `taskloom manage schema permits add`.\n",
    ),
    concat!(
        "          every new store; a store made before them admits them once a\n",
        "          person runs `taskloom manage schema permits add`.\n",
        "        - `review:illuminated=<YYYYMMDDHHMM>` \u{2014} a finding the illuminated code\n",
        "          review filed: its value is the review's START, in UTC, as twelve\n",
        "          digits (`review:illuminated=202611121530` is 15:30 UTC on\n",
        "          2026-11-12). Every finding of one review carries the SAME value, so\n",
        "          `taskloom tasks list --tag-query 'review:illuminated=<v>'` lists that\n",
        "          review's findings. One per task; the range 202501010000 to\n",
        "          209912312359 is enforced, so a date alone or a hyphenated one is\n",
        "          refused (a month or minute out of the calendar inside the range is\n",
        "          not). The `review:` namespace is open for later kinds of review.\n",
        "          Seeded in every new store; a store made before it admits it once a\n",
        "          person declares its three rules with `taskloom manage schema\n",
        "          declare`.\n",
    ),
)];

/// `taskloom manage schema init` and the area question (the general
/// default tag set; PENDING the owner's review of the prose), applied
/// after the changes above: the loadout names the command as a person's,
/// and carries an `init:` section: the one question ctxloom's init puts
/// to the human for taskloom (`questions` takes an id and a prompt, no
/// command), and the `setup_guidance` that maps the answer to `manage
/// schema init --area`. Each `old` is the text above's result.
pub const SCHEMA_INIT: &[(&str, &str)] = &[
    (
        "taskloom declares\n# none today.",
        "taskloom declares\n# setup_guidance and one question (the project's areas).",
    ),
    (
        r##"        Agents must not run `taskloom manage schema declare`, `taskloom manage
        schema permits add|remove` or `taskloom manage migrate schema` without
"##,
        r##"        Agents must not run `taskloom manage schema declare`, `taskloom manage
        schema init`, `taskloom manage schema permits add|remove` or `taskloom
        manage migrate schema` without
"##,
    ),
    (
        "        --governs <harp>` finds a task's plans).\n",
        concat!(
            "        --governs <harp>` finds a task's plans).\n",
            "\n",
            "init:\n",
            "  setup_guidance: |\n",
            "    A new project starts with taskloom's small general tag set (`taskloom\n",
            "    manage schema show`), its `area:` open to any key. Put the\n",
            "    `schema-areas` question to the person. If they name areas, run\n",
            "    `taskloom manage schema init --area <key>` once for each (repeat the\n",
            "    flag) and show them the preview; apply it with `--yes` only once they\n",
            "    agree: `area:` is then closed to exactly those keys. If they keep it\n",
            "    open, run nothing. Once a task is written `area:` is open and `init\n",
            "    --area` is refused: the person changes it with `taskloom manage schema\n",
            "    permits add|remove` instead. `--template ctxloom` is ctxloom's own\n",
            "    project's set, for that project alone.\n",
            "  questions:\n",
            "    - id: schema-areas\n",
            "      prompt: Do you want to customize this project's areas (components)? Give them, or keep area open.\n",
        ),
    ),
];

/// Plans become files (slice C, owner-ruled 2026-11-03), applied after the
/// changes above: the post-file-edit hook is `taskloom manage hook
/// stamp-plan` (taskloom is the one writer of a plan's `sessions:`), and a
/// plan is a `*.plan.md` file whose frontmatter holds its id, status, tags
/// and the tasks it governs. Each `old` is the text above's result.
pub const PLANS_AS_FILES: &[(&str, &str)] = &[
    (
        concat!(
            "      2. PostFileEdit matcher=plan files \u{2192} ctxloom hook stamp-plan\n",
            "         Records the active session's harp name in the file's YAML\n",
            "         frontmatter `sessions:` list. Plans and sessions cross-reference\n",
            "         automatically.\n",
        ),
        concat!(
            "      2. PostFileEdit \u{2192} taskloom manage hook stamp-plan\n",
            "         Records the active session's harp name in a plan file's (`*.plan.md`)\n",
            "         YAML frontmatter `sessions:` list; taskloom is the one writer of\n",
            "         that key. Plans and sessions cross-reference automatically.\n",
        ),
    ),
    (
        r##"      # tools. Plan-file filtering happens inside stamp-plan via
      # plans.IsPlanFile so the hook is cheap to install on every edit.
      - command: ctxloom
        args: [hook, stamp-plan]
"##,
        r##"      # tools. Plan-file filtering happens inside stamp-plan (a file named
      # *.plan.md) so the hook is cheap to install on every edit.
      - command: taskloom
        args: [manage, hook, stamp-plan]
"##,
    ),
    (
        r##"        When you edit a plan file (`CURRENT_PLAN.md`, `*-plan.md`,
        `docs/*-plan.md`), the active session's harp name is auto-stamped
        into the file's YAML frontmatter `sessions:` list. Plans and
        sessions cross-reference without a separate database.
"##,
        r##"        When you edit a plan file (`*.plan.md`), the active session's harp
        name is auto-stamped into the file's YAML frontmatter `sessions:`
        list. Plans and sessions cross-reference without a separate
        database. A plan is that file: its frontmatter holds its id, title,
        status, tags and the tasks it governs (`taskloom plans list
        --governs <harp>` finds a task's plans).
"##,
    ),
];

/// The CLI consolidation (slice A, owner-ruled 2026-11-03), applied after
/// the changes above: the commands are `taskloom <noun> <verb>` (`tasks`,
/// `manage`), `--format json` is the only machine flag (no `--json`), the
/// removed spellings say what replaced them, and a change previews unless
/// `--yes`. Each `old` is the text above's result.
pub const CONSOLIDATION: &[(&str, &str)] = &[
    (
        r##"        taskloom serves no MCP. Read with `list` (`--term`, `--tag-query`,
        `--status`, `--all`, `--compact`, `--limit`), `show <harp>...`,
        `summary`, `tags`, `permits`, `schema`; write with `add <text>`
        (`--tag`, `--status`, `--trigger`), `edit <harp> <text>`, `status
        <harp> <status>` and `tag <harp> --add/--remove`. `<command> --help`
        is the reference. Echo a task's harp back when you name it later.
"##,
        r##"        taskloom serves no MCP. Commands are `taskloom <noun> <verb>`. Read
        with `tasks list` (`--term`, `--tag-query`, `--status`, `--all`,
        `--compact`, `--limit`), `tasks show <harp>...`, `tasks summary`,
        `manage schema tags list`, `manage schema permits list` and `manage
        schema show`; write with `tasks add <text>` (`--tag`, `--status`,
        `--trigger`), `tasks set <harp>` (`--text`, `--status`, `--trigger`)
        and `tasks tag add|remove <harp> <tag>`. A bare group (`taskloom
        tasks`) prints its help, as `<command> --help` does: that is the
        reference. There is no `help` command. Echo a task's harp back when
        you name it later.
"##,
    ),
    (
        r##"        - Enumerate with `--compact` and/or `--limit`: a bare `list --json`
          returns every task's whole body.
"##,
        r##"        - Enumerate with `--compact` and/or `--limit`: a bare `tasks list
          --format json` returns every task's whole body.
"##,
    ),
    (
        r##"        - Never read the store (`state.db`) directly: it is an append-only
          log, and only the CLI folds it to current state.
"##,
        r##"        - Never read the store (`state.db`) directly: it is an append-only
          log, and only the CLI folds it to current state.
        - The old spellings (`taskloom list`, `add`, `show`, `status`, `edit`,
          `tag`, `tags`, `summary`, `lint`, `prune`, `schema`, `plan`,
          `watch`, and the old json shorthand flag) are removed, not aliased: each
          prints `removed: use <new command>` and exits 48.
        - Exit codes: 0 success (16 under `--detailed-exitcode`; 17 for a
          preview that would change something); 32 the
          command tried and something broke (a store that cannot be used, a
          write that failed); 48 the request or the state forbids it (bad
          arguments, a tag no permit admits, no such task, a removed
          spelling) and nothing was changed; 49 a `check` found violations.
"##,
    ),
    (
        r##"## Use `--json` FIRST, paired"##,
        r##"## Use `--format json` FIRST, paired"##,
    ),
    (
        r##"EVERY taskloom command takes `--json` (shorthand for `--format json`;
        `--format` also accepts text). If you are an agent,
        `--json` is your surface"##,
        r##"EVERY taskloom command takes `--format json` (`--format` also accepts
        text; there is no shorthand flag). If you are an agent,
        `--format json` is your surface"##,
    ),
    (
        r##"            # A GROUP serializes as a LIST and a SINGLE value as an OBJECT, so
            # one id is a bare object and several are an array. The shape
            # follows what you ASKED FOR, not what was found."##,
        r##"            # The shape follows the command's CONTRACT, not how many came
            # back: a command that can name only ONE item (set, add, note
            # add) answers a bare object; a command that can take or return
            # SEVERAL (show, list, any query) ALWAYS answers an array, even
            # when it holds one. `show` is variadic, so one id is `.[0]`."##,
    ),
    (
        r##"            taskloom show <harp> --json | jq -r '.text'
            taskloom show <harp-a> <harp-b> --json | jq -r '.[].text'"##,
        r##"            taskloom tasks show <harp> --format json | jq -r '.value[0].text'
            taskloom tasks show <harp-a> <harp-b> --format json | jq -r '.value[].text'"##,
    ),
    (
        r##"            taskloom list --all --json | jq -r '.[].harp_id'
            taskloom list --all --json | jq -r '.[]|select(.tags[]?=="human:decision")|.harp_id'"##,
        r##"            taskloom tasks list --all --format json | jq -r '.value[].harp_id'
            taskloom tasks list --all --format json | jq -r '.value[]|select(.tags[]?=="human:decision")|.harp_id'"##,
    ),
    (
        r##"**If `--json` fails, or"##,
        r##"**If `--format json` fails, or"##,
    ),
    (
        r##"        - `taskloom show`'s text form"##,
        r##"        - `taskloom tasks show`'s text form"##,
    ),
    (
        r##"so a following `edit` (which replaces the"##,
        r##"so a following `tasks set --text` (which replaces the"##,
    ),
    (
        r##"            taskloom list --term <symbol, path, or error string>
            taskloom list --tag-query <area>"##,
        r##"            taskloom tasks list --term <symbol, path, or error string>
            taskloom tasks list --tag-query <area>"##,
    ),
    (
        r##"        `taskloom prune` removes old"##,
        r##"        `taskloom tasks prune` removes old"##,
    ),
    (
        r##"        `taskloom prune --yes` unless asked"##,
        r##"        `taskloom tasks prune --yes` unless asked"##,
    ),
    (
        r##"            taskloom list --all --json | jq -r '.[]|select(.text|test("<symbol>"))|.harp_id'
            taskloom list --term <symbol|path|error> --json
            taskloom list --tag-query <area>"##,
        r##"            taskloom tasks list --all --format json | jq -r '.value[]|select(.text|test("<symbol>"))|.harp_id'
            taskloom tasks list --term <symbol|path|error> --format json
            taskloom tasks list --tag-query <area>"##,
    ),
    (
        r##"        `taskloom schema --json` (enums, ranges and scalar targets, enforced
        on write), `taskloom tags --json` (what is in use) and `taskloom
        permits --json`."##,
        r##"        `taskloom manage schema show --format json` (enums, ranges and scalar
        targets, enforced on write), `taskloom manage schema tags list
        --format json` (what is in use) and `taskloom manage schema permits
        list --format json`."##,
    ),
    (
        r##"        Agents must not run `taskloom schema declare`, `taskloom permit`,
        `taskloom revoke` or `taskloom schema import-config` without"##,
        r##"        Agents must not run `taskloom manage schema declare`, `taskloom manage
        schema permits add|remove` or `taskloom manage migrate schema` without"##,
    ),
    (
        r##"Reading the rules (`taskloom schema`, `taskloom
        schema export`, `taskloom schema check`) needs no permission."##,
        r##"Reading the rules (`taskloom manage schema
        show`, `export` and `check`) needs no permission. Changes preview by
        default: `--yes` applies them, `--dry-run` never does."##,
    ),
];

pub const LOADOUT: &[(&str, &str)] = &[
    // 5. run.description: built from the Rust repository; the SQLite store.
    (
        "(built from github.com/ctxloom/ctxloom, cmd/taskloom). Tasks live in a per-project append-only log\n    \
         at ~/.ctxloom/tasks/<project-id>.jsonl keyed by harp IDs",
        "(built from github.com/ctxloom/taskloom, crates/root/bin/taskloom). Tasks live in a per-project append-only log\n    \
         at ~/.ctxloom/projects/<project-id>/state.db keyed by harp IDs",
    ),
    // 6. run.installation: Rust has no install channel yet.
    (
        "    The ctxloom install script and `brew install ctxloom/tap/taskloom` ship the\n    \
         taskloom binary (fallback: go install github.com/ctxloom/ctxloom/cmd/taskloom@latest).\n",
        "    \u{ab}HUMAN: how the Rust taskloom binary is installed; it has no install channel yet.\u{bb}\n",
    ),
    // 9. The fragment: the SQLite store.
    (
        "(~/.ctxloom/tasks/<project-id>.jsonl) and are keyed by harp IDs",
        "(~/.ctxloom/projects/<project-id>/state.db) and are keyed by harp IDs",
    ),
    // 10. The fragment: the formats Rust's --format accepts.
    (
        "`--format` also accepts yaml, toml, text, markdown).",
        "`--format` also accepts text).",
    ),
    // 12. CLI only (owner ruling, 2026-10-30): taskloom serves no MCP, so the
    // bundle's version is a major one.
    (
        "  version: 1.2.0\n",
        "  version: 2.0.0\n",
    ),
    // 13. CLI only: run.description.
    (
        "through the task MCP tools served by `taskloom mcp` (registered by this\n    \
         bundle) or the `taskloom` CLI.",
        "through the `taskloom` CLI alone (it serves no MCP).",
    ),
    // 14. CLI only: run.notes ships no MCP server.
    (
        "    This bundle ships two ctxloom hooks and one MCP server:\n",
        "    This bundle ships two ctxloom hooks:\n",
    ),
    // 15. CLI only: run.notes' MCP server item.
    (
        "\n      \
         3. MCP server `taskloom` \u{2192} `taskloom mcp`\n         \
         Serves task_list / task_add / task_set_status / task_edit over\n         \
         stdio from the standalone taskloom binary. Requires `taskloom` on\n         \
         PATH; a missing binary degrades to no task tools, never a blocked\n         \
         startup.\n\
         \n",
        "\n",
    ),
    // 16. CLI only: run.installation delivers no MCP server.
    (
        "(it delivers the hooks and MCP server\n",
        "(it delivers the hooks\n",
    ),
    // 17. CLI only: no `manage` to register a server with.
    (
        "Without ctxloom, the binary\n    \
         self-registers: `taskloom manage install`.\n",
        "Without ctxloom, put\n    \
         `taskloom` on PATH: the CLI needs no registering.\n",
    ),
    // 18. CLI only: no mcp block (it held notes 7 and 8 of the review).
    (
        "  mcp:\n    \
         taskloom:\n      \
         command: taskloom\n      \
         args:\n        \
         - mcp\n      \
         notes: |\n        \
         The standalone task-store MCP server (built from github.com/ctxloom/ctxloom,\n        \
         cmd/taskloom). The\n        \
         project and session resolve per call from CTXLOOM_PROJECT_ID /\n        \
         CTXLOOM_SESSION_HARP (exported by ctxloom run) or the working\n        \
         directory.\n      \
         installation: brew install ctxloom/tap/taskloom\n\
         \n",
        "",
    ),
    // 19. CLI only: the fragment's MCP tools become the CLI, with the
    // MCP instructions' rules an agent still needs.
    (
        "        ## MCP tools (served by `taskloom mcp`)\n\
         \n        \
         - `task_list({statuses?, term?, include_completed?, include_summary?})`\n          \
         \u{2014} list/filter tasks. Set `include_summary: true` to also get\n          \
         per-status counts plus the in-progress harp IDs.\n        \
         - `task_add({text, status?, trigger?})` \u{2014} add a task with a fresh\n          \
         harp ID. Default status is `\"To Do\"`; `\"Deferred\"` requires a\n          \
         `trigger` (the condition that should revive it).\n        \
         - `task_set_status({harp_id, status, trigger?})` \u{2014} move a task\n          \
         between statuses.\n        \
         - `task_edit({harp_id, text})` \u{2014} replace a task's text in place.\n\
         \n        \
         Tasks are created and updated only through these tools (or the\n        \
         `taskloom` CLI). The harp ID appears in `task_list` output so you can\n        \
         reference a specific task in later calls.\n\
         \n",
        "        ## The CLI is the only surface\n\
         \n        \
         taskloom serves no MCP. Read with `list` (`--term`, `--tag-query`,\n        \
         `--status`, `--all`, `--compact`, `--limit`), `show <harp>...`,\n        \
         `summary`, `tags`, `permits`, `schema`; write with `add <text>`\n        \
         (`--tag`, `--status`, `--trigger`), `edit <harp> <text>`, `status\n        \
         <harp> <status>` and `tag <harp> --add/--remove`. `<command> --help`\n        \
         is the reference. Echo a task's harp back when you name it later.\n\
         \n        \
         - `--tag-query` is POSTFIX: tags first, operator after\n          \
         (`human:decision/area:cli/and`, `human:decision/not`).\n        \
         - Enumerate with `--compact` and/or `--limit`: a bare `list --json`\n          \
         returns every task's whole body.\n        \
         - A command's stderr may carry DEAD LETTER lines: each almost\n          \
         certainly marks a taskloom bug, so show them to the user.\n        \
         - Never read the store (`state.db`) directly: it is an append-only\n          \
         log, and only the CLI folds it to current state.\n\
         \n",
    ),
    // 20. CLI only: no second surface to share JSON keys with.
    (
        "        `Task`'s JSON tags are a cross-surface contract: the CLI and the MCP tools\n        \
         emit the same snake_case keys, so one jq filter works against either.\n\
         \n",
        "",
    ),
    // 21. CLI only: no MCP parameter names to differ from.
    (
        "        Note the CLI flag names differ from the MCP parameter names: `--status`\n        \
         (singular) and `--all`, not `statuses`/`include_completed`. A mistyped flag",
        "        `--status` is singular (repeat it), and `--all` is what shows finished\n        \
         and Deferred tasks. A mistyped flag",
    ),
    // 22. Record only what is still to do (the MCP instructions' rule).
    (
        "If it satisfies a task only in part, edit\n        \
         the task to record what is now done and what remains, instead of\n        \
         leaving it whole and letting the next person redo the finished half.",
        "If it satisfies a task only in part, edit\n        \
         the task down to what REMAINS: record only what is still to do. A\n        \
         task carrying its own finished half reads as work never started.",
    ),
    // 23. The first line is the subject (the MCP instructions' rule).
    (
        "        A task earns its length with judgment a later reader cannot recompute.\n",
        "        The first line of a task's text is its SUBJECT (what the task IS, in\n        \
         ~80 characters: lists show only that line); provenance goes on a\n        \
         later line.\n\
         \n        \
         A task earns its length with judgment a later reader cannot recompute.\n",
    ),
    // 11. The fragment: tags, read through the CLI (`schema`, `tags`,
    // `permits`), and tag permits, which only Rust has (the settled tag
    // vocabulary, session inept-sixth-stick, 2026-10-27); the owner's
    // advisory on permitting (2026-10-30), naming every command that
    // changes the store's tag rules now that they exist
    // (red/self-hosted-schema).
    (
        "        this paragraph is the reason.\n\
         \n",
        "        this paragraph is the reason.\n\
         \n        \
         Tags are `(namespace:)key(=value)`. Before choosing one, read\n        \
         `taskloom schema --json` (enums, ranges and scalar targets, enforced\n        \
         on write), `taskloom tags --json` (what is in use) and `taskloom\n        \
         permits --json`. Where the project declares tag permits, a tag they\n        \
         do not permit is REFUSED on write: choose a permitted tag that says\n        \
         the same thing, or propose the one you need to the human. Never coin\n        \
         a near-twin that happens to pass.\n\
         \n        \
         Agents must not run `taskloom schema declare`, `taskloom permit`,\n        \
         `taskloom revoke` or `taskloom schema import-config` without\n        \
         explicit permission from the human for that specific change \u{2014} they\n        \
         change the store's tag rules, agents can widen them and frequently\n        \
         will; ask first. Reading the rules (`taskloom schema`, `taskloom\n        \
         schema export`, `taskloom schema check`) needs no permission.\n\
         \n",
    ),
];

/// The retired `ctxloom hook session-bind` (the owner's ruling, 2026-12-05,
/// "fix it"), applied after the changes above: ctxloom records a session
/// start's bind itself through `hook <engine> execute <event>`, so the
/// loadout installs no SessionStart hook and its notes describe one hook;
/// stamp-plan reads `CTXLOOM_SESSION` (the session's resource name), not
/// the retired `CTXLOOM_SESSION_HARP`. Each `old` is the text above's
/// result.
pub const SESSION_BIND_RETIRED: &[(&str, &str)] = &[
    (
        concat!(
            "    This bundle ships two ctxloom hooks:\n",
            "\n",
            "      1. SessionStart \u{2192} ctxloom hook session-bind\n",
            "         Records the backend session_id \u{2194} harp mapping in\n",
            "         the session's record so resume and the transcript capture can\n",
            "         find the session.\n",
            "\n",
            "      2. PostFileEdit",
        ),
        concat!(
            "    This bundle ships one ctxloom hook:\n",
            "\n",
            "      1. PostFileEdit",
        ),
    ),
    (
        concat!(
            "hooks are safe to install before session harp-naming is active (stamp-plan\n",
            "    no-ops when CTXLOOM_SESSION_HARP is unset).",
        ),
        concat!(
            "hooks are safe to install before a session is named (stamp-plan\n",
            "    no-ops when CTXLOOM_SESSION is unset).",
        ),
    ),
    (
        concat!(
            "    session_start:\n",
            "      # Fires once per backend session with the session id and transcript\n",
            "      # path in the JSON payload. ctxloom hook session-bind reads those,\n",
            "      # looks up CTXLOOM_SESSION_HARP from env, and records the mapping in\n",
            "      # the session's record. This is the bind path \u{2014} resume and the\n",
            "      # transcript capture rely on the resulting record.\n",
            "      #\n",
            "      # pre_tool_fallback: the bind is first-bind-wins idempotent, so on\n",
            "      # agents without a session-start event it may fire on\n",
            "      # PreToolUse instead \u{2014} the session binds at the first tool call.\n",
            "      - command: ctxloom\n",
            "        args: [hook, session-bind]\n",
            "        type: command\n",
            "        pre_tool_fallback: true\n",
            "    post_file_edit:\n",
        ),
        "    post_file_edit:\n",
    ),
];

/// `go` with each pair applied, each `old` found exactly once.
pub fn applied(go: &str, pairs: &[(&str, &str)]) -> String {
    let mut text = go.to_string();
    for (old, new) in pairs {
        let found = text.matches(old).count();
        assert!(
            found == 1,
            "a reviewed change's old text occurs {found} times, not once, in Go's text: \
             Go has changed it, so review the change again: {old:?}"
        );
        text = text.replacen(old, new, 1);
    }
    text
}

/// TASKLOOM_HOME (the owner's ruling, 2026-11-28), applied after the changes
/// above: the setup guidance says taskloom's data directory is
/// `TASKLOOM_HOME`, else `$HOME/.taskloom`, and asks the setup interview to map
/// it to the person's own `~/.taskloom` where a session has a home of its own. Each `old` is the text above's
/// result.
pub const TASKLOOM_HOME: &[(&str, &str)] = &[(
    "    project's set, for that project alone.\n",
    concat!(
        "    project's set, for that project alone.\n",
        "\n",
        "    taskloom keeps the project registry and every store in its data\n",
        "    directory: `TASKLOOM_HOME` when it is set, else `$HOME/.taskloom`. When\n",
        "    the agent runs with a session home of its own (ctxloom's `session_home:\n",
        "    session`), map `TASKLOOM_HOME` to the person's own `~/.taskloom` in\n",
        "    ctxloom's environment config, so every session reads the same stores;\n",
        "    without it a session sees an empty, unregistered project and no error.\n",
        "    Show the person the change before writing it.\n",
    ),
)];
