#!/usr/bin/env bash
# Self-test of scripts/static-binary-check.sh: it accepts a complete, executable
# static ELF program for this machine, and refuses an object file, a shared
# object (with no dependencies too), a truncated file, a file that is not
# executable, a dynamic program, a script and a missing file. Needs a C
# compiler that can link statically; without one the test says so and passes.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
check="$here/static-binary-check.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "FAIL static-binary-check.selftest: $*" >&2; exit 1; }
cc=$(command -v cc || command -v gcc || true)
[ -n "$cc" ] || { echo "skip static-binary-check.selftest: no C compiler"; exit 0; }
echo 'int main(void){return 0;}' > "$tmp/p.c"
echo 'int f(void){return 1;}' > "$tmp/l.c"
"$cc" -static -o "$tmp/static" "$tmp/p.c" 2>/dev/null ||
    { echo "skip static-binary-check.selftest: cannot link statically here"; exit 0; }
"$cc" -c -o "$tmp/object.o" "$tmp/l.c"
"$cc" -shared -nostdlib -fPIC -o "$tmp/shared.so" "$tmp/l.c"
"$cc" -o "$tmp/dynamic" "$tmp/p.c"
head -c 2000 "$tmp/static" > "$tmp/truncated"; chmod +x "$tmp/truncated"
size=$(wc -c <"$tmp/static")
head -c $((size - 64)) "$tmp/static" > "$tmp/cut-end"; chmod +x "$tmp/cut-end"
cp "$tmp/static" "$tmp/not-executable"; chmod -x "$tmp/not-executable"
printf '#!/bin/sh\nexit 0\n' > "$tmp/script"; chmod +x "$tmp/script"
chmod +x "$tmp/object.o" "$tmp/shared.so"

"$check" "$tmp/static" || fail "a complete static program was refused"
for bad in object.o shared.so truncated cut-end not-executable dynamic script missing; do
    if "$check" "$tmp/$bad" 2>/dev/null; then fail "$bad was accepted"; fi
done
echo "ok   static-binary-check.selftest"
