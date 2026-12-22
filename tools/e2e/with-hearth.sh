#!/usr/bin/env bash
# tools/e2e/with-hearth.sh HEARTH_CHECKOUT WORK -- COMMAND...
# tools/e2e/with-hearth.sh --build HEARTH_CHECKOUT PROGRAM
#
# Runs COMMAND against a throwaway Hearth server: built from the committed
# HEAD of the Hearth checkout given, on its own Postgres and Valkey
# containers, with one account made for the run. Everything it made is
# removed when COMMAND ends: the two containers (by the ids they were
# made with, never by name: a name may be another run's), the server
# process and its folder. TERM, INT or HUP is handed on to COMMAND, which
# is waited for, and then the same is removed.
#
# The second form only builds the server program, to PROGRAM, and notes
# the commit it was built from in PROGRAM.commit. With
# HEARTH_E2E_PREBUILT=PROGRAM a run uses that program instead of building
# one (several runs in a row then build once). A program built from
# another commit than the checkout's HEAD is refused.
#
# HEARTH_E2E_NAME=NAME (for a run that lasts days, the soak): the two
# containers are NAME-pg and NAME-kv instead of hs-e2e-pg-PID and
# hs-e2e-kv-PID, labelled hearth.keep=NAME. They also carry the label
# hearth-ci.slot=NAME: the bench runner's clean-up after a test-bed job removes
# every unlabelled container made since that job began, and a long run
# started during such a job must not go with it. Unset, nothing changes.
#
# COMMAND sees:
#   HEARTH_E2E_URL            the server's address (http://localhost:PORT)
#   HEARTH_E2E_USER           the account's username
#   HEARTH_E2E_PASSWORD_FILE  a file holding its password
#   HEARTH_E2E_SERVER         the server program (for `hearth user ...`)
#   HEARTH_E2E_FILES          the server's file store (plain files on disk)
#
# WORK must be on a disk, not a memory file system: the server keeps the
# uploaded files there.
set -euo pipefail
export GOTOOLCHAIN=auto

# Builds the server from the checkout's committed state into $2/hearth;
# the sources are left in $2/src.
build_server() {
  local checkout=$1 into=$2
  mkdir -p "$into/src"
  # The committed state, not whatever is being edited in the checkout.
  git -C "$checkout" archive HEAD | tar -x -C "$into/src"
  # The server will not start without its web app, which is built, not
  # committed: the checkout's own build is taken (any build will do here).
  [ -f "$checkout/internal/web/dist/index.html" ] || {
    echo "the web app is not built in $checkout (npm run build in web/)" >&2; exit 1; }
  cp -a "$checkout/internal/web/dist/." "$into/src/internal/web/dist/"
  local build=(go build -o "$into/hearth" ./cmd/hearth)
  if [ -x /usr/local/bin/loadwait ] && [ "${NO_LOADWAIT:-}" != 1 ]; then
    build=(/usr/local/bin/loadwait "${build[@]}")
  fi
  (cd "$into/src" && "${build[@]}")
}

if [ "${1:-}" = --build ]; then
  [ "$#" -eq 3 ] || { sed -n '2,32p' "$0"; exit 2; }
  checkout=$(cd "$2" && pwd)
  # Absolute: the build runs inside the sources, and a relative PROGRAM
  # (`hearth`) would put the program there instead.
  scratch=$(mktemp -d "$(cd "$(dirname "$3")" && pwd)/hearth-build.XXXXXX")
  trap 'rm -rf "$scratch"' EXIT
  build_server "$checkout" "$scratch"
  mv "$scratch/hearth" "$3"
  git -C "$checkout" rev-parse HEAD > "$3.commit"
  exit 0
fi

[ "$#" -ge 4 ] && [ "$3" = -- ] || { sed -n '2,32p' "$0"; exit 2; }
checkout=$(cd "$1" && pwd)
mkdir -p "$2"
work=$(cd "$2" && pwd)/hearth.$$
shift 3

if [ -n "${HEARTH_E2E_NAME:-}" ]; then
  pg=$HEARTH_E2E_NAME-pg kv=$HEARTH_E2E_NAME-kv
  labels=(--label "hearth.keep=$HEARTH_E2E_NAME" --label "hearth-ci.slot=$HEARTH_E2E_NAME")
else
  pg=hs-e2e-pg-$$ kv=hs-e2e-kv-$$
  labels=()
