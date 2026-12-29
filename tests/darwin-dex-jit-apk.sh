#!/bin/bash
# Compare the release runtime's DEX interpreter and JIT using an APK fixture.
set -eu
if [ "$#" -ne 4 ]; then echo "usage: $0 RELEASE_BIN IMAGE APK OUT" >&2; exit 2; fi
[ "$(uname -sm)" = 'Darwin x86_64' ]
bin=$(realpath "$1")
image=$(realpath "$2")
apk=$(realpath "$3")
out=$(mkdir -p "$4" && cd "$4" && pwd)
for mode in interpreter dex-jit; do
    data="$out/data-$mode"
    script="until MainActivity 20000; views; jit; shot $out/$mode.png"
    if [ "$mode" = interpreter ]; then
        env TINYDROID_DEX=0 TINYDROID_DEX_COUNT=1 TINYDROID_JIT=0 "$bin" --no-jit --sys "$image" --data "$data" "$apk" --script "$script" >"$out/$mode.log" 2>&1
        grep -F 'java: only interpreted' "$out/$mode.log"
    else
        env TINYDROID_DEX=all TINYDROID_DEX_COUNT=1 TINYDROID_JIT=1 "$bin" --sys "$image" --data "$data" "$apk" --script "$script" >"$out/$mode.log" 2>&1
        grep -Eq 'java: [1-9][0-9]* methods translated' "$out/$mode.log"
    fi
    grep -F 'Result: 42' "$out/$mode.log"
    python3 - "$out/$mode.png" <<'PY'
import pathlib, struct, sys, zlib
p = sys.argv[1]
png = pathlib.Path(p).read_bytes()
assert png.startswith(b'\x89PNG\r\n\x1a\n')
at, compressed = 8, bytearray()
while at < len(png):
    size, kind = struct.unpack_from('>I4s', png, at)
    content = png[at + 8:at + 8 + size]
    assert zlib.crc32(kind + content) == struct.unpack_from('>I', png, at + 8 + size)[0], p
    at += size + 12
    if kind == b'IHDR':
        w, h, depth, color, _, _, interlace = struct.unpack('>IIBBBBB', content)
        assert (w, h, depth, color, interlace) == (720, 1280, 8, 6, 0), p
    elif kind == b'IDAT': compressed.extend(content)
    elif kind == b'IEND': break
else:
    raise AssertionError('PNG has no end chunk')
raw = zlib.decompress(compressed)
stride = 1 + 4*w
assert len(raw) == stride*h
colors = set()
for row in range(0, len(raw), stride):
    assert raw[row] == 0
    colors.update(raw[i:i+3] for i in range(row+1, row+stride, 4) if raw[i+3])
assert len(colors) > 1, 'Screenshot is transparent or a single color'
print(f'{p}: {w}x{h}, {len(png)} bytes, {len(colors)} visible colors')
PY
done
echo "release APK DEX interpreter/JIT exception parity passed; logs: $out"
