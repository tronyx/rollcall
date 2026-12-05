#!/bin/sh
# Packs a native (non-Docker) download: the server binary, the web interface,
# and the install script with its service files.
#
#   scripts/package-native.sh BINARY STATIC_DIR NAME [OUT_DIR]
#
# makes OUT_DIR/NAME.tar.gz (OUT_DIR defaults to dist), which unpacks to a
# NAME/ folder. STATIC_DIR is the frontend built with
# ROLLCALL_BUILD_BASE=/__rollcall_base__, so BASE_PATH works.
set -eu

[ $# -ge 3 ] || { echo "usage: $0 BINARY STATIC_DIR NAME [OUT_DIR]" >&2; exit 2; }
BINARY=$1
STATIC=$2
NAME=$3
OUT=${4:-dist}
ROOT=$(cd "$(dirname "$0")/.." && pwd)

[ -f "$STATIC/index.html" ] || { echo "$STATIC has no index.html; build the frontend first" >&2; exit 1; }
grep -rq /__rollcall_base__ "$STATIC" || {
	echo "$STATIC wasn't built with ROLLCALL_BUILD_BASE=/__rollcall_base__" >&2
	exit 1
}

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
DIR="$WORK/$NAME"
mkdir -p "$DIR/packaging"
cp "$BINARY" "$DIR/rollcall-server"
chmod 755 "$DIR/rollcall-server"
cp -R "$STATIC" "$DIR/static"
cp "$ROOT/packaging/install.sh" "$DIR/install.sh"
chmod 755 "$DIR/install.sh"
for f in rollcall.service rollcall.rc rollcall.env rollcall-cli.sh; do
	cp "$ROOT/packaging/$f" "$DIR/packaging/$f"
done
cp "$ROOT/LICENSE.md" "$DIR/LICENSE.md"
cat >"$DIR/README.md" <<'TXT'
# Rollcall

Self-hosted 3D printer filament inventory: https://github.com/tronyx/rollcall

To install or upgrade, run as root from this folder:

    sudo ./install.sh

It sets up a `rollcall` user, a service (systemd on Linux, rc.d on FreeBSD)
and a settings file, and starts Rollcall on port 8080 with SQLite. The
installation guide explains each step, other databases, and upgrades:
https://github.com/tronyx/rollcall/wiki/native-install
TXT

mkdir -p "$OUT"
OUT=$(cd "$OUT" && pwd)
# Owned by root in the archive, whoever packs it.
tar -C "$WORK" -czf "$OUT/$NAME.tar.gz" --owner=0 --group=0 "$NAME" 2>/dev/null ||
	tar -C "$WORK" -czf "$OUT/$NAME.tar.gz" --uid 0 --gid 0 "$NAME"
echo "$OUT/$NAME.tar.gz"