fi
pid= child= made=()
cleanup() {
  trap '' TERM INT HUP
  # Whatever the server's own exit says: under `set -e` a failing line here
  # would end the clean-up, leave the containers and hide COMMAND's answer.
  if [ -n "$pid" ]; then
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
  fi
  [ "${#made[@]}" = 0 ] || docker rm -f "${made[@]}" >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT
stop() {
  # Before COMMAND runs there is nobody to tell: what was made goes.
  [ -n "$child" ] || exit 143
  kill -TERM "$child" 2>/dev/null || true
}
trap stop TERM INT HUP
# Makes a container under a name nothing has, notes its id for the end,
# and starts it: `docker_up NAME ARGS...`. A name in use fails the run and
# leaves the container that has it alone.
docker_up() {
  local id
  id=$(docker create --name "$@")
  made+=("$id")
  docker start "$id" >/dev/null
}

if [ -n "${HEARTH_E2E_PREBUILT:-}" ]; then
  built_from=$(cat "$HEARTH_E2E_PREBUILT.commit")
  [ "$built_from" = "$(git -C "$checkout" rev-parse HEAD)" ] || {
    echo "$HEARTH_E2E_PREBUILT was built from $built_from, not from the HEAD of $checkout" >&2; exit 1; }
  mkdir -p "$work/src/deploy/postgres"
  git -C "$checkout" show HEAD:deploy/postgres/postgresql.conf > "$work/src/deploy/postgres/postgresql.conf"
  cp "$HEARTH_E2E_PREBUILT" "$work/hearth"
else
  build_server "$checkout" "$work"
fi

pass=$(head -c 18 /dev/urandom | base64 | tr -d '/+=')
docker_up "$pg" "${labels[@]}" -e POSTGRES_PASSWORD="$pass" -e POSTGRES_DB=hearth -p 127.0.0.1::5432 \
  --tmpfs /var/lib/postgresql --shm-size 256m \
  -v "$work/src/deploy/postgres/postgresql.conf:/etc/postgresql/postgresql.conf:ro" \
  postgres:18.6-alpine postgres -c config_file=/etc/postgresql/postgresql.conf \
  -c shared_buffers=128MB
docker_up "$kv" "${labels[@]}" -p 127.0.0.1::6379 valkey/valkey:9.1.2-alpine
pgport=$(docker port "$pg" 5432/tcp | head -1 | sed 's/.*://')
kvport=$(docker port "$kv" 6379/tcp | head -1 | sed 's/.*://')
until docker exec "$pg" pg_isready -q -U postgres -d hearth 2>/dev/null; do sleep 0.5; done
# The image restarts Postgres once while it sets itself up.
sleep 2
until docker exec "$pg" pg_isready -q -U postgres -d hearth 2>/dev/null; do sleep 0.5; done

port=$(python3 -I -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n' > "$work/master.key"
export PUBLIC_URL="http://localhost:$port" LISTEN="127.0.0.1:$port"
export DATABASE_URL="postgres://postgres:$pass@127.0.0.1:$pgport/hearth?sslmode=disable"
export VALKEY_URL="redis://127.0.0.1:$kvport/0"
export MASTER_KEY_FILE="$work/master.key" STORAGE=local STORAGE_DIR="$work/files"
export SYNC_LINEAGE_DIR="$work/lineage" LOG_LEVEL=warn
"$work/hearth" serve > "$work/server.log" 2>&1 &
pid=$!
until curl -fsS "http://localhost:$port/healthz" >/dev/null 2>&1; do
  kill -0 "$pid" 2>/dev/null || { cat "$work/server.log" >&2; exit 1; }
  sleep 0.2
done
# Hearth makes starter folders in every new account; the run's account
# must start empty (the script stops at an account that holds anything).
"$work/hearth" new-account-folders set --none >/dev/null
head -c 18 /dev/urandom | base64 | tr -d '/+=' > "$work/password"
"$work/hearth" user create --username synce2e --display-name "Sync end to end" < "$work/password" >/dev/null

export HEARTH_E2E_URL="http://localhost:$port" HEARTH_E2E_USER=synce2e
export HEARTH_E2E_PASSWORD_FILE="$work/password" HEARTH_E2E_SERVER="$work/hearth"
export HEARTH_E2E_FILES="$work/files"
status=0
# In the background and waited for, so that a signal is handed on at once
# (the shell runs a trap only between foreground commands). A signal ends
# a wait early: wait again until COMMAND is gone.
"$@" <&0 &
child=$!
wait "$child" || status=$?
while kill -0 "$child" 2>/dev/null; do
  status=0
  wait "$child" || status=$?
done
child=
if [ "$status" != 0 ]; then
  echo "--- the server's log (last lines) ---" >&2
  tail -40 "$work/server.log" >&2
fi
exit "$status"
