# The git-hook gates and their recipes (fmt, fmt-check, fmt-staged, test,
# test-staged, mutants-push, mutants-staged, mutants-all, lint-deps,
# secrets-scan-staged and the `_run` machinery and extractors) are
# gates/gates.just, imported below; this file gives them taskloom's
# parameters and keeps its own recipes (`build`, `lint`).
# cargo-deny's duplicate-version warnings stay in target/logs/lint-deps.log,
# not silenced in deny.toml.

TOP := `git rev-parse --show-toplevel`

import 'gates/gates.just'

# Cross-project dependency checks (dev::doctor, land, pins-check, pins-reachable): the
# shared dev module of rust-support's tools/dev, linked as .dev (gitignored;
# `tools/dev/install.sh` in a rust-support checkout). Optional: absent in a clone
# or CI without the sibling.
mod? dev '.dev'

# The staged tree is a sibling of the checkout, not under target/: cargo
# reads .cargo/config.toml from every parent directory, so under the checkout
# it would pick up a local-deps override (a generated dev-module config) and gate the
# sibling checkouts instead of the commit's pinned dependencies.
staged_tree := "../.{name}.staged"

# The two flavours the product is built and tested in: `purge` (the local
# default since owner ruling 2026-11-27: the cargo feature of that name, on
# every crate that has it) and `plain` (no prune verb and no Purge API compiled
# in). `TASKLOOM_FLAVOUR=plain just <build|lint|test|...>` runs a gate in the
# plain flavour; CI runs every gate in both. `install` follows it: purge.
flavour := env("TASKLOOM_FLAVOUR", "purge")
flavour_features := if flavour == "purge" { "--features purge" } else if flavour == "plain" { "" } else { error("TASKLOOM_FLAVOUR must be plain or purge, not " + flavour) }

# The flavour's feature, turned on for the tests (and refused for a mutation
# run by gates.just: a mutation run is of the plain flavour, so it needs
# `TASKLOOM_FLAVOUR=plain`).
feature_rules := if flavour == "purge" { "taskloom=purge" } else { "" }
features_prepare := ""

# Mutation kill-rate thresholds, percent, by crate path: the one place they
# are stated. A mutant is judged by the longest prefix its file matches; one
# matching none fails the gate, so a new tier gets a threshold before it gets
# code. core/wire is not here: .cargo/mutants.toml excludes it (generated).
# root/bin at 0 reports its survivors and refuses nothing: the composition root
# holds no logic, and the binary's wiring is shown by running it, not by unit
# tests. root/lib, the wiring the binary and its servers share, is a library
# with tests of its own, and held as the adapters are.
# Cherenkov is run once per family, each with its own config
# (.cargo/mutants.<family>.toml): "<family>=<crate>,<crate> ...". taskloom has
# one (.cargo/mutants.toml, every crate's), so none is named.
mutation_families := ""

mutation_thresholds := "crates/core/domain=90 crates/core/read-model=90 crates/core/ports=90 crates/core/application=90 crates/adapters=90 crates/root/lib=90 crates/root/bin=0"

# Staged paths outside any crate that can change what every crate builds or
# tests (bash globs, `*` crossing `/`): one of these staged tests the whole
# workspace.
workspace_wide := "Cargo.toml Cargo.lock rust-toolchain.toml proto/* .cargo/config.toml .cargo/config"

