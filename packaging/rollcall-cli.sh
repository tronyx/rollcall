#!/bin/sh
# Runs a Rollcall command with the settings of this install, as the rollcall
# user, for example:
#
#   rollcall reset-password USERNAME
#   rollcall backup
#   rollcall restore FILE
#
# install.sh puts it at /usr/local/bin/rollcall. The service itself runs
# /usr/local/bin/rollcall-server directly.
set -eu

ENV_FILE=@ETC@/rollcall.env
SERVER=/usr/local/bin/rollcall-server
USER_NAME=rollcall

if [ $# -eq 0 ]; then
	echo "Usage: rollcall reset-password USERNAME | backup | restore FILE" >&2
	echo "The server runs as a service: see the installation guide." >&2
	exit 2
fi

if [ "$(id -u)" != 0 ] && [ "$(id -un)" != "$USER_NAME" ]; then
	echo "Run this as root (with sudo) or as the $USER_NAME user." >&2
	exit 1
fi

if [ ! -r "$ENV_FILE" ]; then
	echo "Can't read $ENV_FILE" >&2
	exit 1
fi
set -a
# shellcheck disable=SC1090
. "$ENV_FILE"
set +a
cd @DATA@

if [ "$(id -u)" = 0 ]; then
	if command -v setpriv >/dev/null 2>&1; then
		exec setpriv --reuid="$USER_NAME" --regid="$USER_NAME" --init-groups "$SERVER" "$@"
	fi
	# FreeBSD and others: su with a POSIX shell, whatever root's shell is.
	# shellcheck disable=SC2016 # expanded by the shell su starts
	exec env SHELL=/bin/sh su -m "$USER_NAME" -c 'exec "$0" "$@"' "$SERVER" "$@"
fi
exec "$SERVER" "$@"
