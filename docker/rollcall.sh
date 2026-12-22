#!/bin/sh
# Starts Rollcall as PUID:PGID (default 10001:10001). Started as root, which
# is the image's default, it first gives that user the data and upload
# folders, then drops root and every capability for good. Started as another user (docker run
# --user), it runs Rollcall as that user and changes nothing.
#
# The image's HEALTHCHECK comes through here as well (`rollcall health`):
# Docker starts it as the container's user, root by default, and it has no
# need for root either. It runs every 30 seconds, so it skips the folders.
set -eu

if [ "$(id -u)" = 0 ]; then
	PUID="${PUID:-10001}"
	PGID="${PGID:-10001}"
	case "$PUID$PGID" in
	*[!0-9]*)
		echo "PUID and PGID must be numbers, like 1000" >&2
		exit 1
		;;
	esac
	if [ "$PUID" = 0 ] || [ "$PGID" = 0 ]; then
		echo "PUID and PGID can't be 0: Rollcall doesn't run as root" >&2
		exit 1
	fi
	if [ "${1:-}" != health ]; then
		for dir in "${UPLOAD_DIR:-/app/uploads}" /app/data; do
			mkdir -p "$dir"
			# Only files someone else owns, so restarts stay quick.
			find "$dir" \( ! -user "$PUID" -o ! -group "$PGID" \) -exec chown -h "$PUID:$PGID" {} +
		done
	fi
	# Dropping root leaves Rollcall no capabilities. On top of that: none it
	# could inherit, none a program it starts could gain (no_new_privs), and,
	# where the container allows it (CAP_SETPCAP, which `cap_drop: [ALL]`
	# takes), an empty bounding set, so no capability can come back.
	bounding=
	caps=$(sed -n 's/^CapEff:[[:space:]]*//p' /proc/self/status)
	if [ $((0x${caps:-0} & 0x100)) -ne 0 ]; then
		bounding=--bounding-set=-all
	fi
	# shellcheck disable=SC2086 # $bounding is one word or none
	exec setpriv --reuid="$PUID" --regid="$PGID" --clear-groups \
		--inh-caps=-all $bounding --no-new-privs \
		/usr/local/lib/rollcall/rollcall "$@"
fi

exec /usr/local/lib/rollcall/rollcall "$@"
