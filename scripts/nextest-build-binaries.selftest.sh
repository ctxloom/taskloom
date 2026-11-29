#!/usr/bin/env bash
# Self-test of scripts/nextest-build-binaries.sh: with a fake cargo it builds
# ONCE, with the flavour's features, and names the copied binary in
# TASKLOOM_TEST_BINARY; and the nextest config runs it for the taskloom package.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(dirname "$here")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "FAIL nextest-build-binaries.selftest: $*" >&2; exit 1; }

mkdir -p "$tmp/target/debug"
printf '#!/bin/sh\n' > "$tmp/target/debug/taskloom"
chmod +x "$tmp/target/debug/taskloom"
cat > "$tmp/cargo" <<SH
#!/bin/sh
echo "\$*" >> "$tmp/cargo.log"
echo '{"reason":"compiler-artifact","target":{"name":"taskloom"},"executable":"$tmp/target/debug/taskloom"}'
SH
chmod +x "$tmp/cargo"

run() { # flavour
    : > "$tmp/env"; : > "$tmp/cargo.log"
    NEXTEST_ENV="$tmp/env" CARGO="$tmp/cargo" TASKLOOM_FLAVOUR="$1" "$here/nextest-build-binaries.sh" \
        || fail "the script failed ($1)"
}
run purge
[ "$(wc -l < "$tmp/cargo.log")" = 1 ] || fail "not one cargo invocation: $(cat "$tmp/cargo.log")"
grep -q -- '--features purge' "$tmp/cargo.log" || fail "purge flavour built without the feature"
grep -qx "TASKLOOM_TEST_BINARY=$tmp/target/debug/test-binaries/taskloom" "$tmp/env" || fail "binary not named: $(cat "$tmp/env")"
[ -x "$tmp/target/debug/test-binaries/taskloom" ] || fail "no copy kept"
run plain
grep -q -- '--features' "$tmp/cargo.log" && fail "plain flavour built with a feature"

grep -q "build-binaries" "$root/.config/nextest.toml" || fail "nextest.toml does not run the script"
grep -q "package(taskloom)" "$root/.config/nextest.toml" || fail "script not filtered to the taskloom package"
echo "ok nextest-build-binaries.selftest"
