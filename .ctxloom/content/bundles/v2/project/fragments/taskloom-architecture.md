---
tags:
  - domain
  - architecture
---
# taskloom: architecture vocabulary

taskloom is the Rust rewrite of taskloom, whose crates ctxloom also
depends on (by git): hexagonal architecture around
CQRS/event sourcing, built on **annals** (event-sourcing kernel, store
contract, `annals_diagnostic`) and **angzarr** (`angzarr-proto` wire types,
`angzarr-build` code generation from `proto/`).

- **Ring / role**: every crate lives at `crates/<ring>/<role>/<crate>`; the
  path is the architecture. Rings: `core`, `adapters`, `root`.
- `core/wire`: generated prost types. `core/domain`: **aggregates**
  (decide, apply), the write side. `core/read-model`: **projectors**, the
  query side. `core/ports`: traits the core needs. `core/application`:
  command and query handlers.
- `adapters/driven`: port implementations (stores, clock, git).
  `adapters/driving`: the CLI (taskloom serves no MCP), gRPC later —
  translation only. `root/bin`: the
  composition root.
- **Aggregate vs. read model**: entities are aggregates; anything listed is a
  projector's read model. The write side never reads a projection.
- **Store**: `annals-store-sql` (SQLite), one database per project at
  `~/.taskloom/projects/<project-id>/state.db`; held to annals' store contract.
- **Diagnostic**: every error carries a stable crate-prefixed code, args and an
  en-US Fluent message.
- **Tasks domain**: the first domain ported; tasks can be deferred with a
  revive condition (`deferred_since`), listed by the task-list projector.
