#!/bin/bash
# Run a Hello fixture against a prepared Android 11 image.
set -eu
if [ "$#" -lt 4 ] || [ "$#" -gt 5 ]; then echo "usage: $0 BIN IMAGE HELLO.apk OUT [EXPECTED_VIEW_TEXT]" >&2; exit 2; fi
[ "$(uname -sm)" = 'Darwin x86_64' ]
bin=$(realpath "$1")
image=$(realpath "$2")
apk=$(realpath "$3")
mkdir -p "$4"
cd "$4"
run=$(mktemp -d ./hello.XXXXXX)
cd "$run"
echo "Smoke artifacts: $PWD"
script='until MainActivity 20000'
if [ -n "${5:-}" ]; then script="$script; views"; fi
script="$script; shot hello.png; jit; cold"
# Keep the interpreter gate explicit even though normal Darwin builds enable the ARM64 JIT.
if TINYDROID_JIT=1 TINYDROID_DEX=all "$bin" "$apk" --sys "$image" --data "$PWD/data" --log 2 \
    --no-jit --script "$script" > hello.log 2>&1; then
    cat hello.log
else
    rc=$?
    cat hello.log >&2
    exit "$rc"
fi
grep -Eq 'Drawn\(".*MainActivity' hello.log
if [ -n "${5:-}" ]; then grep -F ' W views: ' hello.log | grep -F -- "$5"; fi
grep -F 'java: only interpreted' hello.log
grep -F 'jit: off' hello.log
grep -F 'no packing of cold memory on Darwin' hello.log
if grep -Eq 'Crash\(' hello.log; then exit 1; fi
python3 - <<'PY'
import pathlib, struct, zlib

png = pathlib.Path('hello.png').read_bytes()
assert png.startswith(b'\x89PNG\r\n\x1a\n')
at, compressed = 8, bytearray()
while at < len(png):
    size, kind = struct.unpack_from('>I4s', png, at)
    content = png[at + 8:at + 8 + size]
    assert zlib.crc32(kind + content) == struct.unpack_from('>I', png, at + 8 + size)[0]
    at += size + 12
    if kind == b'IHDR':
        w, h, depth, color, _, _, interlace = struct.unpack('>IIBBBBB', content)
        assert w > 0 and h > 0 and (depth, color, interlace) == (8, 6, 0)
    elif kind == b'IDAT':
        compressed.extend(content)
    elif kind == b'IEND':
        break
else:
    raise AssertionError('PNG has no end chunk')
raw = zlib.decompress(compressed)
stride = 1 + 4*w
assert len(raw) == stride*h
colors = set()
# Tinydroid's screenshot encoder writes unfiltered RGBA rows.
for row in range(0, len(raw), stride):
    assert raw[row] == 0
    colors.update(raw[i:i+3] for i in range(row+1, row+stride, 4) if raw[i+3])
assert len(colors) > 1, 'Screenshot is transparent or a single color'
print(f'hello.png: {w}x{h}, {len(png)} bytes, {len(colors)} visible colors')
PY
