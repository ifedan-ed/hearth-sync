#!/usr/bin/env python3
"""Tests of the soak's tools (soak-run.sh, with-hearth.sh, soak-watch.py and
the soak's own acts in sync_e2e.py), with stand-ins for docker, ssh, the
server and the client: no container, no network, a few seconds.

    python3 tools/e2e/soak_tools_test.py
"""

import argparse
import glob
import importlib.util
import json
import os
import random
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))

# `sudo -n /usr/bin/docker ...` and `sudo -n docker ...`: containers are
# files in $FAKE_DOCKER, named by their names and holding their ids.
SUDO = r"""#!/bin/bash
shift 2
echo "$*" >> "$FAKE_DOCKER/calls"
cmd=$1; shift
case "$cmd" in
  create)
    name=$2
    [ ! -e "$FAKE_DOCKER/c/$name" ] || { echo "name $name in use" >&2; exit 1; }
    id=id-$name-$RANDOM$RANDOM; echo "$id" > "$FAKE_DOCKER/c/$name"; echo "$id" ;;
  rm)
    shift
    for id in "$@"; do grep -lx "$id" "$FAKE_DOCKER"/c/* 2>/dev/null | xargs -r rm; done ;;
  port) echo 127.0.0.1:1 ;;
  inspect) [ -e "$FAKE_DOCKER/c/${!#}" ] && echo running ;;
  *) : ;;
esac
"""

HEARTH = r"""#!/usr/bin/env python3
import http.server, os, sys
if sys.argv[1] != "serve":
    sys.exit(0)
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200); self.end_headers()
    def log_message(self, *a):
        pass
host, port = os.environ["LISTEN"].split(":")
http.server.HTTPServer((host, int(port)), H).serve_forever()
"""

# The soak itself: notes its arguments, writes the CSV, and then does what
# $DIR/act says: pass, fail, or run until it is told to stop.
E2E = r"""
import os, signal, sys, time
a = dict(zip(sys.argv[1::1], sys.argv[2::1]))
here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
run = os.path.join(a["--work"], "sync-e2e-1")
os.makedirs(run)
open(os.path.join(run, "soak.csv"), "w").write("time,round\nT,1\n")
open(os.path.join(here, "seeds"), "a").write(a["--seed"] + "\n")
def stop(*_):
    time.sleep(0.5)
    print("stopped as asked", flush=True)
    sys.exit(2)
signal.signal(signal.SIGTERM, stop)
act = open(os.path.join(here, "act")).read().strip()
print("started", flush=True)
if act == "fail":
    print("FAILED: not settled", flush=True)
    sys.exit(1)
while act == "run":
    time.sleep(0.05)
"""


def write(path, text, mode=0o644):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        f.write(text)
    os.chmod(path, mode)


def read(path):
    with open(path) as f:
        return f.read()


def wait_for(what, seconds=30):
    until = time.time() + seconds
    while not what():
        if time.time() > until:
            raise AssertionError("waited %d s in vain" % seconds)
        time.sleep(0.05)


