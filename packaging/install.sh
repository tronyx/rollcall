#!/bin/sh
# Installs (or upgrades) Rollcall from this folder, without Docker, on Linux
# with systemd or on FreeBSD. Run it as root from the unpacked download:
#
#   sudo ./install.sh              install, or upgrade and restart
#   sudo ./install.sh --uninstall  remove Rollcall, keeping its data
#
# What goes where:
#
#                    Linux                          FreeBSD
#   server           /usr/local/bin/rollcall-server  (same)
#   command          /usr/local/bin/rollcall         (same)
#   web interface    /usr/local/share/rollcall       (same)
#   settings         /etc/rollcall/rollcall.env      /usr/local/etc/rollcall/rollcall.env
#   data             /var/lib/rollcall               /var/db/rollcall
#   service          systemd: rollcall.service       rc.d: /usr/local/etc/rc.d/rollcall
#
# The settings file is written once and never overwritten, so an upgrade
# keeps your settings. The data folder holds the SQLite database (when you
# use SQLite), photos, backups, and the catalog copies.
set -eu

HERE=$(cd "$(dirname "$0")" && pwd)
BIN=/usr/local/bin
SHARE=/usr/local/share/rollcall
USER_NAME=rollcall

die() {
	echo "install.sh: $*" >&2
	exit 1
}
say() { echo "==> $*"; }

[ "$(id -u)" = 0 ] || die "run this as root, for example with sudo"

OS=$(uname -s)
case "$OS" in
Linux)
	ETC=/etc/rollcall
	DATA=/var/lib/rollcall
	;;
FreeBSD)
	ETC=/usr/local/etc/rollcall
	DATA=/var/db/rollcall
	;;
*) die "$OS isn't supported by this script; see 'Other systems' in the installation guide" ;;
esac

has_systemd() { [ -d /run/systemd/system ]; }

stop_service() {
	case "$OS" in
	Linux) if has_systemd; then systemctl stop rollcall 2>/dev/null || true; fi ;;
	FreeBSD) service rollcall onestop >/dev/null 2>&1 || true ;;
	esac
}

if [ "${1:-}" = "--uninstall" ]; then
	say "Stopping Rollcall"
	stop_service
	case "$OS" in
	Linux)
		if has_systemd; then systemctl disable rollcall 2>/dev/null || true; fi
		rm -f /etc/systemd/system/rollcall.service
		if has_systemd; then systemctl daemon-reload; fi
		;;
	FreeBSD)
		sysrc -x rollcall_enable 2>/dev/null || true
		rm -f /usr/local/etc/rc.d/rollcall
		;;
	esac
	rm -f "$BIN/rollcall-server" "$BIN/rollcall"
	rm -rf "$SHARE"
	say "Removed Rollcall. Your settings ($ETC), data ($DATA) and the $USER_NAME user are still there; delete them by hand if you don't need them."
	exit 0
fi

[ -x "$HERE/rollcall-server" ] || die "rollcall-server isn't next to this script; run it from the unpacked download"
[ -f "$HERE/static/index.html" ] || die "the web interface (static/) isn't next to this script"

# The binary has to run here: a wrong download (say, arm64 on x86_64) fails now.
"$HERE/rollcall-server" --version >/dev/null 2>&1 || die "rollcall-server doesn't run on this machine; is it the download for $(uname -m)?"

# ---- The rollcall user ----
if ! id "$USER_NAME" >/dev/null 2>&1; then
	say "Creating the $USER_NAME user"
	case "$OS" in
	Linux)
		NOLOGIN=$(command -v nologin || echo /bin/false)
		useradd --system --user-group --home-dir "$DATA" --no-create-home \
			--shell "$NOLOGIN" --comment "Rollcall" "$USER_NAME"
		;;
	FreeBSD)
		pw groupadd "$USER_NAME" 2>/dev/null || true
		pw useradd "$USER_NAME" -g "$USER_NAME" -d "$DATA" -s /usr/sbin/nologin \
			-c "Rollcall"
		;;
	esac
fi

# ---- Files ----
stop_service
say "Installing Rollcall in $BIN and $SHARE"
install -d -m 755 "$BIN" "$SHARE"
install -m 755 "$HERE/rollcall-server" "$BIN/rollcall-server"
sed -e "s|@ETC@|$ETC|g" -e "s|@DATA@|$DATA|g" "$HERE/packaging/rollcall-cli.sh" >"$BIN/rollcall.new"
chmod 755 "$BIN/rollcall.new"
mv -f "$BIN/rollcall.new" "$BIN/rollcall"
# Replace the web interface as a whole, so old files don't linger.
rm -rf "$SHARE/static.new"
cp -R "$HERE/static" "$SHARE/static.new"
rm -rf "$SHARE/static"
mv "$SHARE/static.new" "$SHARE/static"
chmod -R u=rwX,go=rX "$SHARE"
for doc in LICENSE.md README.md; do
	if [ -f "$HERE/$doc" ]; then install -m 644 "$HERE/$doc" "$SHARE/$doc"; fi
done

install -d -m 750 -o "$USER_NAME" -g "$USER_NAME" "$DATA" "$DATA/uploads" "$DATA/backups"

install -d -m 755 "$ETC"
if [ -e "$ETC/rollcall.env" ]; then
	say "Keeping your settings in $ETC/rollcall.env"
else
	say "Writing the settings to $ETC/rollcall.env"
	sed -e "s|@DATA@|$DATA|g" -e "s|@SHARE@|$SHARE|g" "$HERE/packaging/rollcall.env" >"$ETC/rollcall.env"
	# It can hold database passwords: readable by root and Rollcall only.
	chown "root:$USER_NAME" "$ETC/rollcall.env"
	chmod 640 "$ETC/rollcall.env"
fi

# ---- The service ----
case "$OS" in
Linux)
	install -d -m 755 /etc/systemd/system
	install -m 644 "$HERE/packaging/rollcall.service" /etc/systemd/system/rollcall.service
	# SELinux (RHEL, Oracle Linux, Rocky, Alma, Fedora): give the new files
	# their usual labels.
	if command -v restorecon >/dev/null 2>&1; then
		restorecon -R "$BIN/rollcall-server" "$BIN/rollcall" "$SHARE" "$ETC" "$DATA" \
			/etc/systemd/system/rollcall.service 2>/dev/null || true
	fi
	if has_systemd; then
		systemctl daemon-reload
		systemctl enable rollcall >/dev/null 2>&1
		say "Starting Rollcall"
		systemctl restart rollcall
		STATUS="systemctl status rollcall, and journalctl -u rollcall for its log"
	else
		STATUS="no systemd is running here, so start it yourself: rollcall-server, as the $USER_NAME user, with the settings in $ETC/rollcall.env"
	fi
	;;
FreeBSD)
	install -m 755 "$HERE/packaging/rollcall.rc" /usr/local/etc/rc.d/rollcall
	sysrc rollcall_enable=YES >/dev/null
	say "Starting Rollcall"
	service rollcall restart >/dev/null 2>&1 || service rollcall start
	STATUS="service rollcall status, and /var/log/rollcall.log for its log"
	;;
esac

PORT=$(sed -n 's/^BIND_ADDR=.*:\([0-9][0-9]*\)"*$/\1/p' "$ETC/rollcall.env" | tail -n 1)
say "Done. Open http://$(hostname):${PORT:-8080} and create the first account, which is the admin."
say "Settings: $ETC/rollcall.env. Status: $STATUS."
