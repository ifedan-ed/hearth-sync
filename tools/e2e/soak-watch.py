#!/usr/bin/env python3
"""soak-watch.py: notices a soak that stopped, within hours.

The 7-day soak of 2026-12-10 lost its database to someone's clean-up
after two days and ended with "soak exit 1" in its results file, where
nobody looked for five days more. This runs every hour on a machine that
is always on (a systemd timer: soak-watch.service and .timer here are the
example), reads the soak's state on the test machine over ssh, and mails
once when it changes for the worse or ends:

- failed: the status file says so (a round ended with a non-zero exit),
  with the first lines of the failure from the round's log;
- dead: the status says running but the launcher's process is gone (a
  SIGKILL, the machine restarted);
- stalled: no comparison written for longer than --stall-hours (one comes
  after each hour of changes and a settle; a hung settle, a stuck process);
- broken: a container of the run is missing (someone removed it; the run
  notices only at its next use of it);
- unreachable: the machine did not answer for --unreachable-hours;
- passed: each round that passes, and the whole series.

What the status file does not say itself (dead, stalled, broken) is looked
at a second time after --recheck-seconds before it is believed: a round
makes its containers after it begins and removes them before its end is
written down. Containers are not asked for in a round's first
--start-minutes.

The mail is sent by --mail-command: a program called with the level (`ok`
or `fail`) and the subject as its arguments and the text on its standard
input; it answers 0 only when the mail was handed over. Which server and
which address is its business, not this script's. A mail that could not
be sent is not forgotten: the marker says so, this ends with 1 (the
service's OnFailure= then has its turn), and the next look sends it again.

After the mail, never before, the state seen is written to --marker (one
line, with the time), and what was mailed is kept in --state, so a soak
that stays failed is mailed once, not every hour.

    soak-watch.py --host USER@TEST-MACHINE --dir SOAK-FOLDER \\
        --state STATE-FILE --marker MARKER-FILE --mail-command SEND-PROGRAM
"""

import argparse
import datetime
import json
import os
import shlex
import subprocess
import sys
import time

# What the test machine is asked, in one ssh call. Each answer is one
# "key value" line, so a missing piece is plain rather than a parse error.
PROBE = r"""
cd {dir} 2>/dev/null || {{ echo "nodir"; exit 0; }}
echo "now $(date +%s)"
said=$(cat status 2>/dev/null)
of() {{ printf '%s\n' "$said" | sed -n "s/^$1=//p"; }}
[ -n "$said" ] && printf '%s\n' "$said" | sed 's/^/status /'
pid=$(of pid)
[ -n "$pid" ] && kill -0 "$pid" 2>/dev/null && echo "alive yes"
csv=$(ls -t "$(of work)"/run/*/soak.csv 2>/dev/null | head -1)
# The file's time is that of its last comparison (or of its header, written
# at the start); the header is not one.
[ -n "$csv" ] && echo "csv_mtime $(stat -c %Y "$csv")" && tail -1 "$csv" | grep -v '^time,' | sed 's/^/last_look /'
for c in $(of containers); do
  echo "container $c $(sudo -n docker inspect -f '{{{{.State.Status}}}}' "$c" 2>/dev/null || echo missing)"
done
tail -3 soak.log 2>/dev/null | sed 's/^/log /'
grep -m1 -A12 'FAILED' soak.log 2>/dev/null | cut -c1-300 | sed 's/^/failure /'
true
"""


def probe(host, folder):
    """The soak's state on the machine as a dict, or None if ssh failed."""
    cmd = PROBE.format(dir=shlex.quote(folder))
    try:
        r = subprocess.run(["ssh", "-n", "-o", "BatchMode=yes", "-o", "ConnectTimeout=20", host,
                            "bash -c " + shlex.quote(cmd)],
                           capture_output=True, text=True, timeout=120)
    except subprocess.TimeoutExpired:
        return None
    if r.returncode != 0:
        return None
    seen = {"status": {}, "containers": {}, "log": [], "failure": []}
    for line in r.stdout.splitlines():
        key, _, rest = line.partition(" ")
        if key == "status":
            k, _, v = rest.partition("=")
            seen["status"][k] = v
        elif key == "container":
            name, _, state = rest.partition(" ")
            seen["containers"][name] = state
        elif key in ("log", "failure"):
            seen[key].append(rest)
        else:
            seen[key] = rest
    return seen


def moment(text):
    return datetime.datetime.fromisoformat(text).timestamp()


def judge(seen, stall_hours, start_minutes):
    """(state, one line saying why, whether the soak said so itself) for
    what probe() saw. What it did not say itself may be a round caught at
    its start or its end, and is looked at again."""
    if "nodir" in seen:
        return "failed", "the soak's folder is gone", False
    st = seen["status"]
    state = st.get("state")
    if state not in ("running", "passed", "failed"):
        return "failed", "no status file (state %r)" % state, False
    which = "round %s of %s (seed %s)" % (st["round"], st["rounds"], st["seed"])
    if state == "passed":
        return "passed", "the soak passed (%s of %s rounds): exit 0 at %s" % (
            st["passed_rounds"], st["rounds"], st["finished"]), True
    if state == "failed":
        return "failed", "%s ended with exit %s at %s" % (which, st["exit"], st["finished"]), True
    if seen.get("alive") != "yes":
        return "failed", "the status says running, but its launcher (pid %s) is gone" % st["pid"], False
    now = int(seen["now"])
    began = moment(st["round_started"])
    gone = [c for c, s in seen["containers"].items() if s == "missing"]
    if gone and now - began > start_minutes * 60:
        return "failed", "a container of the run is missing: %s" % ", ".join(gone), False
    last = max(int(seen.get("csv_mtime", 0)), began)
    if now - last > stall_hours * 3600:
        return "failed", "no comparison for %.1f hours (last: %s)" % (
            (now - last) / 3600, seen.get("last_look", "none yet")), False
    return "running", "%s running until %s; last comparison %s" % (
        which, st["ends"], seen.get("last_look", "none yet")), True


