#!/usr/bin/env python3
"""soak-watch.py: notices a soak that stopped, within hours.

The 7-day soak of 2026-12-10 lost its database to someone's clean-up
after two days and ended with "soak exit 1" in its results file, where
nobody looked for five days more. This runs on the coordinator's server
every hour (a systemd timer), reads the soak's state on the test machine
over ssh, and mails once when it changes for the worse or ends:

- failed: the status file says so (the run ended with a non-zero exit);
- dead: the status says running but the launcher's process is gone (a
  SIGKILL, the machine restarted);
- stalled: no round written for longer than --stall-hours (a round is an
  hour of changes and a settle; a hung settle or a stuck process);
- broken: a container of the run is missing (someone removed it; the run
  notices only at its next use of it);
- unreachable: the machine did not answer for --unreachable-hours;
- passed: the run ended with exit 0 (one mail, the good news).

A soak of several rounds (soak-run.sh's ROUNDS; 24 hours each since
2026-12-22) is mailed once for each round that passes, once when it
fails (with the first lines of the failure from the round's log) and
once when every round has passed; the marker names the round (round K
of N).

It writes the state it saw to --marker (one line, with the time) for the
coordinator to read, and keeps what it last mailed in --state so a soak
that stays failed is mailed once, not every hour. The mail goes the way
the server's backup alerts go: mail_sender.send_email from --mail-lib, with
the SMTP settings of --mail-env, to mail_settings.FAILURE_TO.

    soak-watch.py --host USER@TEST-MACHINE --dir sync-soak \\
        --state /var/lib/sync-soak-watch/state.json \\
        --marker MARKER-FILE \\
        --mail-lib MAIL-LIB --mail-env ENV-FILE
"""

import argparse
import datetime
import importlib
import json
import os
import shlex
import subprocess
import sys

# What the test machine is asked, in one ssh call. Each answer is one
# "key value" line, so a missing piece is plain rather than a parse error.
PROBE = r"""
cd {dir} 2>/dev/null || {{ echo "nodir"; exit 0; }}
echo "now $(date +%s)"
[ -f status ] && sed 's/^/status /' status
pid=$(sed -n 's/^pid=//p' status 2>/dev/null)
[ -n "$pid" ] && kill -0 "$pid" 2>/dev/null && echo "alive yes"
csv=$(ls -t work*/run/*/soak.csv 2>/dev/null | head -1)
# The file's time is that of its last round (or of its header, written at
# the start); the header is not a round.
[ -n "$csv" ] && echo "csv_mtime $(stat -c %Y "$csv")" && tail -1 "$csv" | grep -v '^time,' | sed 's/^/last_round /'
for c in $(sed -n 's/^containers=//p' status 2>/dev/null); do
  echo "container $c $(sudo -n docker inspect -f '{{{{.State.Status}}}}' "$c" 2>/dev/null || echo missing)"
done
tail -3 soak.log 2>/dev/null | sed 's/^/log /'
grep -m1 -A12 'FAILED' soak.log 2>/dev/null | cut -c1-300 | sed 's/^/failure /'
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


def rounds_of(st):
    """(round, rounds, passed rounds) from a status; a status written
    before rounds existed is one round."""
    rounds = int(st.get("rounds", "1"))
    passed = int(st.get("passed_rounds", "1" if st.get("state") == "passed" else "0"))
    return int(st.get("round", "1")), rounds, passed


def judge(seen, stall_hours):
    """(state, one line saying why) for what probe() saw."""
    if "nodir" in seen:
        return "failed", "the soak's folder is gone"
    st = seen["status"]
    state = st.get("state")
    k, n, _ = rounds_of(st)
    which = "round %d of %d" % (k, n)
    if state == "passed":
        return "passed", "the soak passed (%d of %d rounds): exit 0 at %s" % (n, n, st.get("finished", "?"))
    if state == "failed":
        return "failed", "%s ended with exit %s at %s" % (which, st.get("exit", "?"), st.get("finished", "?"))
    if state != "running":
        return "failed", "no status file (state %r)" % state
    if seen.get("alive") != "yes":
        return "failed", "the status says running, but its launcher (pid %s) is gone" % st.get("pid", "?")
    gone = [c for c, s in seen["containers"].items() if s == "missing"]
    if gone:
        return "failed", "a container of the run is missing: %s" % ", ".join(gone)
    now = int(seen["now"])
    started = int(datetime.datetime.fromisoformat(st.get("round_started", st["started"])).timestamp())
    last = max(int(seen.get("csv_mtime", started)), started)
    if now - last > stall_hours * 3600:
        return "failed", "no round for %.1f hours (last: %s)" % (
            (now - last) / 3600, seen.get("last_round", "none yet"))
    return "running", "%s running until %s; last hour %s" % (which, st.get("ends", "?"),
                                                              seen.get("last_round", "none yet"))


def send(args, level, head, lines):
    """One mail through the server's ops mail path (as the backup alerts)."""
    if args.mail_lib not in sys.path:
        sys.path.insert(0, args.mail_lib)
    mail_sender = importlib.import_module("mail_sender")
    mail_layout = importlib.import_module("mail_layout")
    common = importlib.import_module("mail_settings")
    with open(args.mail_env) as f:
        for line in f:
            k, sep, v = line.strip().partition("=")
            if sep and k.startswith("SMTP_"):
                os.environ[k] = v.strip().strip('"').strip("'")
    check = mail_layout.Check(level, head, lines=lines)
    mail = mail_layout.build([check], title="Sync soak on the bench machine", about=head, show_all=False,
                         note="hearth-sync tools/e2e/soak-run.sh; state in ~/sync-soak/status and soak.log there.")
    mail_sender.send_email(common.FAILURE_TO, mail)


