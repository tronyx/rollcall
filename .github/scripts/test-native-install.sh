#!/bin/bash
# Tests the native install in a Linux distribution's container (see the
# native job in tests.yml): install, start Rollcall the way the systemd unit
# does (containers have no systemd), check it answers and the rollcall
# command works, upgrade over it, and uninstall.
#
#   docker run --rm -v DIST:/dist:ro -v THIS:/t.sh:ro IMAGE bash /t.sh NAME
#
# NAME is the download's name, such as rollcall-linux-x86_64. Uses bash's
# /dev/tcp, since the images don't all have curl.
set -euo pipefail
NAME=$1
cd /tmp && tar -xzf "/dist/$NAME.tar.gz" && cd "$NAME"
./install.sh
test -x /usr/local/bin/rollcall-server
grep -q '^DATABASE_URL=sqlite:///var/lib/rollcall/rollcall.db' /etc/rollcall/rollcall.env
stat -c '%U:%G %a' /etc/rollcall/rollcall.env /var/lib/rollcall
rollcall --version
# No systemd in a container: start it the way the unit does.
(
	cd /var/lib/rollcall
	set -a
	# shellcheck disable=SC1091
	. /etc/rollcall/rollcall.env
	set +a
	exec setpriv --reuid=rollcall --regid=rollcall --init-groups /usr/local/bin/rollcall-server
) >/tmp/server.log 2>&1 &
out=
for _ in $(seq 1 30); do
	if out=$(exec 3<>/dev/tcp/127.0.0.1/8080 && printf 'GET /api/health HTTP/1.0\r\n\r\n' >&3 && cat <&3) 2>/dev/null; then break; fi
	sleep 1
done
echo "$out" | tail -1
echo "$out" | grep -q '"status":"ok"' || { cat /tmp/server.log; exit 1; }
rollcall backup
compgen -G '/var/lib/rollcall/backups/rollcall-backup-*.zip' >/dev/null
echo "# my change" >> /etc/rollcall/rollcall.env
./install.sh | grep Keeping
grep -q '# my change' /etc/rollcall/rollcall.env
./install.sh --uninstall
test ! -e /usr/local/bin/rollcall-server
test -e /var/lib/rollcall/rollcall.db
echo PASSED
