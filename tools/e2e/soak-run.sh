#!/usr/bin/env bash
# tools/e2e/soak-run.sh DIR HOURS PEER_IMAGE [ROUNDS]
#
# The soak (docs/sync.md 7.10, the soak stage of sync_e2e.py) on a test
# machine: ROUNDS (default 1) fresh runs of HOURS each in a row, with
# device b in a container of PEER_IMAGE. HOURS may be a fraction, for a
# short trial. DIR holds what the runs use, made beforehand:
#
#   DIR/hearth, DIR/hearth.commit        the server (with-hearth.sh --build)
#   DIR/hearth-src                       the Hearth checkout it was built from
#   DIR/hearth-sync, hearth-sync.commit  the client
#   DIR/e2e                              a copy of this folder
#
# Every start is a series, with a folder of its own, DIR/series-TIME:
# work-rK (round K's folder), soak-rK.log, soak-rK.csv, and at the end a
# copy of the status. Nothing of an earlier series is written over or
# removed. DIR/soak.log and DIR/soak.csv are links to the log of the round
# that runs and to the last finished round's CSV; DIR/results.txt gets a
# line at each round's start and end, for every series.
#
# A round is a new Hearth, new devices and a new random seed (SOAK_SEED,
# default taken from the time, plus the round's number). The seed is in
# the status and in results.txt: SOAK_SEED=<it> with one round makes the
# same choices again (what the clock decides, how far each act got, is
# not repeated). A round that fails ends the series and keeps its folder;
# one that passes keeps its log and CSV and drops its folder.
#
# One series at a time in DIR: a second start is refused (a lock, held by
# everything the series runs, so also while a killed launcher's run is
# still there). The runs' containers are named after DIR (sync-soak-pg,
# -kv, -b for ~/sync-soak) and labelled hearth.keep; each run removes only
# those it made itself, and one that finds a name taken stops.
#
# DIR/status says where the series is, for soak-watch.py and for anyone
# looking: state (running, passed or failed), the launcher's pid, the
# round, its seed, folder, start and planned end, the commits, and at the
# end exit and finished. It is written whole at every change, whatever
# ends the series but a SIGKILL or the machine going down (the watcher
# sees those: a dead pid, or no new comparison for too long).
#
# TERM, INT or HUP to the launcher ends the round as an interrupt does:
# the devices are stopped, the containers removed, the folder kept.
#
# Start it detached, so a closed ssh session does not end it:
#   setsid nohup DIR/e2e/soak-run.sh DIR 24 IMAGE 3 </dev/null >/dev/null 2>&1 &
set -uo pipefail
usage() { sed -n '2,/^set /{/^set /!p}' "$0"; exit 2; }
refuse() { echo "soak-run: $1" >&2; exit "${2:-1}"; }
[ "$#" -eq 3 ] || [ "$#" -eq 4 ] || usage
hours=$2 image=$3 rounds=${4:-1}
{ [[ "$hours" =~ ^[0-9]{1,4}(\.[0-9]+)?$ ]] && [[ "$hours" =~ [1-9] ]]; } ||
  refuse "HOURS must be a number above 0 (24, 0.5), not '$hours'" 2
[[ "$rounds" =~ ^[1-9][0-9]{0,2}$ ]] || refuse "ROUNDS must be a whole number from 1, not '$rounds'" 2
seed=${SOAK_SEED:-$(date +%s)}
[[ "$seed" =~ ^[1-9][0-9]{0,17}$ ]] || refuse "SOAK_SEED must be a whole number from 1, not '$seed'" 2
dir=$(cd "$1" 2>/dev/null && pwd) || refuse "$1 is not a folder"
cd "$dir" || exit 1
for f in hearth hearth.commit hearth-src hearth-sync hearth-sync.commit e2e/sync_e2e.py e2e/with-hearth.sh; do
  [ -e "$f" ] || refuse "$dir/$f is missing"
done
exec 9> .soak-lock
flock -n 9 || refuse "a series is running in $dir (its lock is held); see $dir/status"
# A launcher from before the lock existed holds none.
if [ "$(sed -n 's/^state=//p' status 2>/dev/null)" = running ]; then
  old=$(sed -n 's/^pid=//p' status)
  ! kill -0 "$old" 2>/dev/null || refuse "a series is running in $dir (pid $old); see $dir/status"