# Mutation-test the purge flavour: `tasks prune` and every Purge call, the code
# that deletes task history, which no other mutation recipe reaches (a mutation
# run is of the plain flavour: gates.just refuses a feature rule, and that stays).
# Its own recipe by the owner's ruling (2026-11-27): not a step of `check`, CI or
# the close-out. Cherenkov (`_cherenkov-judge`, as every mutation recipe) with
# `--features=purge` over the files of BASE..HEAD that `scripts/purge-files.sh`
# names (the non-test files with cfg(feature = "purge") and the modules they
# gate), one `-f` each, in HEAD's tree checked out alone (`_commit-tree`), so
# only crates that have the feature are built with it (the hollow pass the
# refusal guards against needs a crate without it). Judged by
# `_mutants-verdict` and `mutation_thresholds`, as every other recipe; its
# events and converted mutants.out are kept in target/logs/mutants-purge/.
# Commit first: it judges BASE..HEAD and refuses a tree with uncommitted Rust
# changes.
[positional-arguments]
[no-exit-message]
mutants-purge base:
    #!/usr/bin/env bash
    set -euo pipefail
    base=$1
    root='{{TOP}}'
    cd "$root"
    just --justfile "$root/justfile" _require-cherenkov mutants-purge
    git rev-parse --verify --quiet "$base^{commit}" >/dev/null \
        || { echo "FAIL mutants-purge: no commit $base" >&2; exit 1; }
    if ! git diff --quiet HEAD -- '*.rs'; then
        echo "FAIL mutants-purge: uncommitted Rust changes; the run judges BASE..HEAD" >&2
        exit 1
    fi
    mapfile -t gated < <(scripts/purge-files.sh)
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT
    : > "$work/purge.files"
    if [ "${#gated[@]}" -gt 0 ]; then
        git diff --name-only --no-renames --diff-filter=d "$base..HEAD" -- "${gated[@]}" > "$work/purge.files"
    fi
    if [ ! -s "$work/purge.files" ]; then
        echo "mutants-purge: no change to the purge-gated sources in $base..HEAD; nothing to mutate."
        exit 0
    fi
    MUTANTS_CARGO_ARGS=--features=purge just --justfile "$root/justfile" _commit-tree HEAD _cherenkov-purged "$base..HEAD" "$work/purge.files"

# Inside HEAD's tree (`_commit-tree`): `_cherenkov-judge` over the purge-gated
# files, run as the gate.
[positional-arguments]
[no-exit-message]
_cherenkov-purged scope files:
    @just --justfile '{{TOP}}/justfile' _run mutants-purge "$1" mutants just --justfile '{{TOP}}/justfile' _cherenkov-judge mutants-purge "$2"

# Build every crate. Needs protoc on PATH and access to github.com (angzarr-proto).
[no-exit-message]
build:
    #!/usr/bin/env bash
    set -euo pipefail
    terse=(-q --message-format=short)
    [ "${VERBOSE:-}" = 1 ] && terse=()
    exec just --justfile {{TOP}}/justfile _run build workspace cargo \
        cargo build "${terse[@]}" --manifest-path {{TOP}}/Cargo.toml --workspace {{flavour_features}}

# Clippy, warnings denied, including the core's purity rules
# (crates/core/clippy.toml), after `lint-os`: lefthook's `clippy` step. Clippy reads only the
# nearest clippy.toml, so the core's repeats the root's nesting threshold
# and every method the root's disallows (the file I/O the file-system seam
# holds); refuse to lint if they differ.
[no-exit-message]
lint:
    #!/usr/bin/env bash
    set -euo pipefail
    root=$(grep '^excessive-nesting-threshold' {{TOP}}/clippy.toml)
    core=$(grep '^excessive-nesting-threshold' {{TOP}}/crates/core/clippy.toml)
    if [ "$root" != "$core" ]; then
        echo "FAIL lint: clippy.toml ($root) and crates/core/clippy.toml ($core) disagree on nesting" >&2
        exit 1
    fi
    paths() { grep -o 'path = "[^"]*"' "$1" | sort -u; }
    missing=$(comm -23 <(paths {{TOP}}/clippy.toml) <(paths {{TOP}}/crates/core/clippy.toml) | tr '\n' ' ')
    if [ -n "$missing" ]; then
        echo "FAIL lint: crates/core/clippy.toml does not disallow what clippy.toml does: $missing" >&2
        exit 1
    fi
    {{TOP}}/scripts/os-cfg-check.sh
    terse=(-q --message-format=short)
    [ "${VERBOSE:-}" = 1 ] && terse=()
    exec just --justfile {{TOP}}/justfile _run lint workspace cargo \
        cargo clippy "${terse[@]}" --manifest-path {{TOP}}/Cargo.toml --workspace --all-targets {{flavour_features}} -- -D warnings

