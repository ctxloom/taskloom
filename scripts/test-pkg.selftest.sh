#!/usr/bin/env bash
# Self-test of `just test-pkg` with several packages, one of which does not
# declare the flavour's feature (`purge`): the recipe must turn a feature on
# only for the packages that declare it, as a single-package call does, so a
# multi-package call exits 0. A fake cargo stands in for the build and the
# runs: `metadata` is the real one's, and every other call fails the way cargo
# does when a selected package lacks a requested feature.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(dirname "$here")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "FAIL test-pkg.selftest: $*" >&2; exit 1; }

real_cargo=$(command -v cargo)
mkdir -p "$tmp/bin"
cat > "$tmp/bin/cargo" <<SH
#!/usr/bin/env bash
echo "\$*" >> "$tmp/cargo.log"
case "\$1" in
    metadata) exec "$real_cargo" "\$@" ;;
    nextest) [ "\${2:-}" = --version ] && exit 0 ;;
esac
packages=() features=()
while [ \$# -gt 0 ]; do
    case "\$1" in
        --package|-p) packages+=("\$2"); shift ;;
        --features) features+=("\$2"); shift ;;
    esac
    shift
done
[ "\${#features[@]}" -gt 0 ] || exit 0
meta=\$("$real_cargo" metadata --format-version 1 --no-deps --offline --manifest-path "$root/Cargo.toml")
for p in "\${packages[@]}"; do
    for f in "\${features[@]}"; do
        echo "\$meta" | jq -e --arg p "\$p" --arg f "\$f" '.packages[] | select(.name == \$p) | .features | has(\$f)' > /dev/null \
            || { echo "error: the package '\$p' does not contain this feature: \$f" >&2; exit 101; }
    done
done
exit 0
SH
chmod +x "$tmp/bin/cargo"

run() { # packages...
    : > "$tmp/cargo.log"
    PATH="$tmp/bin:$PATH" TASKLOOM_FLAVOUR=purge just --justfile "$root/justfile" test-pkg "$@" > "$tmp/out" 2>&1
}

# The package that has the feature alone: the baseline, which passes today.
run taskloom || fail "test-pkg taskloom failed: $(tail -5 "$tmp/out")"

# The package that has the feature with one that lacks it, in both orders.
run taskloom project-registry || fail "test-pkg taskloom project-registry failed: $(tail -5 "$tmp/out")"
run project-registry taskloom || fail "test-pkg project-registry taskloom failed: $(tail -5 "$tmp/out")"

# The feature is still turned on for the package that declares it.
run taskloom project-registry || fail "rerun failed"
grep -q -- '--features purge' "$tmp/cargo.log" || fail "purge was not turned on for taskloom: $(cat "$tmp/cargo.log")"
echo "ok test-pkg.selftest"
