---
tags:
  - domain
  - architecture
---
# taskloom: architecture vocabulary

taskloom is the Rust port of ctxloom's task tracker, whose crates ctxloom
also depends on (by git, pinned by commit): hexagonal architecture around
CQRS/event sourcing, built on **angzarr** (`angzarr-embedded`, the in-app
kernel and runtime; `angzarr-ports`, the store traits; `angzarr-build`,
code generation from `proto/`), **tagma** (the tag grammar and query
engine) and **rust-support**'s platform crates (`os`, `file-system`,
`file-lock`, `coded-diagnostic`, `presentation`, `exit-code`).

- **Ring / role**: every crate lives at `crates/<ring>/<role>/<crate>`; the
  path is the architecture. Rings: `core`, `adapters`, `root`.
- `core/wire`: generated prost types. `core/domain`: **aggregates**
  (decide, apply), the write side. `core/read-model`: **projectors**, the
  query side. `core/ports`: traits the core needs. `core/application`:
  a context's use cases (one unit per use case, one `Service` composing
  them) and `kernel-runner`, the one way a command runs through the kernel.
- `adapters/driven`: port implementations (stores, clock, git).
  `adapters/driving`: the CLI (taskloom serves no MCP), gRPC later —
  translation only. `root/lib`: the wiring as a library (`tasks-lib`).
  `root/bin`: the composition root.
- **Aggregate vs. read model**: entities are aggregates; anything listed is a
  projector's read model. The write side never reads a projection.
- **Contexts**: plans are downstream of tasks (a plan's `governs:` names task
  ids; no task names a plan). Plans are files, not store streams.
- **Store**: angzarr-embedded's `angzarr-store-sqlite`, one database per
  project at `~/.taskloom/projects/<project-id>/state.db`, owner-only (0700/0600),
  migrated on open with a backup; an older generation's store is an archive,
  refused untouched.
- **Diagnostic**: every error is a stable code (`code!`, prefixed with its
  crate's name), args and an en-US Fluent message; no English crosses.
- **Exit codes**: rust-support's convention — 0 ok, 32 failure, 48 decline,
  49 check found violations.
- **Tasks domain**: tasks can be deferred with a revive condition, listed by
  the task-list projector; tags follow the store's schema stream.