# Nothing in this workspace names an operating system (decision 4): that is
# angzarr's os crate's alone: no cfg naming one, `cfg!(`, `std::os::`, `split_paths` or
# target-specific dependency, tests included, but the allowlist's
# (scripts/os-cfg-allow.txt). `just lint` runs it first.
[no-exit-message]
lint-os:
    @{{TOP}}/scripts/os-cfg-check.sh

# The driven adapters that use the platform crates (angzarr's os,
# and the seams over it), with those crates' Windows implementors, compiled
# for a Windows target but not run: the quick check a Linux host can make of them before CI's Windows
# runner builds and tests the whole workspace natively (decision 5; see
# .github/workflows/ci.yml). Needs the x86_64-pc-windows-gnu target (`rustup target
# add`); no linker, since nothing is linked. The rest of the workspace is
# not checked: its C dependencies (psm, stacker) need a mingw C compiler.
[no-exit-message]
check-windows:
    #!/usr/bin/env bash
    set -euo pipefail
    terse=(-q --message-format=short)
    [ "${VERBOSE:-}" = 1 ] && terse=()
    exec just --justfile {{TOP}}/justfile _run check-windows platform cargo \
        cargo check "${terse[@]}" --manifest-path {{TOP}}/Cargo.toml --target x86_64-pc-windows-gnu \
        -p tasks-config -p project-registry --all-targets

# Where `just install` puts the Rust taskloom, the global taskloom since the
# owner's switch (2026-10-31): a cargo root of its own, the binary in
# <root>/bin, which the shell profile (~/.zshrc) puts FIRST on PATH, ahead
# of any other taskloom (cargo's default, ~/.cargo/bin, and the Go one's).
# TASKLOOM_RS_ROOT overrides it.
install_root := env("TASKLOOM_RS_ROOT", home_directory() / ".local/share/taskloom-rs")

# Build and install the taskloom binary into `install_root` (plan step 9), in
# the flavour `TASKLOOM_FLAVOUR` names, the purge one by default (owner ruling
# 2026-11-27); the binary is `taskloom` either way, no suffix.
#
# On Linux the program installed is the static one (musl, built by
# cargo-zigbuild, whose zig supplies the C toolchain), so the one program runs
# on the machine and in any container image, whatever libc it has: the machine
# needs zig, cargo-zigbuild and `rustup target add <arch>-unknown-linux-musl`.
# `scripts/static-binary-check.sh` refuses it first if it names an interpreter
# or a shared library. The version stamp is the build script's, as for any build.
# Other systems build and install as cargo does.
musl_target := arch() + "-unknown-linux-musl"
target_dir := env("CARGO_TARGET_DIR", TOP / "target")

[linux]
[no-exit-message]
install:
    cargo zigbuild --release --locked --target {{musl_target}} --manifest-path {{TOP}}/crates/root/bin/taskloom/Cargo.toml {{flavour_features}}
    {{TOP}}/scripts/static-binary-check.sh {{target_dir}}/{{musl_target}}/release/taskloom
    install -D -m 0755 {{target_dir}}/{{musl_target}}/release/taskloom {{install_root}}/bin/taskloom
    @echo "ok   install ({{install_root}}/bin/taskloom, static {{musl_target}}; it must come first on PATH, as ~/.zshrc puts it)"

[macos]
[windows]
[no-exit-message]
install:
    cargo install --locked --path {{TOP}}/crates/root/bin/taskloom --root {{install_root}} {{flavour_features}}
    @echo "ok   install ({{install_root}}/bin/taskloom; it must come first on PATH, as ~/.zshrc puts it)"

