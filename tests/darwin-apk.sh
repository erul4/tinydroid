#!/bin/bash
# Use tests/apk.sh on macOS, where BSD realpath has no GNU -m option.
set -eu
if [ "$#" -ne 2 ]; then echo "usage: $0 PROJECT OUT.apk" >&2; exit 2; fi
[ "$(uname -sm)" = 'Darwin x86_64' ]
root=$(cd "$(dirname "$0")/.." && pwd)
shim=$(mktemp -d "${TMPDIR:-/tmp}/tinydroid-apk.XXXXXX")
trap 'rm -rf "$shim"' EXIT
cat >"$shim/realpath" <<'SH'
#!/bin/sh
[ "${1:-}" = -m ] && shift
exec /usr/bin/python3 -c 'import os,sys; print(os.path.abspath(sys.argv[1]))' "$1"
SH
chmod +x "$shim/realpath"
PATH="$shim:$PATH" "$root/tests/apk.sh" "$1" "$2"
