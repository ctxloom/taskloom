#!/usr/bin/env bash
# nextest's setup script `build-binaries` (.config/nextest.toml): build the
# `taskloom` binary the acceptance tests of the `taskloom` package run, ONCE
# per nextest run, and name it to every test through $NEXTEST_ENV
# (https://nexte.st/docs/configuration/setup-scripts/). nextest runs one
# process per test, and each used to run its own `cargo build` of the binary:
# three concurrent runs put about sixty cargo processes on one machine.
#
# - TASKLOOM_TEST_BINARY: `taskloom`, with `purge` unless TASKLOOM_FLAVOUR is
#   `plain` (the justfile's flavour, default purge, which turns the feature on
#   for the tests too); crates/root/bin/taskloom/src/main.test.rs `binary()`.
#
# nextest runs it from the workspace root with the run's environment, so the
# build lands in the target directory of the tests (CARGO_TARGET_DIR, when the
# gates set one). It builds the dev profile; a test built in another profile
# ignores the path (`binary()` checks the directory) and builds for itself.
set -euo pipefail
: "${NEXTEST_ENV:?run by nextest as a setup script, which names the file to write}"
cargo=${CARGO:-cargo}

features=(--features purge)
[ "${TASKLOOM_FLAVOUR:-purge}" = plain ] && features=()

# The executable cargo built, from its JSON messages (diagnostics render to
# stderr, which nextest shows on a failure). A Windows jq ends its line CRLF.
exe=$("$cargo" build --quiet --message-format=json-render-diagnostics --package taskloom \
        "${features[@]}" --bin taskloom \
    | jq -r 'select(.reason == "compiler-artifact" and .target.name == "taskloom"
        and .executable != null) | .executable' | tr -d '\r')
if [ ! -x "$exe" ]; then
    echo "nextest-build-binaries: cargo named no executable (got '$exe')" >&2
    exit 1
fi
# Run from a copy: <profile>/taskloom is where any cargo build of the package
# writes, and one of another flavour meanwhile must not change what the tests run.
kept="$(dirname "$exe")/test-binaries"
mkdir -p "$kept"
cp "$exe" "$kept/.taskloom.$$"
mv -f "$kept/.taskloom.$$" "$kept/$(basename "$exe")"
echo "TASKLOOM_TEST_BINARY=$kept/$(basename "$exe")" >> "$NEXTEST_ENV"