# Wire lefthook's git hooks into the repository's .git/hooks. Worktrees share
# .git/hooks, so this is once per clone, and again whenever lefthook.yml or
# gates/lefthook.yml names a hook not installed yet. Needs lefthook (1.13.6) and
# gitleaks (v8), both by `go install`; cargo-nextest and cargo-deny by
# `cargo install <name> --locked`; cherenkov (on PATH, with gdb 14 or later);
# jq, flock, setsid, ps and pkill.
hooks-install:
    lefthook install

# The gates' own self-tests: a throwaway worktree let go alone
# (gates/drop-worktree.sh, never a repository-wide prune), and the mutation
# verdict (`_mutants-verdict`) over fixture cargo-mutants-shaped outputs, the
# conversion of Cherenkov's events into them, and the refusal of a feature
# rule.
[no-exit-message]
selftest:
    @{{TOP}}/scripts/drop-worktree.selftest.sh
    @{{TOP}}/scripts/mutants-verdict.selftest.sh
    @{{TOP}}/scripts/cherenkov-outcomes.selftest.sh
    @{{TOP}}/scripts/nextest-build-binaries.selftest.sh
    @{{TOP}}/scripts/test-pkg.selftest.sh
    @{{TOP}}/scripts/static-binary-check.selftest.sh

# The tests of the named crates only, by cargo-nextest (the gates' `_tests`):
# the quick loop on one crate. `just test` runs every crate's.
[no-exit-message]
test-pkg +packages:
    @just --justfile '{{TOP}}/justfile' _require-nextest test-pkg
    @just --justfile '{{TOP}}/justfile' _run test-pkg "{{packages}}" tests just --justfile '{{TOP}}/justfile' _tests {{packages}}

# ===== Version (versionator, .versionator.yaml) =====
# VERSION holds the version; the binary's build script stamps it
# (crates/root/bin/taskloom/build.rs): v<MAJOR.MINOR.PATCH[-pre]> at its
# release tag on a clean tree, else with -<short hash> after it, and on a tree
# with a tracked change also -<YYYYMMDDTHHMMSS UTC> (no -dirty word).
# A change of version also writes the binary's Cargo.toml (versionator's
# `updates:`) and records it in Cargo.lock. No release recipe: a human cuts
# releases.

# Show the version VERSION holds.
[group('version')]
[doc("Show the version VERSION holds")]
show-version:
    @cd {{TOP}} && versionator output version

# Set the version, e.g. `just set-version 0.2.0` or `0.2.0-rc.1`.
[group('version')]
[doc("Set the version: set-version <version>")]
set-version version:
    @cd {{TOP}} && versionator set {{ version }} && just --justfile {{TOP}}/justfile _version-lock

# Bump the patch version (0.0.X).
[group('version')]
[doc("Bump the patch version (0.0.X)")]
bump-patch:
    @cd {{TOP}} && versionator bump patch inc && just --justfile {{TOP}}/justfile _version-lock

# Bump the minor version (0.X.0).
[group('version')]
[doc("Bump the minor version (0.X.0)")]
bump-minor:
    @cd {{TOP}} && versionator bump minor inc && just --justfile {{TOP}}/justfile _version-lock

# Bump the major version (X.0.0).
[group('version')]
[doc("Bump the major version (X.0.0)")]
bump-major:
    @cd {{TOP}} && versionator bump major inc && just --justfile {{TOP}}/justfile _version-lock

# Bump by the conventional commits since the last tag (feat: minor, fix: patch).
[group('version')]
[doc("Bump by the conventional commits since the last tag")]
bump:
    @cd {{TOP}} && versionator bump && just --justfile {{TOP}}/justfile _version-lock

# Cargo.lock records the binary's new version (versionator never touches it).
_version-lock:
    @cargo update --workspace --offline --quiet --manifest-path {{TOP}}/Cargo.toml
