#!/bin/bash
# tools/e2e/mac-run.sh SERVER_FOLDER WORK [sync_e2e.py's options...]
#
# The end-to-end run on a Mac, which has no containers for with-hearth.sh:
# a throwaway Hearth from a built server program, on a PostgreSQL 18 and a
# Valkey from Homebrew that run in WORK on ports of their own, with one
# account made for the run; then sync_e2e.py with two devices on this Mac.
# The three are stopped at the end, the volumes made taken out; WORK stays
# (a run's own folder inside it goes when it passed).
#
# SERVER_FOLDER holds hearth-arm64 and hearth-amd64 (built for macOS) and
# hearth.commit. The client is target/release/hearth-sync of this checkout.
# WORK must be new. Without options: every stage a Mac can run.
set -euo pipefail
[ "$#" -ge 2 ] || { sed -n '2,16p' "$0"; exit 2; }
ulimit -c 0
here=$(cd "$(dirname "$0")" && pwd)
server=$(cd "$1" && pwd)
mkdir "$2"
work=$(cd "$2" && pwd)
shift 2

arch=$(uname -m); [ "$arch" = x86_64 ] && arch=amd64
install -m 755 "$server/hearth-$arch" "$work/hearth"
echo "Hearth built from $(cat "$server/hearth.commit"); $(sw_vers -productVersion) $arch"

pgbin=$(brew --prefix postgresql@18)/bin
free_port() { python3 -I -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'; }
pgport=$(free_port) kvport=$(free_port) port=$(free_port)
secret() { head -c 18 /dev/urandom | base64 | tr -d '/+='; }

pids=()
cleanup() {
  trap '' TERM INT HUP
  [ "${#pids[@]}" = 0 ] || kill "${pids[@]}" 2>/dev/null || true
  "$pgbin/pg_ctl" -D "$work/pg" -m immediate stop >/dev/null 2>&1 || true
  for disk in small files; do
    [ ! -d "$work/$disk" ] || hdiutil detach -force "$work/$disk" >/dev/null 2>&1 || true
  done
}
trap cleanup EXIT
trap 'exit 143' TERM INT HUP

secret > "$work/pg.password"
"$pgbin/initdb" -D "$work/pg" -U postgres -A scram-sha-256 --pwfile="$work/pg.password" -E UTF8 --locale=C >/dev/null
"$pgbin/pg_ctl" -D "$work/pg" -w -l "$work/pg.log" \
  -o "-p $pgport -c listen_addresses=127.0.0.1 -c unix_socket_directories=" start >/dev/null
export PGPASSWORD; PGPASSWORD=$(cat "$work/pg.password")
"$pgbin/createdb" -h 127.0.0.1 -p "$pgport" -U postgres hearth
"$(brew --prefix valkey)/bin/valkey-server" --port "$kvport" --bind 127.0.0.1 --save '' --appendonly no \
  --dir "$work" > "$work/valkey.log" 2>&1 &
pids+=($!)

# disk NAME SIZE FILE-SYSTEM: a volume of its own at WORK/NAME.
disk() {
  hdiutil create -quiet -size "$2" -type SPARSE -fs "$3" -volname "$1" "$work/$1.sparseimage"
  mkdir "$work/$1"
  hdiutil attach -quiet -nobrowse -mountpoint "$work/$1" "$work/$1.sparseimage"
}
# Hearth runs on Linux, where two names that differ in case are two: on the
# Mac's own volume it would take a file renamed in its case for its own
# obstacle. Its files are kept on a volume that tells them apart.
disk files 20g "Case-sensitive APFS"

head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n' > "$work/master.key"
export PUBLIC_URL="http://localhost:$port" LISTEN="127.0.0.1:$port"
export DATABASE_URL="postgres://postgres:$PGPASSWORD@127.0.0.1:$pgport/hearth?sslmode=disable"
export VALKEY_URL="redis://127.0.0.1:$kvport/0"
export MASTER_KEY_FILE="$work/master.key" STORAGE=local STORAGE_DIR="$work/files"
export SYNC_LINEAGE_DIR="$work/lineage" LOG_LEVEL=warn
"$work/hearth" serve > "$work/server.log" 2>&1 &
pids+=($!)
until curl -fsS "$PUBLIC_URL/healthz" >/dev/null 2>&1; do
  kill -0 "${pids[1]}" 2>/dev/null || { cat "$work/server.log"; exit 1; }
  sleep 0.5
done
"$work/hearth" new-account-folders set --none >/dev/null
secret > "$work/password"
"$work/hearth" user create --username synce2e --display-name "Sync end to end" < "$work/password" >/dev/null

if [ "$#" = 0 ]; then
  # The engine keeps 1 GiB of a volume free: 2 GiB leave room for some.
  disk small 2g APFS
  set -- --relay --files 300 --large-mib 64 --kills 6 --cuts 6 --settle-timeout 600 \
    --small-volume "$work/small" --stage basic --stage conflict --stage large --stage kill \
    --stage network --stage link --stage diskfull --stage spelling --stage signout
fi
# What a Mac gives a program that does not ask for more, so that the
# client has no more here than at a person's.
ulimit -Sn 256
status=0
python3 -I "$here/sync_e2e.py" --url "$PUBLIC_URL" --user synce2e --password-file "$work/password" \
  --bin "$here/../../target/release/hearth-sync" --work "$work/work" "$@" || status=$?
if [ "$status" != 0 ]; then
  echo "--- the server's log (last lines) ---"
  tail -60 "$work/server.log"
fi
exit "$status"
