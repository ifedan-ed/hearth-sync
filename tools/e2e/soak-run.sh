#!/usr/bin/env bash
# tools/e2e/soak-run.sh DIR HOURS PEER_IMAGE
#
# The soak (docs/sync.md 7.10, the soak stage of sync_e2e.py) on a test
# machine, for HOURS, with device b in a container of PEER_IMAGE. DIR
# holds what the run uses, made beforehand:
#
#   DIR/hearth, DIR/hearth.commit        the server (with-hearth.sh --build)
#   DIR/hearth-src                       the Hearth checkout it was built from
#   DIR/hearth-sync, hearth-sync.commit  the client
#   DIR/e2e                              a copy of this folder
#
# Docker needs sudo on the bench machine, so a shim on PATH supplies it. The run's
# containers are named after DIR (sync-soak-pg, sync-soak-kv, sync-soak-b
# for ~/sync-soak) and labelled hearth.keep: they are not leftovers.
#
# DIR/status says where the run is, for soak-watch.py and for anyone
# looking: state (running, passed or failed), the launcher's pid, start,
# planned end, the commits, and at the end exit and finished. It is
# written before the run and again when it ends, whatever ends it but a
# SIGKILL or the machine going down (the watcher catches those: a dead
# pid, or no new round for too long). DIR/results.txt keeps its one line
# a run as before; DIR/soak.log is the script's log. The run's folder is kept
# (--keep) whatever the end, so its soak.csv is copied to DIR/soak.csv.
#
# Start it detached, so a closed ssh session does not end it:
#   setsid nohup tools/e2e/soak-run.sh ~/sync-soak 168 IMAGE </dev/null >/dev/null 2>&1 &
set -uo pipefail
[ "$#" -eq 3 ] || { sed -n '2,27p' "$0"; exit 2; }
dir=$(cd "$1" && pwd) hours=$2 image=$3
cd "$dir" || exit 1
for f in hearth hearth.commit hearth-sync hearth-sync.commit e2e/sync_e2e.py e2e/with-hearth.sh; do
  [ -e "$f" ] || { echo "soak-run: $dir/$f is missing" >&2; exit 1; }
done
ulimit -c 0
name=$(basename "$dir")
mkdir -p shim work
printf '#!/bin/sh\nexec sudo -n /usr/bin/docker "$@"\n' > shim/docker
chmod +x shim/docker
export PATH="$dir/shim:$PATH" HEARTH_E2E_PREBUILT=$dir/hearth HEARTH_E2E_NAME=$name

# One status file, replaced whole, so a reader never sees half of it.
started=$(date -Iseconds)
# HOURS may be a fraction (a short trial run); date's "+N hours" takes
# whole numbers only.
ends=$(date -Iseconds -d "@$(awk -v now="$(date +%s)" -v h="$hours" 'BEGIN { printf "%d", now + h * 3600 }')")
status() {
  { echo "state=$1"
    echo "pid=$$"
    echo "started=$started"
    echo "ends=$ends"
    echo "hours=$hours"
    echo "server=$(cat hearth.commit)"
    echo "client=$(cat hearth-sync.commit)"
    echo "containers=$name-pg $name-kv $name-b"
    shift; for kv in "$@"; do echo "$kv"; done
  } > status.tmp && mv status.tmp status
}
status running
echo "soak start $(date +%F_%H:%M) server $(cat hearth.commit) client $(cat hearth-sync.commit) ends $ends" >> results.txt

# The run in the background and a wait here, so a TERM to this launcher
# reaches the run (which cleans up as on an interrupt) and is still
# written down as the end.
"$dir/e2e/with-hearth.sh" "$dir/hearth-src" "$dir/work" -- bash -c '
  exec python3 -I "$0" --url "$HEARTH_E2E_URL" --user "$HEARTH_E2E_USER" \
    --password-file "$HEARTH_E2E_PASSWORD_FILE" "$@"' "$dir/e2e/sync_e2e.py" \
  --bin "$dir/hearth-sync" --work "$dir/work/run" \
  --stage soak --relay --peer-image "$image" --soak-hours "$hours" --keep > soak.log 2>&1 &
run=$!
trap 'kill -TERM "$run" 2>/dev/null' TERM INT HUP
code=0
wait "$run" || code=$?
# A trapped signal ends the first wait early; the run is still stopping.
while kill -0 "$run" 2>/dev/null; do wait "$run" || code=$?; done

state=failed; [ "$code" = 0 ] && state=passed
status "$state" "exit=$code" "finished=$(date -Iseconds)"
echo "soak exit $code $(date +%F_%H:%M)" >> results.txt
csv=$(ls -t work/run/*/soak.csv 2>/dev/null | head -1)
[ -n "$csv" ] && cp "$csv" soak.csv
exit "$code"
