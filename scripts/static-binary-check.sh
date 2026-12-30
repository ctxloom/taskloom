#!/usr/bin/env bash
# A static binary runs in any Linux image, Debian or Alpine, with any libc or
# none: it names no dynamic interpreter (no PT_INTERP program header, `INTERP`)
# and needs no shared library (no NEEDED entry in its dynamic section). `just
# install` on Linux builds one (x86_64/aarch64 musl) and runs this on it first.
#
# Usage: static-binary-check.sh <binary>; exit 1, its reason on stderr, when
# the path is no ELF executable or names an interpreter or a shared library.
set -euo pipefail
bin=${1:?usage: static-binary-check.sh <binary>}
[ -f "$bin" ] || { echo "static-binary-check: no binary at $bin" >&2; exit 1; }
headers=$(readelf -lW "$bin" 2>/dev/null) ||
    { echo "static-binary-check: $bin is not an ELF executable" >&2; exit 1; }
if grep -qE '^[[:space:]]*INTERP[[:space:]]' <<<"$headers"; then
    echo "static-binary-check: $bin names a dynamic interpreter (PT_INTERP)" >&2
    exit 1
fi
needed=$(readelf -dW "$bin" 2>/dev/null | grep -E '\(NEEDED\)' || true)
if [ -n "$needed" ]; then
    echo "static-binary-check: $bin needs shared libraries:" >&2
    sed -E 's/^.*Shared library: */  /' <<<"$needed" >&2
    exit 1
fi