def look(args):
    """What probe() and judge() say, a second time where the first is not
    to be believed alone: (seen, state, why); seen None: no answer."""
    for again in (True, False):
        seen = probe(args.host, args.dir)
        if seen is None:
            return None, None, None
        state, why, said = judge(seen, args.stall_hours, args.start_minutes)
        if said or not again:
            return seen, state, why
        time.sleep(args.recheck_seconds)


def send(command, level, subject, lines):
    """One mail; raises when it was not handed over."""
    subprocess.run([*shlex.split(command), level, subject], input="\n".join(lines) + "\n",
                   text=True, check=True, timeout=300)


def write_whole(path, text):
    os.makedirs(os.path.dirname(os.path.abspath(path)), exist_ok=True)
    with open(path + ".tmp", "w") as f:
        f.write(text)
    os.replace(path + ".tmp", path)


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    p.add_argument("--host", required=True, help="ssh destination of the test machine")
    p.add_argument("--dir", required=True, help="the soak's folder there (soak-run.sh's DIR)")
    p.add_argument("--state", required=True, help="this watcher's own memory (JSON)")
    p.add_argument("--marker", required=True, help="one line with the state seen, for whoever looks")
    p.add_argument("--mail-command", required=True,
                   help="the program that sends a mail: COMMAND LEVEL SUBJECT, the text on its input")
    p.add_argument("--stall-hours", type=float, default=3.0,
                   help="hours without a new comparison before the soak counts as stalled")
    p.add_argument("--unreachable-hours", type=float, default=6.0,
                   help="hours the machine may not answer before that is mailed")
    p.add_argument("--start-minutes", type=float, default=30.0,
                   help="how long after a round's start a container may still be missing")
    p.add_argument("--recheck-seconds", type=float, default=300.0,
                   help="how long to wait before a second look at what the soak did not say itself")
    args = p.parse_args(argv)

    try:
        with open(args.state) as f:
            old = json.load(f)
    except (OSError, ValueError):
        old = {}
    mem = dict(old)
    seen, state, why = look(args)
    now = datetime.datetime.now().astimezone()
    lines = []
    if seen is None:
        old["unreachable_since"] = mem["unreachable_since"] = old.get("unreachable_since") or now.isoformat()
        hours = (now.timestamp() - moment(mem["unreachable_since"])) / 3600
        if hours < args.unreachable_hours:
            state = mem.get("state", "unknown")
            why = "no answer for %.1f hours; %s when last seen" % (hours, state)
        else:
            state, why = "unreachable", "the test machine has not answered for %.1f hours" % hours
    else:
        old.pop("unreachable_since", None)
        mem.pop("unreachable_since", None)
        st = seen["status"]
        lines = ["started %s, ends %s" % (st.get("started", "?"), st.get("ends", "?")),
                 "server %s, client %s" % (st.get("server", "?"), st.get("client", "?")),
                 "folder %s, seed %s" % (st.get("series", "?"), st.get("seed", "?")),
                 *("container %s: %s" % kv for kv in seen["containers"].items()),
                 *seen["log"]]
        if state == "failed" and seen["failure"]:
            lines += ["the first failure in the round's log:", *seen["failure"]]

    # One mail when the state changes for the worse or the series ends,
    # once for each series and state; and one for each round that passed
    # while the series goes on.
    mails = []
    run = seen["status"].get("started") if seen else mem.get("run")
    if run != mem.get("run"):
        mem.update(run=run, passed_rounds=0, mailed=None)
    if state in ("failed", "unreachable", "passed"):
        if mem.get("mailed") != state:
            mails.append(("ok" if state == "passed" else "fail", why))
            mem["mailed"] = state
    elif seen:
        mem["mailed"] = None
    if seen and "passed_rounds" in seen["status"]:
        passed = int(seen["status"]["passed_rounds"])
        if state == "running" and passed > mem.get("passed_rounds", 0):
            mails.append(("ok", "round %d of %s of the soak passed; %s" % (
                passed, seen["status"]["rounds"], why)))
        mem["passed_rounds"] = passed
    mem["state"] = state

    unsent = None
    try:
        for level, subject in mails:
            send(args.mail_command, level, subject, lines)
    except (OSError, subprocess.SubprocessError) as e:
        # Not mailed: what is remembered stays as it was, so the next look
        # finds the same news and sends it.
        unsent, mem = e, old
        why += " (MAIL NOT SENT: %s)" % str(e)[:200]
    write_whole(args.marker, "%s %s: %s\n" % (now.strftime("%Y-%m-%d %H:%M %Z"), state, why))
    write_whole(args.state, json.dumps(mem))
    print("%s: %s" % (state, why))
    return 1 if unsent else 0


if __name__ == "__main__":
    sys.exit(main())