class Launcher(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        self.dir = os.path.join(self.tmp, "a-soak")
        self.docker = os.path.join(self.tmp, "docker")
        os.makedirs(os.path.join(self.docker, "c"))
        write(os.path.join(self.tmp, "bin/sudo"), SUDO, 0o755)
        src = os.path.join(self.dir, "hearth-src")
        write(os.path.join(src, "deploy/postgres/postgresql.conf"), "\n")
        git = ["git", "-C", src, "-c", "user.name=t", "-c", "user.email=t@example.org"]
        for args in (["init", "-q"], ["add", "-A"], ["commit", "-qm", "x"]):
            subprocess.run(git + args, check=True)
        head = subprocess.run(git + ["rev-parse", "HEAD"], check=True, capture_output=True, text=True).stdout
        write(os.path.join(self.dir, "hearth"), HEARTH, 0o755)
        write(os.path.join(self.dir, "hearth.commit"), head)
        write(os.path.join(self.dir, "hearth-sync"), "", 0o755)
        write(os.path.join(self.dir, "hearth-sync.commit"), "client\n")
        write(os.path.join(self.dir, "e2e/sync_e2e.py"), E2E)
        for f in ("with-hearth.sh", "soak-run.sh"):
            shutil.copy(os.path.join(HERE, f), os.path.join(self.dir, "e2e", f))
        self.env = dict(os.environ, FAKE_DOCKER=self.docker, SOAK_SEED="700",
                        PATH=os.path.join(self.tmp, "bin") + ":" + os.environ["PATH"])

    def start(self, act, hours="24", rounds="1"):
        write(os.path.join(self.dir, "act"), act)
        p = subprocess.Popen(["bash", os.path.join(self.dir, "e2e/soak-run.sh"), self.dir, hours, "image", rounds],
                             env=self.env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        self.addCleanup(p.stdout.close)
        return p

    def finish(self, p):
        out = p.communicate(timeout=60)[0]
        return p.returncode, out

    def status(self):
        return dict(line.split("=", 1) for line in read(os.path.join(self.dir, "status")).splitlines())

    def containers(self):
        return sorted(os.listdir(os.path.join(self.docker, "c")))

    def log(self):
        try:
            return read(os.path.join(self.dir, "soak.log"))
        except OSError:
            return ""

    def test_every_round_has_a_seed_of_its_own_and_it_is_written_down(self):
        code, out = self.finish(self.start("pass", rounds="3"))
        self.assertEqual(code, 0, out + self.log())
        self.assertEqual(read(os.path.join(self.dir, "seeds")).split(), ["700", "701", "702"])
        results = read(os.path.join(self.dir, "results.txt"))
        for seed in ("700", "701", "702"):
            self.assertEqual(results.count("seed " + seed), 2, results)
        st = self.status()
        self.assertEqual((st["state"], st["passed_rounds"], st["seed"]), ("passed", "3", "702"))
        self.assertEqual(self.containers(), [])

    def test_a_new_series_leaves_the_earlier_ones_evidence_alone(self):
        write(os.path.join(self.dir, "soak.log"), "from before\n")
        self.assertEqual(self.finish(self.start("fail"))[0], 1)
        first = glob.glob(os.path.join(self.dir, "series-*"))[0]
        self.assertEqual(read(os.path.join(first, "soak.log-before")), "from before\n")
        kept = {p: read(p) for p in glob.glob(first + "/**", recursive=True) if os.path.isfile(p)}
        self.assertTrue(any(p.endswith("work-r1/run/sync-e2e-1/soak.csv") for p in kept), kept)
        time.sleep(1.1)
        self.assertEqual(self.finish(self.start("pass"))[0], 0)
        self.assertEqual({p: read(p) for p in kept}, kept)
        self.assertEqual(len(glob.glob(os.path.join(self.dir, "series-*"))), 2)

    def test_the_log_of_the_running_round_is_linked_and_a_second_start_is_refused(self):
        p = self.start("run")
        wait_for(lambda: "started" in self.log())
        self.assertEqual(self.status()["state"], "running")
        before = self.containers()
        code, out = self.finish(self.start("run"))
        self.assertEqual(code, 1)
        self.assertIn("running in", out)
        self.assertEqual(self.containers(), before)
        self.assertIsNone(p.poll())
        # A stop reaches the soak itself, which ends in its own way.
        p.send_signal(signal.SIGTERM)
        code, _ = self.finish(p)
        self.assertEqual(code, 2)
        self.assertIn("stopped as asked", self.log())
        self.assertEqual((self.status()["state"], self.status()["exit"]), ("failed", "2"))
        self.assertEqual(self.containers(), [])

    def test_a_launcher_from_before_the_lock_is_seen_by_its_pid(self):
        write(os.path.join(self.dir, "status"), "state=running\npid=%d\n" % os.getpid())
        code, out = self.finish(self.start("pass"))
        self.assertEqual(code, 1)
        self.assertIn("pid %d" % os.getpid(), out)

    def test_a_container_of_another_run_is_never_removed(self):
        write(os.path.join(self.docker, "c/a-soak-kv"), "somebody-elses\n")
        self.assertNotEqual(self.finish(self.start("pass"))[0], 0)
        self.assertEqual(self.containers(), ["a-soak-kv"])
        self.assertEqual(read(os.path.join(self.docker, "c/a-soak-kv")), "somebody-elses\n")

    def test_hours_and_rounds_are_checked(self):
        for hours in ("", "0", "0.0", "-1", "1h", "24 ", "1e3", ".5"):
            code, out = self.finish(self.start("pass", hours=hours))
            self.assertEqual((code, "HOURS" in out), (2, True), hours)
        for rounds in ("0", "x", "1.5"):
            self.assertEqual(self.finish(self.start("pass", rounds=rounds))[0], 2, rounds)
        self.assertEqual(glob.glob(os.path.join(self.dir, "series-*")), [])
        self.assertEqual(self.finish(self.start("pass", hours="0.5"))[0], 0)


class Watch(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        self.docker = os.path.join(self.tmp, "docker")
        os.makedirs(os.path.join(self.docker, "c"))
        self.dir = os.path.join(self.tmp, "soak")
        self.path = lambda *p: os.path.join(self.tmp, *p)
        write(self.path("bin/sudo"), SUDO, 0o755)
        # The command is ssh's last argument. $SSH_HOOK runs after each.
        write(self.path("bin/ssh"), '#!/bin/bash\n[ ! -e "$SSH_DOWN" ] || exit 255\n'
              'bash -c "${!#}"\n[ ! -e "$SSH_HOOK" ] || { bash "$SSH_HOOK"; rm -f "$SSH_HOOK"; }\n', 0o755)
        write(self.path("bin/mail-it"), '#!/bin/bash\n[ ! -e "$MAIL_DOWN" ] || exit 1\n'
              '{ echo "== $1 $2"; cat; } >> "$MAILS"\n', 0o755)
        self.env = dict(os.environ, FAKE_DOCKER=self.docker, SSH_DOWN=self.path("ssh-down"),
                        SSH_HOOK=self.path("hook"), MAIL_DOWN=self.path("mail-down"), MAILS=self.path("mails"),
                        PATH=self.path("bin") + ":" + os.environ["PATH"])

    def says(self, began=7200, containers=("s-pg", "s-b"), **kw):
        """The status file of a round begun `began` seconds ago."""
        at = time.strftime("%Y-%m-%dT%H:%M:%S+00:00", time.gmtime(time.time() - began))
        st = {"state": "running", "pid": os.getpid(), "started": "S1", "series": "X", "round": 1, "rounds": 3,
              "passed_rounds": 0, "round_started": at, "ends": "E", "seed": 7, "work": self.path("w"),
              "containers": "s-pg s-b", **kw}
        write(os.path.join(self.dir, "status"), "".join("%s=%s\n" % i for i in st.items()))
        for c in os.listdir(os.path.join(self.docker, "c")):
            os.remove(os.path.join(self.docker, "c", c))
        for c in containers:
            write(os.path.join(self.docker, "c", c), "id\n")

    def look(self, *more):
        r = subprocess.run([sys.executable, "-I", os.path.join(HERE, "soak-watch.py"), "--host", "h",
                            "--dir", self.dir, "--state", self.path("state.json"), "--marker", self.path("marker"),
                            "--mail-command", self.path("bin/mail-it"), "--recheck-seconds", "0.1", *more],
                           env=self.env, capture_output=True, text=True, timeout=60)
        self.assertNotIn("Traceback", r.stderr)
        return r.returncode

    def mails(self):
        try:
            return [m for m in read(self.path("mails")).splitlines() if m.startswith("== ")]
        except OSError:
            return []

    def test_a_running_soak_is_not_mailed_and_a_failed_one_once(self):
        self.says()
        self.assertEqual(self.look(), 0)
        self.assertEqual(self.mails(), [])
        write(os.path.join(self.dir, "soak.log"), "x\nFAILED: not settled\nmore\n")
        self.says(state="failed", exit=1, finished="F")
        self.look()
        self.look()
        self.assertEqual(self.mails(), ["== fail round 1 of 3 (seed 7) ended with exit 1 at F"])
        self.assertIn("FAILED: not settled\nmore", read(self.path("mails")))

    def test_a_container_missing_is_mailed_but_not_at_a_rounds_start_or_end(self):
        self.says(began=60, containers=())
        self.look()
        self.assertEqual(self.mails(), [])
        # The round ends between the two looks.
        self.says(containers=())
        ended = read(os.path.join(self.dir, "status")).replace("round=1", "round=2")
        now = time.strftime("%Y-%m-%dT%H:%M:%S+00:00", time.gmtime())
        ended = "".join(("round_started=%s\n" % now if x.startswith("round_started") else x)
                        for x in ended.splitlines(True))
        write(self.path("next"), ended)
        write(self.path("hook"), "cp '%s' '%s'\n" % (self.path("next"), os.path.join(self.dir, "status")))
        self.look()
        self.assertEqual(self.mails(), [])
        self.says(containers=("s-pg",))
        self.look()
        self.assertEqual(self.mails(), ["== fail a container of the run is missing: s-b"])

    def test_a_launcher_that_is_gone_and_a_stalled_round_are_mailed(self):
        p = subprocess.Popen(["true"])
        p.wait()
        self.says(pid=p.pid)
        self.look()
        self.assertIn("is gone", self.mails()[0])
        self.says(began=4 * 3600, started="S2")
        self.look()
        self.assertIn("no comparison for 4.0 hours", self.mails()[1])

    def test_a_mail_that_cannot_be_sent_fails_the_look_and_goes_with_the_next(self):
        self.says(state="failed", exit=1, finished="F")
        write(self.path("mail-down"), "")
        self.assertEqual(self.look(), 1)
        self.assertIn("MAIL NOT SENT", read(self.path("marker")))
        os.remove(self.path("mail-down"))
        self.assertEqual(self.look(), 0)
        self.assertEqual(len(self.mails()), 1)
        self.assertNotIn("NOT SENT", read(self.path("marker")))

    def test_each_round_that_passes_and_the_end_are_mailed_once(self):
        self.says(round=2, passed_rounds=1)
        self.look()
        self.look()
        self.says(state="passed", round=3, passed_rounds=3, exit=0, finished="F")
        self.look()
        self.look()
        self.assertEqual([m.split()[1] for m in self.mails()], ["ok", "ok"])
        self.assertIn("round 1 of 3 of the soak passed", self.mails()[0])
        self.assertIn("the soak passed (3 of 3 rounds)", self.mails()[1])

    def test_a_silent_machine_is_mailed_after_its_hours(self):
        self.says()
        self.look()
        write(self.path("ssh-down"), "")
        self.look()
        self.assertEqual(self.mails(), [])
        mem = json.loads(read(self.path("state.json")))
        self.assertIn("unreachable_since", mem)
        self.look("--unreachable-hours", "0")
        self.look("--unreachable-hours", "0")
        self.assertEqual(len(self.mails()), 1)


class Names(unittest.TestCase):
    def test_the_record_follows_every_act_that_uses_a_name_again(self):
        spec = importlib.util.spec_from_file_location("sync_e2e", os.path.join(HERE, "sync_e2e.py"))
        e2e = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(e2e)
        for seed in range(5):
            tmp = tempfile.mkdtemp()
            self.addCleanup(shutil.rmtree, tmp, ignore_errors=True)
            run = e2e.Run.__new__(e2e.Run)
            run.args = argparse.Namespace(seed=seed)
            run.rng, run.work, run.serial = random.Random(seed), tmp, 0
            run.written, run.expected = e2e.Written(), e2e.Expected()
            run.write_later, run.reused = [], {}
            run.acts, run.acts_lock = open(os.path.join(tmp, "acts.log"), "w"), threading.Lock()
            self.addCleanup(run.acts.close)
            run.size = lambda run=run: run.rng.randrange(0, 200)
            device = argparse.Namespace(name="a", root=os.path.join(tmp, "a"))
            os.mkdir(device.root)
            run.mkdir(device, "top")
            e2e.time.sleep = lambda _s: None
            try:
                links = 0
                for _ in range(150):
                    run.churn(device, "top", 4)
                    run.reuse_names(device, "top")
                    links += sum(os.path.islink(os.path.join(b, n))
                                 for b, d, f in os.walk(device.root) for n in d + f)
                run.remove_links(device, "top")
            finally:
                e2e.time.sleep = SLEEP
            self.assertEqual(e2e.snapshot(device.root), run.expected.tree(), "seed %d" % seed)
            self.assertEqual(set(run.reused), {"working-name", "next-version", "link", "file", "swap", "moved-out"})
            self.assertGreater(links, 0)
            self.assertEqual([n for b, d, f in os.walk(device.root) for n in d + f
                              if os.path.islink(os.path.join(b, n))], [])


class Reach(unittest.TestCase):
    """`out_of_reach`: the record holds at every end, and a file that a
    client deleted on the other machine meanwhile is noticed."""

    def run_of(self, seed):
        spec = importlib.util.spec_from_file_location("sync_e2e", os.path.join(HERE, "sync_e2e.py"))
        e2e = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(e2e)
        tmp = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, tmp, ignore_errors=True)
        run = e2e.Run.__new__(e2e.Run)
        run.args = argparse.Namespace(seed=seed)
        run.rng, run.work, run.serial = random.Random(seed), tmp, 0
        run.written, run.expected = e2e.Written(), e2e.Expected()
        run.write_later, run.reused, run.held = [], {}, {}
        run.acts, run.acts_lock = open(os.path.join(tmp, "acts.log"), "w"), threading.Lock()
        self.addCleanup(run.acts.close)
        run.size = lambda: run.rng.randrange(1, 200)
        a, b = (argparse.Namespace(name=n, root=os.path.join(tmp, n)) for n in "ab")
        os.mkdir(a.root)
        run.mkdir(a, "held")
        return e2e, run, a, b

    @staticmethod
    def synced(run, a, b):
        """What a client does while nothing is out of reach."""
        if not run.held:
            shutil.rmtree(b.root, ignore_errors=True)
            shutil.copytree(a.root, b.root)

    def test_the_record_holds_and_every_kind_is_used(self):
        for seed in range(4):
            e2e, run, a, b = self.run_of(seed)
            for _ in range(300):
                self.synced(run, a, b)
                run.out_of_reach(a, b, "held")
            run.back_in_reach(a)
            self.assertEqual(e2e.snapshot(a.root), run.expected.tree(), "seed %d" % seed)
            self.assertEqual(set(run.reused), {"not-utf8", "other-accent", "unreadable"})
            for base, dirs, names in os.walk(os.fsencode(a.root)):
                for n in dirs + names:
                    n.decode()

    def test_a_file_lost_on_the_other_machine_is_noticed(self):
        e2e, run, a, b = self.run_of(1)
        while not run.held:
            self.synced(run, a, b)
            run.out_of_reach(a, b, "held")
        os.remove(os.path.join(b.root, run.held["a"][2]))
        with self.assertRaises(e2e.Failure):
            run.back_in_reach(a)


SLEEP = time.sleep

if __name__ == "__main__":
    unittest.main()
