#!/bin/bash
# Compare interpreter and DEX JIT on Java exception paths.
set -eu
if [ "$#" -ne 4 ]; then echo "usage: $0 FEATURED_BIN IMAGE D8 OUT" >&2; exit 2; fi
[ "$(uname -sm)" = 'Darwin x86_64' ]
bin=$(realpath "$1")
image=$(realpath "$2")
d8=$(realpath "$3")
out=$(mkdir -p "$4" && cd "$4" && pwd)
command -v javac >/dev/null
mkdir -p "$out/classes" "$out/dex"
javac --release 8 -d "$out/classes" tests/darwin-dex-throw/src/Main.java >"$out/javac.log" 2>&1
"$d8" --min-api 30 --output "$out/dex" "$out/classes/Main.class" >"$out/d8.log" 2>&1
for mode in interpreter dex-jit; do
    data="$out/data-$mode"
    if [ "$mode" = interpreter ]; then
        env TINYDROID_DEX=0 TINYDROID_DEX_COUNT=1 "$bin" --sys "$image" --data "$data" \
            --raw 'LMain;' "$out/dex/classes.dex" >"$out/$mode.log" 2>&1
        grep -F 'java: only interpreted' "$out/$mode.log"
    else
        env TINYDROID_DEX=all TINYDROID_DEX_COUNT=1 "$bin" \
            --sys "$image" --data "$data" --raw 'LMain;' "$out/dex/classes.dex" >"$out/$mode.log" 2>&1
        grep -Eq 'java: [1-9][0-9]* methods translated' "$out/$mode.log"
    fi
    grep -F 'result Ok(42)' "$out/$mode.log"
done
echo "DEX interpreter/JIT exception parity passed; logs: $out"
