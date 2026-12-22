#!/usr/bin/env bash
# tools/e2e/soak-run.sh DIR HOURS PEER_IMAGE [ROUNDS]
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
# pid, or no new round for too long). DIR/results.txt keeps a line at
# each round's start and end; DIR/soak-rK.log is round K's script log and
# DIR/soak.log points to the last one; each round's soak.csv is copied to
# DIR/soak-rK.csv (DIR/soak.csv points to the last).
#
# ROUNDS (optional, default 1): the soak is run that many times in a row,
# each a fresh run of HOURS (a new Hearth, new devices, its own folder
# DIR/work-rK). Maintainer, 2026-12-22: 24 hours at a time, several times,
# rather than one week. A round that fails ends the series: its folder,
# its log (DIR/soak-rK.log) and its CSV stay for reading. A round that
# passes keeps its log and CSV and drops its folder (the disk is shared).
# status says which round runs (round=K, rounds=N, passed_rounds=P) and
# when that round ends; results.txt gets a line per round.
#
# Start it detached, so a closed ssh session does not end it:
#   setsid nohup tools/e2e/soak-run.sh ~/sync-soak 24 IMAGE 3 </dev/null >/dev/null 2>&1 &
set -uo pipefail
[ "$#" -eq 3 ] || [ "$#" -eq 4 ] || { sed -n '2,36p' "$0"; exit 2; }
dir=$(cd "$1" && pwd) hours=$2 image=$3 rounds=${4:-1}
[[ "$rounds" =~ ^[1-9][0-9]*$ ]] || { echo "soak-run: ROUNDS must be a whole number from 1" >&2; exit 2; }
cd "$dir" || exit 1
for f in hearth hearth.commit hearth-sync hearth-sync.commit e2e/sync_e2e.py e2e/with-hearth.sh; do
  [ -e "$f" ] || { echo "soak-run: $dir/$f is missing" >&2; exit 1; }
done
ulimit -c 0
name=$(basename "$dir")
mkdir -p shim
printf '#!/bin/sh\nexec sudo -n /usr/bin/docker "$@"\n' > shim/docker
chmod +x shim/docker
export PATH="$dir/shim:$PATH" HEARTH_E2E_PREBUILT=$dir/hearth HEARTH_E2E_NAME=$name

# One status file, replaced whole, so a reader never sees half of it.
started=$(date -Iseconds)
round=0 passed=0 round_started=$started ends=$started
# The end of a round that starts now. HOURS may be a fraction (a short
# trial run); date's "+N hours" takes whole numbers only.
round_end() {
  date -Iseconds -d "@$(awk -v now="$(date +%s)" -v h="$hours" 'BEGIN { printf "%d", now + h * 3600 }')"
}
status() {
  { echo "state=$1"
    echo "pid=$$"
    echo "started=$started"
    echo "round=$round"
    echo "rounds=$rounds"
    echo "passed_rounds=$passed"
    echo "round_started=$round_started"
    echo "ends=$ends"
    echo "hours=$hours"
    echo "server=$(cat hearth.commit)"
    echo "client=$(cat hearth-sync.commit)"
    echo "containers=$name-pg $name-kv $name-b"
    shift; for kv in "$@"; do echo "$kv"; done
  } > status.tmp && mv status.tmp status
}

# The round in the background and a wait here, so a TERM to this launcher
# reaches the run (which cleans up as on an interrupt) and is still
# written down as the end.
stopping=0
trap 'stopping=1; [ -n "${run:-}" ] && kill -TERM "$run" 2>/dev/null' TERM INT HUP
code=0
while [ "$round" -lt "$rounds" ] && [ "$code" = 0 ] && [ "$stopping" = 0 ]; do
  round=$((round + 1)) round_started=$(date -Iseconds) ends=$(round_end)
  work=$dir/work-r$round
  mkdir -p "$work"
  status running
  echo "soak round $round/$rounds start $(date +%F_%H:%M) server $(cat hearth.commit) client $(cat hearth-sync.commit) ends $ends" >> results.txt
  "$dir/e2e/with-hearth.sh" "$dir/hearth-src" "$work" -- bash -c '
    exec python3 -I "$0" --url "$HEARTH_E2E_URL" --user "$HEARTH_E2E_USER" \
      --password-file "$HEARTH_E2E_PASSWORD_FILE" "$@"' "$dir/e2e/sync_e2e.py" \
    --bin "$dir/hearth-sync" --work "$work/run" \
    --stage soak --relay --peer-image "$image" --soak-hours "$hours" --keep > "soak-r$round.log" 2>&1 &
  run=$!
  wait "$run" || code=$?
  # A trapped signal ends the first wait early; the run is still stopping.
  while kill -0 "$run" 2>/dev/null; do wait "$run" || code=$?; done
  run=
  ln -sfn "soak-r$round.log" soak.log
  csv=$(ls -t "$work"/run/*/soak.csv 2>/dev/null | head -1)
  [ -n "$csv" ] && cp "$csv" "soak-r$round.csv" && ln -sfn "soak-r$round.csv" soak.csv
  echo "soak round $round/$rounds exit $code $(date +%F_%H:%M)" >> results.txt
  if [ "$code" = 0 ] && [ "$stopping" = 0 ]; then
    passed=$round
    rm -rf -- "$work" 2>/dev/null
  fi
done
[ "$stopping" = 1 ] && [ "$code" = 0 ] && code=143

state=failed; [ "$code" = 0 ] && state=passed
status "$state" "exit=$code" "finished=$(date -Iseconds)"
exit "$code"
