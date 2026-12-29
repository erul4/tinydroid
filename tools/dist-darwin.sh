#!/bin/bash
# dist-darwin.sh <x86_64 Darwin binary> <new .tar.gz> [window launcher]: runtime image is supplied separately.
set -euo pipefail
if [ "$#" -lt 2 ] || [ "$#" -gt 3 ]; then echo "usage: $0 BIN OUT.tar.gz [WINDOW]" >&2; exit 2; fi
bin=$1
out=$2
[ "$(uname -sm)" = 'Darwin x86_64' ]
case "$out" in *.tar.gz) ;; *) echo "Expected a .tar.gz output." >&2; exit 2;; esac
[ ! -e "$out" ] && [ ! -L "$out" ] || { echo "Output already exists: $out" >&2; exit 2; }
check_binary() {
    local file=$1 deps
    [ -x "$file" ] && [ "$(lipo -archs "$file")" = x86_64 ] || return 2
    otool -hv "$file" | grep -q EXECUTE || return 2
    deps=$(otool -L "$file") || return 2
    while IFS= read -r dep; do
        case "$dep" in /usr/lib/*|/System/Library/Frameworks/*) ;; *)
            echo "Non-system dependency: $dep" >&2; return 2;;
        esac
    done < <(printf '%s\n' "$deps" | awk 'NR > 1 {print $1}')
}
check_binary "$bin"
if [ "$#" -eq 3 ]; then check_binary "$3"; fi
root=$(cd "$(dirname "$0")/.." && pwd)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
name=tinydroid-macos-intel
mkdir "$stage/$name"
cp "$bin" "$stage/$name/tinydroid"
cp "$root/host/macos/smoke.sh" "$stage/$name/"
if [ "$#" -eq 3 ]; then cp "$3" "$stage/$name/tinydroid-window"; fi
cp "$root"/{LICENSE,NOTICE} "$stage/$name/"
cat >"$stage/$name/README.txt" <<'README'
TinyDroid for Intel macOS
========================
Extract this archive and keep LICENSE and NOTICE with the binary.
No Rust, SDK, Homebrew, or Xcode installation is needed to run it.
You need a compatible TinyDroid Android 11 runtime image separately.
Pass its directory with --sys. Guest JNI libraries must be arm64-v8a.

Build from source on an Intel Mac
--------------------------------
Install the Xcode Command Line Tools and Rust, then run from the repository:

  xcode-select --install
  rustup target add x86_64-apple-darwin
  cargo build --locked --release -p tinydroid --no-default-features --target x86_64-apple-darwin

The binary is target/x86_64-apple-darwin/release/tinydroid. This archive is
already built and does not need the toolchain. To install it, extract the whole
archive into a directory where you can write. There is no .pkg installer.

From this directory, with a trusted Hello APK and a writable current directory:

  ./smoke.sh /path/to/image /path/to/hello.apk ./smoke-output

The script records the OS version, runtime and APK hashes, first frame and
screenshot. Use the same command on the destination Intel Mac and retain
its output. For the local browser display run tinydroid with --serve 8080 and
open http://127.0.0.1:8080/. Add --net to let guest apps use the host network.
Android WebViews need Chrome or Chromium on the Mac; set TINYDROID_BROWSER to its executable path if it is not found automatically.
If this archive includes the AppKit launcher:

  ./tinydroid-window ./tinydroid 8080 /path/to/hello.apk --sys /path/to/image --data ./window-data

Close the window to stop its TinyDroid process.
The archive is not Developer ID signed or notarized. Verify its provenance
before using it. The DEX and ARM64 translators are enabled by default; pass
--no-jit for interpreter-only execution.
Run only trusted APKs.
README
COPYFILE_DISABLE=1 tar -czf "$stage/package.tar.gz" -C "$stage" "$name"
tar -tzf "$stage/package.tar.gz"
( set -o noclobber; cat "$stage/package.tar.gz" > "$out" )
