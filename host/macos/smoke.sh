#!/bin/bash
# Destination smoke test: uses only macOS system utilities.
set -euo pipefail
if [ "$#" -ne 3 ]; then echo "usage: $0 IMAGE HELLO.apk OUTPUT_DIR" >&2; exit 2; fi
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
[ "$(uname -sm)" = 'Darwin x86_64' ]
bin="$(cd "$(dirname "$0")" && pwd -P)/tinydroid"
image=$(cd "$1" && pwd -P)
apk="$(cd "$(dirname "$2")" && pwd -P)/$(basename "$2")"
mkdir -p "$3"
cd "$3"
run=$(mktemp -d ./hello.XXXXXX)
cd "$run"
printf 'Smoke output: %s\n' "$PWD"
sw_vers
"$bin" "$apk" --sys "$image" --data "$PWD/data" --no-adb --no-jit --log 2 \
    --script 'until MainActivity 20000; shot hello.png; jit' >hello.log 2>&1 || { rc=$?; cat hello.log; exit "$rc"; }
cat hello.log
grep -E 'Drawn\(".*MainActivity' hello.log
grep -F 'java: only interpreted' hello.log
grep -F 'jit: off' hello.log
if grep -E 'Crash\(' hello.log; then exit 1; fi
test "$(od -An -tx1 -N8 hello.png | tr -d ' \n')" = 89504e470d0a1a0a
test "$(wc -c <hello.png)" -gt 4096
shasum -a 256 "$bin" "$apk" hello.png