def main():
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    p.add_argument("--host", required=True, help="ssh destination of the test machine")
    p.add_argument("--dir", required=True, help="the soak's folder there (soak-run.sh's DIR)")
    p.add_argument("--state", required=True, help="this watcher's own memory (JSON)")
    p.add_argument("--marker", required=True, help="one line with the state seen, for the coordinator")
    p.add_argument("--mail-lib", required=True, help="folder with mail_sender, mail_layout, mail_settings")
    p.add_argument("--mail-env", required=True, help="env file with the SMTP_ settings")
    p.add_argument("--stall-hours", type=float, default=3.0,
                   help="hours without a new round before the soak counts as stalled")
    p.add_argument("--unreachable-hours", type=float, default=6.0,
                   help="hours the machine may not answer before that is mailed")
    args = p.parse_args()

    try:
        with open(args.state) as f:
            mem = json.load(f)
    except (OSError, ValueError):
        mem = {}
    now = datetime.datetime.now().astimezone()
    seen = probe(args.host, args.dir)
    if seen is None:
        since = mem.get("unreachable_since") or now.isoformat()
        mem["unreachable_since"] = since
        hours = (now - datetime.datetime.fromisoformat(since)).total_seconds() / 3600
        state, why = ("unreachable", "the test machine has not answered for %.1f hours" % hours)
        if hours < args.unreachable_hours:
            state = mem.get("state", "unknown")
            why = "no answer for %.1f hours; %s when last seen" % (hours, state)
        lines = []
    else:
        mem.pop("unreachable_since", None)
        state, why = judge(seen, args.stall_hours)
        lines = ["started %s, ends %s" % (seen["status"].get("started", "?"), seen["status"].get("ends", "?")),
                 "server %s, client %s" % (seen["status"].get("server", "?"), seen["status"].get("client", "?")),
                 *("container %s: %s" % kv for kv in seen["containers"].items()),
                 *seen["log"]]
        if state == "failed" and seen["failure"]:
            lines += ["the first failure in the round's log:", *seen["failure"]]
    run = (seen or {}).get("status", {}).get("started", mem.get("run"))

    tmp = args.marker + ".tmp"
    with open(tmp, "w") as f:
        f.write("%s %s: %s\n" % (now.strftime("%Y-%m-%d %H:%M %Z"), state, why))
    os.replace(tmp, args.marker)

    # A mail when the state changes for the worse or the run ends, once
    # per run and state; a new run (another start time) starts afresh.
    if state in ("failed", "unreachable", "passed") and (mem.get("mailed"), mem.get("run")) != (state, run):
        level = "ok" if state == "passed" else "fail"
        send(args, level, why, lines)
        mem["mailed"] = state
    if state == "running":
        mem.pop("mailed", None)
    # A round that passed while the series goes on: one mail for each.
    if seen is not None and "nodir" not in seen:
        k, n, passed = rounds_of(seen["status"])
        if mem.get("run") != run:
            mem["passed_rounds"] = 0
        if state == "running" and passed > mem.get("passed_rounds", 0):
            send(args, "ok", "round %d of %d of the soak passed; round %d runs until %s" % (
                passed, n, k, seen["status"].get("ends", "?")), lines)
        mem["passed_rounds"] = passed
    mem["state"], mem["run"] = state, run
    os.makedirs(os.path.dirname(os.path.abspath(args.state)), exist_ok=True)
    with open(args.state + ".tmp", "w") as f:
        json.dump(mem, f)
    os.replace(args.state + ".tmp", args.state)
    print("%s: %s" % (state, why))


if __name__ == "__main__":
    main()
