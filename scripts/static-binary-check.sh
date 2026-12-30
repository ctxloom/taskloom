#!/usr/bin/env bash
# A static binary runs in any Linux image, Debian or Alpine, with any libc or
# none: it is a COMPLETE, EXECUTABLE ELF PROGRAM for this machine, it names no
# dynamic interpreter (no PT_INTERP program header, `INTERP`) and needs no
# shared library (no NEEDED entry in its dynamic section). `just install` on
# Linux builds one (x86_64/aarch64 musl) and runs this on it first.
#
# Accepted: a regular file with an execute bit; an ELF EXEC, or a DYN that is
# a position-independent executable (static-pie), never a shared object or an
# object file; whose machine is this machine's (`uname -m`); whole: every
# program header and section header and every segment inside the file
# (readelf reading it says nothing of truncation); no interpreter, no needed
# library.
#
# Usage: static-binary-check.sh <binary>; exit 1, its reason on stderr, when
# it is not.
set -euo pipefail
bin=${1:?usage: static-binary-check.sh <binary>}
refuse() { echo "static-binary-check: $bin $1" >&2; exit 1; }
[ -f "$bin" ] || { echo "static-binary-check: no binary at $bin" >&2; exit 1; }
[ -x "$bin" ] || refuse "is not executable"
size=$(wc -c <"$bin")
# readelf's own words when it reads the file: it complains (Error, Warning)
# of what is cut short or damaged, and says nothing of what is whole.
read_all=$(readelf -hlW "$bin" 2>&1) || refuse "is not an ELF file"
grep -qE '^[[:space:]]*Magic:[[:space:]]+7f 45 4c 46' <<<"$read_all" ||
    refuse "is not an ELF file"
if grep -qiE '(^|[[:space:]])(readelf: )?(Error|Warning):' <<<"$read_all"; then
    refuse "is damaged or cut short: $(grep -iE '(Error|Warning):' <<<"$read_all" | head -1)"
fi
type_line=$(sed -nE 's/^[[:space:]]*Type:[[:space:]]+//p' <<<"$read_all")
case $type_line in
    EXEC*) ;;
    "DYN (Position-Independent Executable file)"*) ;;
    *) refuse "is no program (ELF type: ${type_line:-none}): an object file or a shared object" ;;
esac
machine_line=$(sed -nE 's/^[[:space:]]*Machine:[[:space:]]+//p' <<<"$read_all")
case $(uname -m) in
    x86_64) want="Advanced Micro Devices X86-64" ;;
    aarch64 | arm64) want="AArch64" ;;
    *) refuse "cannot be judged for this machine ($(uname -m))" ;;
esac
[ "$machine_line" = "$want" ] ||
    refuse "is for another machine ($machine_line), not $want"
# Whole: the section headers and every segment end inside the file.
shoff=$(sed -nE 's/^[[:space:]]*Start of section headers:[[:space:]]+([0-9]+).*/\1/p' <<<"$read_all")
shsize=$(sed -nE 's/^[[:space:]]*Size of section headers:[[:space:]]+([0-9]+).*/\1/p' <<<"$read_all")
shnum=$(sed -nE 's/^[[:space:]]*Number of section headers:[[:space:]]+([0-9]+).*/\1/p' <<<"$read_all")
if [ "${shnum:-0}" -gt 0 ] && [ $((shoff + shsize * shnum)) -gt "$size" ]; then
    refuse "is cut short: its section headers end beyond the file ($size bytes)"
fi
while read -r _ off _ _ filesz _; do
    [ $((off + filesz)) -le "$size" ] ||
        refuse "is cut short: a segment ends beyond the file ($size bytes)"
done < <(grep -E '^[[:space:]]+[A-Z_]+[[:space:]]+0x' <<<"$read_all")
if grep -qE '^[[:space:]]*INTERP[[:space:]]' <<<"$read_all"; then
    refuse "names a dynamic interpreter (PT_INTERP)"
fi
needed=$(readelf -dW "$bin" 2>/dev/null | grep -E '\(NEEDED\)' || true)
if [ -n "$needed" ]; then
    echo "static-binary-check: $bin needs shared libraries:" >&2
    sed -E 's/^.*Shared library: */  /' <<<"$needed" >&2
    exit 1
fi