fi
ulimit -c 0
name=$(basename "$dir")
series=$dir/series-$(date +%Y%m%d-%H%M%S)
mkdir "$series" || refuse "$series exists already"
# What stood in DIR before series had folders of their own is kept.
[ ! -e status ] || cp -p status "$series/status-before"
for f in soak.log soak.csv; do
  if [ -e "$f" ] && [ ! -L "$f" ]; then mv "$f" "$series/$f-before"; fi
done
# Docker needs sudo on the test machine: a shim on PATH supplies it.
mkdir -p shim
printf '#!/bin/sh\nexec sudo -n /usr/bin/docker "$@"\n' > shim/docker
chmod +x shim/docker
export PATH="$dir/shim:$PATH" HEARTH_E2E_PREBUILT=$dir/hearth HEARTH_E2E_NAME=$name

started=$(date -Iseconds)
round=0 passed=0 round_started=$started ends=$started work=
round_end() {
  date -Iseconds -d "@$(awk -v now="$(date +%s)" -v h="$hours" 'BEGIN { printf "%d", now + h * 3600 }')"
}
# One file, replaced whole, so a reader never sees half of it.
status() {
  { echo "state=$1"
    echo "pid=$$"
    echo "started=$started"
    echo "series=$series"
    echo "round=$round"
    echo "rounds=$rounds"
    echo "passed_rounds=$passed"
    echo "round_started=$round_started"
    echo "ends=$ends"
    echo "hours=$hours"
    echo "seed=$seed"
    echo "work=$work"
    echo "server=$(cat hearth.commit)"
    echo "client=$(cat hearth-sync.commit)"
    echo "containers=$name-pg $name-kv $name-b"
    shift; for kv in "$@"; do echo "$kv"; done
  } > status.tmp && mv status.tmp status
}

# The round runs in the background and is waited for here, so a signal to
# this launcher is handed on at once and the end is still written down.
stopping=0 run=
stop() {
  stopping=1
  [ -z "$run" ] || kill -TERM "$run" 2>/dev/null
}
trap stop TERM INT HUP
code=0
while [ "$round" -lt "$rounds" ] && [ "$code" = 0 ] && [ "$stopping" = 0 ]; do
  [ "$round" = 0 ] || seed=$((seed + 1))
  round=$((round + 1)) round_started=$(date -Iseconds) ends=$(round_end)
  work=$series/work-r$round log=$series/soak-r$round.log
  mkdir "$work" && : > "$log" || { code=1; break; }
  # The link first: whoever looks during the round sees the round.
  ln -sfn "$log" soak.log
  status running
  echo "soak round $round/$rounds start $(date +%F_%H:%M) seed $seed server $(cat hearth.commit) client $(cat hearth-sync.commit) ends $ends in $series" >> results.txt
  "$dir/e2e/with-hearth.sh" "$dir/hearth-src" "$work" -- bash -c '
    exec python3 -I "$0" --url "$HEARTH_E2E_URL" --user "$HEARTH_E2E_USER" \
      --password-file "$HEARTH_E2E_PASSWORD_FILE" "$@"' "$dir/e2e/sync_e2e.py" \
    --bin "$dir/hearth-sync" --work "$work/run" --seed "$seed" \
    --stage soak --relay --peer-image "$image" --soak-hours "$hours" --keep >> "$log" 2>&1 &
  run=$!
  # A signal that came before the line above found no run to tell.
  [ "$stopping" = 0 ] || kill -TERM "$run" 2>/dev/null
  # A trapped signal ends a wait early, with the run still stopping: wait
  # again until it is gone. The last wait has the run's own answer.
  wait "$run"; code=$?
  while kill -0 "$run" 2>/dev/null; do wait "$run"; code=$?; done
  run=
  csv=$(ls -t "$work"/run/*/soak.csv 2>/dev/null | head -1)
  [ -z "$csv" ] || { cp "$csv" "$series/soak-r$round.csv" && ln -sfn "$series/soak-r$round.csv" soak.csv; }
  echo "soak round $round/$rounds exit $code $(date +%F_%H:%M) seed $seed" >> results.txt
  if [ "$code" = 0 ] && [ "$stopping" = 0 ]; then
    passed=$round
    rm -rf -- "$work"
  fi
done
[ "$stopping" = 1 ] && [ "$code" = 0 ] && code=143

state=failed; [ "$code" = 0 ] && state=passed
status "$state" "exit=$code" "finished=$(date -Iseconds)"
cp -p status "$series/status"
exit "$code"
