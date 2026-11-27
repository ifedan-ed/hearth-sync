#!/usr/bin/env python3
"""End-to-end runs of hearth-sync against a real Hearth (see README.md here).

Two devices of one temporary account, generated files only. The script is
the only writer of content, so it knows every byte string that may
legitimately be in either folder, and what both folders must hold when
they settle.

Only the standard library is used.
"""

import argparse
import hashlib
import http.cookiejar
import json
import os
import random
import re
import shutil
import signal
import socket
import subprocess
import sys
import threading
import time
import unicodedata
import urllib.request

ENGINE_DIR = ".hearthsync"


def log(text):
    print(time.strftime("%H:%M:%S"), text, flush=True)


class Failure(Exception):
    """A check that did not hold."""


# ----- content -----------------------------------------------------------


def content(ident, size):
    """The bytes of generated content number `ident`: reproducible, and
    different for every ident."""
    out = bytearray()
    block = hashlib.sha256(b"hearth-e2e:%d" % ident).digest()
    counter = 0
    while len(out) < size:
        out += hashlib.sha256(block + counter.to_bytes(8, "big")).digest()
        counter += 1
    return bytes(out[:size])


def sha(data):
    return hashlib.sha256(data).hexdigest()


def file_sha(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while True:
            block = f.read(1 << 20)
            if not block:
                break
            h.update(block)
    return h.hexdigest()


class Written:
    """Every content the script ever wrote, by hash, with what regenerates
    it: the only byte strings that may appear in a synced folder."""

    def __init__(self):
        self.by_hash = {}
        self.next_ident = 1

    def new(self, size):
        ident = self.next_ident
        self.next_ident += 1
        data = content(ident, size)
        self.by_hash[sha(data)] = (ident, size)
        return data

    def is_prefix_of_known(self, path):
        """Whether the file is the beginning of some content written (a
        file the source was still writing in place when it was read)."""
        size = os.path.getsize(path)
        with open(path, "rb") as f:
            data = f.read()
        for ident, full in list(self.by_hash.values()):
            if full >= size and content(ident, size) == data:
                return True
        return False


# ----- the folders --------------------------------------------------------


def snapshot(root):
    """The synced folder as {relative path: sha256} for files and a set of
    folders, leaving out the engine's own folder. Names are compared in
    NFC, as Hearth holds them."""
    files, folders = {}, set()
    for base, dirs, names in os.walk(root):
        if base == root and ENGINE_DIR in dirs:
            dirs.remove(ENGINE_DIR)
        rel = os.path.relpath(base, root)
        for d in dirs:
            folders.add(unicodedata.normalize("NFC", os.path.normpath(os.path.join(rel, d))))
        for n in names:
            p = os.path.join(base, n)
            if os.path.islink(p) or not os.path.isfile(p):
                continue
            if n.endswith(".hearthtmp"):
                continue
            files[unicodedata.normalize("NFC", os.path.normpath(os.path.join(rel, n)))] = file_sha(p)
    return files, folders


def describe_difference(a, b, limit=12):
    fa, da = a
    fb, db = b
    lines = []
    for p in sorted(set(fa) | set(fb)):
        if fa.get(p) != fb.get(p):
            lines.append("  %s: %s | %s" % (p, (fa.get(p) or "absent")[:12], (fb.get(p) or "absent")[:12]))
    for p in sorted(da ^ db):
        lines.append("  folder %s: only on %s" % (p, "the first" if p in da else "the second"))
    more = len(lines) - limit
    return "\n".join(lines[:limit] + (["  ... and %d more" % more] if more > 0 else []))


# ----- the person's browser ----------------------------------------------


class Web:
    """The person's half of connecting a device, through Hearth's web API:
    sign in, then type the device's code on the grant's page."""

    def __init__(self, url, user, password):
        self.url = url.rstrip("/")
        self.user = user
        self.password = password
        self.jar = http.cookiejar.CookieJar()
        self.opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(self.jar))
        self.csrf = ""

    def call(self, method, path, body=None):
        data = json.dumps(body).encode() if body is not None else None
        req = urllib.request.Request(
            self.url + path,
            data=data,
            method=method,
            headers={"Content-Type": "application/json", "Origin": self.url, "X-CSRF-Token": self.csrf},
        )
        with self.opener.open(req, timeout=60) as resp:
            raw = resp.read()
        answer = json.loads(raw) if raw else {}
        if isinstance(answer, dict) and answer.get("csrf"):
            self.csrf = answer["csrf"]
        return answer

    def sign_in(self):
        self.call("POST", "/api/v1/auth/signin", {"login": self.user, "password": self.password})

    def approve(self, verify_url, code):
        grant = verify_url.rstrip("/").rsplit("/", 1)[1]
        self.call("POST", "/api/v1/security/device-grants/%s/connect" % grant, {"code": code})


# ----- a relay that can cut the line -------------------------------------


class Relay:
    """A TCP relay in front of Hearth that the test can cut: every open
    connection closed and new ones refused, or held without a byte passing,
    for a while."""

    def __init__(self, target_host, target_port):
        self.target = (target_host, target_port)
        self.listener = socket.socket()
        self.listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.listener.bind(("127.0.0.1", 0))
        self.listener.listen(64)
        self.port = self.listener.getsockname()[1]
        self.lock = threading.Lock()
        self.pairs = set()
        self.down_until = 0.0
        self.stall_until = 0.0
        self.upstream_bytes = 0
        threading.Thread(target=self._accept, daemon=True).start()

    def _accept(self):
        while True:
            try:
                client, _ = self.listener.accept()
            except OSError:
                return
            if time.time() < self.down_until:
                client.close()
                continue
            try:
                server = socket.create_connection(self.target, timeout=10)
                # The time-out was for connecting only: an open wait is
                # silent for most of a minute.
                server.settimeout(None)
            except OSError:
                client.close()
                continue
            pair = (client, server)
            with self.lock:
                self.pairs.add(pair)
            threading.Thread(target=self._pump, args=(client, server, pair, True), daemon=True).start()
            threading.Thread(target=self._pump, args=(server, client, pair, False), daemon=True).start()

    def _pump(self, src, dst, pair, upstream):
        try:
            while True:
                data = src.recv(65536)
                if not data:
                    break
                while time.time() < self.stall_until:
                    time.sleep(0.05)
                dst.sendall(data)
                if upstream:
                    with self.lock:
                        self.upstream_bytes += len(data)
        except OSError:
            pass
        finally:
            for s in pair:
                try:
                    s.close()
                except OSError:
                    pass
            with self.lock:
                self.pairs.discard(pair)

    def cut(self, seconds):
        """Close everything and refuse new connections for a while."""
        self.down_until = time.time() + seconds
        with self.lock:
            pairs = list(self.pairs)
        for pair in pairs:
            for s in pair:
                try:
                    s.shutdown(socket.SHUT_RDWR)
                except OSError:
                    pass

    def stall(self, seconds):
        """Pass no byte for a while, connections left open."""
        self.stall_until = time.time() + seconds


# ----- a device ----------------------------------------------------------


class Device:
    def __init__(self, name, binary, work, url, env=None):
        self.name = name
        self.binary = binary
        self.home = os.path.join(work, name + "-home")
        self.root = os.path.join(work, name)
        self.url = url
        self.env = dict(os.environ, **(env or {}))
        self.proc = None
        self.log_path = os.path.join(work, name + ".log")
        self.starts = 0

    def cmd(self, *args, check=True, timeout=330):
        r = subprocess.run(
            [self.binary, "--home", self.home, *args],
            capture_output=True,
            text=True,
            timeout=timeout,
            env=self.env,
        )
        if check and r.returncode != 0:
            raise Failure("%s: hearth-sync %s failed: %s" % (self.name, " ".join(args), r.stderr.strip()))
        return r

    def connect(self, web, root=None, env=None):
        if root:
            self.root = root
        os.makedirs(self.root, exist_ok=True)
        p = subprocess.Popen(
            [self.binary, "--home", self.home, "connect", self.url, self.root,
             "--name", "e2e-" + self.name, "--token-store", "file", "--code"],
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, env=dict(self.env, **(env or {})),
        )
        seen, verify, code = [], None, None
        for line in p.stdout:
            seen.append(line)
            s = line.strip()
            if s.startswith("http"):
                verify = s
            elif verify and code is None and re.fullmatch(r"[A-Z0-9]{4}-[A-Z0-9]{4}", s):
                code = s
                web.approve(verify, code)
        if p.wait(timeout=120) != 0:
            raise Failure("%s: connect failed:\n%s" % (self.name, "".join(seen)))

    def start(self):
        self.starts += 1
        out = open(self.log_path, "ab")
        self.proc = subprocess.Popen(
            [self.binary, "--home", self.home, "run"], stdout=out, stderr=out, env=self.env
        )
        out.close()
        deadline = time.time() + 60
        sock = os.path.join(self.home, "control.sock")
        while time.time() < deadline:
            if self.proc.poll() is not None:
                raise Failure("%s: run ended at once; see %s" % (self.name, self.log_path))
            if os.path.exists(sock) and self.cmd("status", "--json", check=False).returncode == 0:
                return
            time.sleep(0.2)
        raise Failure("%s: run did not come up" % self.name)

    def kill(self):
        """SIGKILL: the process dies between any two instructions."""
        if self.proc and self.proc.poll() is None:
            self.proc.send_signal(signal.SIGKILL)
            self.proc.wait()
        self.proc = None

    def stop(self):
        if self.proc and self.proc.poll() is None:
            self.proc.send_signal(signal.SIGTERM)
            try:
                self.proc.wait(timeout=120)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()
                raise Failure("%s: did not stop on SIGTERM" % self.name)
        self.proc = None

    def status(self):
        r = self.cmd("status", "--json", check=False)
        if r.returncode != 0:
            return None
        return json.loads(r.stdout)

    def disconnect(self):
        self.stop()
        if os.path.exists(os.path.join(self.home, "settings.json")):
            self.cmd("disconnect", check=False)


# ----- the run -----------------------------------------------------------

NASTY = [
    "with space", "trailing.dots..x", "ünïcödé", "日本語のファイル", "emoji-😀", "UPPER and lower",
    ".hidden", "many.dots.in.name", "a'b\"c", "semi;colon", "amp&ersand", "per%cent", "hash#tag",
    "plus+sign", "paren(1)", "bracket[1]", "curly{1}", "comma,name", "equals=sign", "at@sign",
]


class Run:
    def __init__(self, args):
        self.args = args
        self.rng = random.Random(args.seed)
        self.written = Written()
        self.work = os.path.abspath(args.work)
        os.makedirs(self.work, exist_ok=True)
        with open(args.password_file) as f:
            password = f.read().strip()
        self.web = Web(args.url, args.user, password)
        self.web.sign_in()
        self.devices = []
        self.transient_partials = 0
        self.approvals = 0
        self.conflicts_seen = {}
        self.serial = 0

    def device(self, name, url=None, env=None):
        d = Device(name, os.path.abspath(self.args.bin), self.work, url or self.args.url, env)
        self.devices.append(d)
        return d

    # -- writing files as a person's programs do --

    def name(self):
        self.serial += 1
        base = self.rng.choice(NASTY) if self.rng.random() < 0.25 else "item"
        return "%s-%d" % (base, self.serial)

    def size(self):
        r = self.rng.random()
        if r < 0.70:
            return self.rng.randrange(0, 4096)
        if r < 0.95:
            return self.rng.randrange(4096, 256 << 10)
        return self.rng.randrange(256 << 10, 2 << 20)

    def write(self, path, size=None, in_place=None):
        """Writes new content at a path: in one write to the name itself
        (small files, as many programs do), or beside it and renamed over
        it (as editors do)."""
        data = self.written.new(self.size() if size is None else size)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        if in_place is None:
            in_place = len(data) <= 65536 and self.rng.random() < 0.5
        if in_place:
            with open(path, "wb") as f:
                f.write(data)
        else:
            # Outside the synced folder, then one rename: the content is
            # never visible in part.
            tmp = os.path.join(self.work, "staging-%d" % threading.get_ident())
            with open(tmp, "wb") as f:
                f.write(data)
            os.replace(tmp, path)
        return sha(data)

    def populate(self, top, count):
        """A tree of `count` files under `top`, several folders deep."""
        folders = [top]
        for _ in range(max(1, count // 12)):
            parent = self.rng.choice(folders)
            if parent.count(os.sep) - top.count(os.sep) < 5:
                folders.append(os.path.join(parent, self.name()))
        for _ in range(count):
            self.write(os.path.join(self.rng.choice(folders), self.name() + ".dat"))
        for f in folders:
            os.makedirs(f, exist_ok=True)

    def churn(self, top, steps):
        """Random changes under `top`: new files, edits, renames, moves of
        files and folders, deletes."""
        for _ in range(steps):
            files, folders = [], [top]
            for base, dirs, names in os.walk(top):
                folders += [os.path.join(base, d) for d in dirs]
                files += [os.path.join(base, n) for n in names]
            r = self.rng.random()
            try:
                if r < 0.30 or not files:
                    self.write(os.path.join(self.rng.choice(folders), self.name() + ".dat"))
                elif r < 0.55:
                    self.write(self.rng.choice(files))
                elif r < 0.70:
                    src = self.rng.choice(files)
                    os.rename(src, os.path.join(os.path.dirname(src), self.name() + ".dat"))
                elif r < 0.80:
                    src = self.rng.choice(files)
                    os.rename(src, os.path.join(self.rng.choice(folders), self.name() + ".dat"))
                elif r < 0.88:
                    os.remove(self.rng.choice(files))
                elif r < 0.93:
                    os.makedirs(os.path.join(self.rng.choice(folders), self.name()), exist_ok=True)
                elif r < 0.98 and len(folders) > 1:
                    src = self.rng.choice(folders[1:])
                    dst_parent = self.rng.choice(folders)
                    if not (dst_parent + os.sep).startswith(src + os.sep) and dst_parent != src:
                        os.rename(src, os.path.join(dst_parent, self.name()))
                elif len(folders) > 1:
                    shutil.rmtree(self.rng.choice(folders[1:]))
            except FileNotFoundError:
                # A folder chosen from the listing went with a move just made.
                pass

    # -- checks --

    def check_contents(self, device, settled):
        """Every file in a device's folder is content the script wrote."""
        files, _ = snapshot(device.root)
        for path, digest in files.items():
            if digest in self.written.by_hash:
                continue
            full = os.path.join(device.root, path)
            if not settled and os.path.exists(full) and self.written.is_prefix_of_known(full):
                self.transient_partials += 1
                continue
            raise Failure("%s holds content nobody wrote: %s (%s)" % (device.name, path, digest[:12]))
        return files

    def settle(self, devices, timeout=None, expect_problems=False, expect_conflicts=False):
        """Waits until every device says it is up to date and all hold the
        same tree; then checks contents and that nothing is left out."""
        timeout = timeout or self.args.settle_timeout
        deadline = time.time() + timeout
        calm = 0
        last = None
        while time.time() < deadline:
            states = [d.status() for d in devices]
            last = states
            for d, s in zip(devices, states):
                # The mass-change guard asks before many files are removed
                # or overwritten at once; the script is the person here.
                if s and s["state"] == "stopped" and s["mass_change"]:
                    n = sum(m["count"] for m in s["mass_change"])
                    log("%s asks before %d files are removed or overwritten; approved" % (d.name, n))
                    self.approvals += 1
                    d.cmd("approve")
            if all(s and s["state"] == "up_to_date" and s["in_flight"] == 0 for s in states):
                calm += 1
            else:
                calm = 0
            if calm >= 2:
                snaps = [snapshot(d.root) for d in devices]
                if all(s == snaps[0] for s in snaps[1:]):
                    # Still calm after the folders were read?
                    states = [d.status() for d in devices]
                    if all(s and s["state"] == "up_to_date" for s in states):
                        for d, s in zip(devices, states):
                            self.check_contents(d, settled=True)
                            if s["problems"] and not expect_problems:
                                raise Failure("%s lists as not synced: %s" % (d.name, s["problems"][:5]))
                            # Conflict copies stay listed; only new
                            # ones since the last settle count.
                            known = self.conflicts_seen.get(d.name, 0)
                            if len(s["conflicts"]) > known and not expect_conflicts:
                                raise Failure("%s made conflict copies: %s" % (d.name, s["conflicts"][known:][:5]))
                            self.conflicts_seen[d.name] = len(s["conflicts"])
                        return snaps[0]
                calm = 0
            time.sleep(2)
        snaps = [snapshot(d.root) for d in devices]
        detail = ""
        for d, s in zip(devices[1:], snaps[1:]):
            if s != snaps[0]:
                detail += "\n%s against %s:\n%s" % (devices[0].name, d.name, describe_difference(snaps[0], s))
        raise Failure(
            "not settled after %d s; states: %s%s"
            % (timeout, [(s or {}).get("state") for s in (last or [])], detail)
        )

    def expect_tree(self, snap, device):
        """The settled tree is exactly what is on the device the script
        wrote to: nothing lost, nothing extra."""
        mine = snapshot(device.root)
        if mine != snap:
            raise Failure("the settled tree is not %s's:\n%s" % (device.name, describe_difference(mine, snap)))

    # -- stages --

    def stage_basic(self, a, b):
        n = self.args.files
        log("basic: %d files up from a, down to b" % n)
        t0 = time.time()
        self.populate(os.path.join(a.root, "a-side"), n)
        # Two files large enough for an upload session.
        self.write(os.path.join(a.root, "a-side", "session-1.bin"), size=9 << 20, in_place=False)
        self.write(os.path.join(a.root, "a-side", "session-2.bin"), size=21 << 20, in_place=False)
        snap = self.settle([a, b])
        log("basic: %d files, %d folders the same on both after %.0f s" % (len(snap[0]), len(snap[1]), time.time() - t0))
        if len(snap[0]) < n:
            raise Failure("only %d of %d files arrived" % (len(snap[0]), n))
        log("basic: a second tree up from b")
        self.populate(os.path.join(b.root, "b-side"), max(50, n // 10))
        self.settle([a, b])
        log("basic: edits, renames, moves, deletes on both sides")
        for _ in range(3):
            self.churn(os.path.join(a.root, "a-side"), max(40, n // 20))
            self.churn(os.path.join(b.root, "b-side"), max(20, n // 40))
            self.settle([a, b])
        log("basic: a folder with everything in it renamed, then moved")
        os.rename(os.path.join(a.root, "a-side"), os.path.join(a.root, "a-renamed"))
        self.settle([a, b])
        os.makedirs(os.path.join(a.root, "deep", "er"))
        os.rename(os.path.join(a.root, "a-renamed"), os.path.join(a.root, "deep", "er", "a-side"))
        self.settle([a, b])
        os.rename(os.path.join(a.root, "deep", "er", "a-side"), os.path.join(a.root, "a-side"))
        snap = self.settle([a, b])
        if os.path.exists(os.path.join(b.root, "a-renamed")):
            raise Failure("the renamed folder was copied, not moved")
        log("basic: restart of both devices changes nothing")
        for d in (a, b):
            d.stop()
            d.start()
        if self.settle([a, b]) != snap:
            raise Failure("a restart changed the tree")
        log("basic: passed")

    def stage_conflict(self, a, b):
        log("conflict: the same files changed on both devices while paused")
        top_a = os.path.join(a.root, "conflicts")
        for i in range(6):
            self.write(os.path.join(top_a, "doc-%d.txt" % i), size=2000 + i, in_place=False)
        self.settle([a, b])
        before = sum(self.conflicts_seen.get(d.name, 0) for d in (a, b))
        top_b = os.path.join(b.root, "conflicts")
        a.cmd("pause")
        b.cmd("pause")
        both = {}
        # 0, 1: edited on both. 2: edited on a, deleted on b. 3: renamed
        # on a, edited on b. 4: edited on b only. 5: deleted on both.
        for i in (0, 1):
            both[i] = (
                self.write(os.path.join(top_a, "doc-%d.txt" % i), size=3000 + i, in_place=False),
                self.write(os.path.join(top_b, "doc-%d.txt" % i), size=4000 + i, in_place=False),
            )
        kept_2 = self.write(os.path.join(top_a, "doc-2.txt"), size=3002, in_place=False)
        os.remove(os.path.join(top_b, "doc-2.txt"))
        os.rename(os.path.join(top_a, "doc-3.txt"), os.path.join(top_a, "doc-3-renamed.txt"))
        kept_3 = self.write(os.path.join(top_b, "doc-3.txt"), size=4003, in_place=False)
        kept_4 = self.write(os.path.join(top_b, "doc-4.txt"), size=4004, in_place=False)
        os.remove(os.path.join(top_a, "doc-5.txt"))
        os.remove(os.path.join(top_b, "doc-5.txt"))
        a.cmd("resume")
        b.cmd("resume")
        files, _ = self.settle([a, b], expect_conflicts=True)
        here = {p: h for p, h in files.items() if p.startswith("conflicts" + os.sep)}
        held = set(here.values())
        for i, (ha, hb) in both.items():
            if ha not in held or hb not in held:
                raise Failure("doc-%d: one of the two versions is gone" % i)
            copies = [p for p in here if p.startswith(os.path.join("conflicts", "doc-%d" % i)) ]
            if len(copies) != 2:
                raise Failure("doc-%d: expected the file and one conflict copy, found %s" % (i, copies))
        for what, digest in (("the edit against a delete", kept_2), ("the edit against a rename", kept_3), ("the plain edit", kept_4)):
            if digest not in held:
                raise Failure("%s is gone" % what)
        if any(p.startswith(os.path.join("conflicts", "doc-5")) for p in here):
            raise Failure("a file deleted on both sides came back")
        total = sum(len((d.status() or {}).get("conflicts", [])) for d in (a, b)) - before
        if total != 2:
            raise Failure("expected 2 conflict copies made in all, the devices report %d" % total)
        log("conflict: both versions kept everywhere (%d files in the folder); passed" % len(here))

    def stage_large(self, a, b, relay):
        size = self.args.large_mib << 20
        log("large: a %d MiB upload killed in the middle" % self.args.large_mib)
        before = relay.upstream_bytes if relay else 0
        digest = self.write(os.path.join(a.root, "large", "big.bin"), size=size, in_place=False)
        deadline = time.time() + 300
        while time.time() < deadline:
            s = a.status()
            if s and s["in_flight"] >= 1:
                break
            time.sleep(0.2)
        else:
            raise Failure("the large upload never started")
        # Into the transfer: a third of it by the relay's count where there
        # is one, else a few seconds.
        if relay:
            while relay.upstream_bytes - before < size // 3 and time.time() < deadline:
                time.sleep(0.05)
        else:
            time.sleep(self.args.large_kill_after)
        a.kill()
        sent_before = (relay.upstream_bytes - before) if relay else None
        mark = relay.upstream_bytes if relay else 0
        a.start()
        files, _ = self.settle([a, b], timeout=max(self.args.settle_timeout, 1800))
        if files.get(os.path.join("large", "big.bin")) != digest:
            raise Failure("the large file did not arrive whole")
        if relay:
            sent_after = relay.upstream_bytes - mark
            log("large: %d MiB sent before the kill, %d MiB after" % (sent_before >> 20, sent_after >> 20))
            if sent_after > size - sent_before // 2:
                raise Failure("the upload started again from the beginning instead of resuming")
        log("large: passed")

    def stage_kill(self, a, b):
        kills = self.args.kills
        log("kill: changes on both sides while a is killed %d times" % kills)
        top_a = os.path.join(a.root, "kill-a")
        top_b = os.path.join(b.root, "kill-b")
        self.populate(top_a, 150)
        self.populate(top_b, 60)
        stop = threading.Event()
        errors = []

        def writer():
            try:
                while not stop.is_set():
                    self.churn(top_a, 6)
                    self.churn(top_b, 2)
                    time.sleep(0.2)
            except Exception as e:  # reported by the main thread
                errors.append(e)

        t = threading.Thread(target=writer)
        t.start()
        try:
            for i in range(kills):
                time.sleep(self.rng.uniform(0.3, 5.0))
                a.kill()
                # What b shows while a is down is whole content only.
                self.check_contents(b, settled=False)
                time.sleep(self.rng.uniform(0.0, 1.0))
                a.start()
        finally:
            stop.set()
            t.join()
        if errors:
            raise errors[0]
        snap = self.settle([a, b], timeout=max(self.args.settle_timeout, 900))
        self.expect_sides(snap, a, "kill-a", b, "kill-b")
        log("kill: %d kills, both folders equal and whole (%d files); passed" % (kills, len(snap[0])))

    def expect_sides(self, snap, a, top_a, b, top_b):
        """What each device wrote under its own top folder is what
        settled: the writer's disk is the truth for its side."""
        for d, top in ((a, top_a), (b, top_b)):
            mine, _ = snapshot(d.root)
            for p, h in mine.items():
                if p.startswith(top + os.sep) and snap[0].get(p) != h:
                    raise Failure("%s: %s is not what %s wrote last" % (top, p, d.name))

    def stage_network(self, a, b, relay):
        cuts = self.args.cuts
        log("network: changes on both sides while a's line is cut or held %d times" % cuts)
        top_a = os.path.join(a.root, "net-a")
        top_b = os.path.join(b.root, "net-b")
        self.populate(top_a, 120)
        self.populate(top_b, 40)
        self.write(os.path.join(top_a, "mid-transfer.bin"), size=30 << 20, in_place=False)
        for i in range(cuts):
            self.churn(top_a, 8)
            self.churn(top_b, 3)
            time.sleep(self.rng.uniform(0.2, 3.0))
            if self.rng.random() < 0.5:
                relay.cut(self.rng.uniform(1, 8))
            else:
                relay.stall(self.rng.uniform(1, 8))
            self.check_contents(b, settled=False)
        time.sleep(9)
        snap = self.settle([a, b], timeout=max(self.args.settle_timeout, 900))
        self.expect_sides(snap, a, "net-a", b, "net-b")
        if a.proc.poll() is not None:
            raise Failure("a ended during the network faults")
        log("network: %d faults, both folders equal and whole; passed" % cuts)

    def stage_diskfull(self, a, small_root):
        log("diskfull: a device on a small volume meets more than fits")
        c = self.device("c")
        c.connect(self.web, root=os.path.join(small_root, "synced"))
        c.start()
        self.settle([a, c], timeout=max(self.args.settle_timeout, 1800))
        vfs = os.statvfs(small_root)
        free = vfs.f_bavail * vfs.f_frsize
        # The engine keeps a reserve free; what is left is the room.
        room = max(0, free - (self.args.reserve_mib << 20))
        # More than fits: the room there is, and half as much again.
        chunk = 64 << 20
        count = int(room * 1.5 // chunk) + 2
        log("diskfull: %d MiB free there, %d MiB of it usable; writing %d files of 64 MiB on a"
            % (free >> 20, room >> 20, count))
        top = os.path.join(a.root, "too-much")
        for i in range(count):
            self.write(os.path.join(top, "part-%03d.bin" % i), size=chunk, in_place=False)
        deadline = time.time() + max(self.args.settle_timeout, 1800)
        stopped = None
        while time.time() < deadline:
            s = c.status()
            if s and (s["state"] == "stopped" or s["problems"]):
                stopped = s
                break
            if s and s["state"] == "up_to_date" and s["in_flight"] == 0:
                raise Failure("c says it is up to date with more than fits on its volume")
            time.sleep(2)
        if not stopped:
            raise Failure("c neither stopped nor listed anything with its volume full")
        log("diskfull: c says: %s %s" % (stopped["state"], (stopped.get("stopped") or "")[:90]))
        self.check_contents(c, settled=False)
        if c.proc.poll() is not None:
            raise Failure("c ended when its volume filled")
        # Room is made on Hearth's side: the files are deleted on a.
        shutil.rmtree(top)
        c.cmd("resume")
        self.settle([a, c], timeout=max(self.args.settle_timeout, 1800))
        log("diskfull: nothing damaged, and in step again after room was made; passed")
        c.disconnect()
        self.devices.remove(c)

    def stage_clock(self, a, shim):
        log("clock: a device whose clock is three years behind, then five ahead")
        for label, offset in (("behind", -3 * 365 * 86400), ("ahead", 5 * 365 * 86400)):
            d = self.device("clock-" + label)
            d.connect(self.web)
            # Connected with the true time, run with the wrong one.
            d.env = dict(d.env, LD_PRELOAD=shim, HEARTH_E2E_CLOCK_OFFSET=str(offset))
            d.start()
            self.settle([a, d])
            top = os.path.join(d.root, "clock-" + label)
            self.populate(top, 40)
            self.churn(top, 30)
            self.settle([a, d])
            self.write(os.path.join(a.root, "clock-" + label, "from-a.dat"))
            self.churn(os.path.join(a.root, "clock-" + label), 20)
            snap = self.settle([a, d])
            self.expect_tree(snap, a)
            d.disconnect()
            self.devices.remove(d)
        log("clock: passed")

    # -- the whole --

    def main(self):
        args = self.args
        stages = set(args.stage)
        if "all" in stages:
            stages = {"basic", "conflict", "large", "kill"}
            if args.relay:
                stages.add("network")
            if args.small_volume:
                stages.add("diskfull")
            if args.clock_shim:
                stages.add("clock")
        relay = None
        url_a = args.url
        if args.relay:
            m = re.fullmatch(r"http://([^:/]+):(\d+)", args.url.rstrip("/"))
            if not m:
                raise Failure("--relay needs a plain http://host:port address (a throwaway server)")
            relay = Relay(m.group(1), int(m.group(2)))
            url_a = "http://127.0.0.1:%d" % relay.port
        if "network" in stages and not relay:
            raise Failure("the network stage needs --relay")
        a = self.device("a", url=url_a)
        b = self.device("b")
        failed = False
        try:
            a.connect(self.web)
            b.connect(self.web)
            a.start()
            b.start()
            self.settle([a, b])
            if "basic" in stages:
                self.stage_basic(a, b)
            if "conflict" in stages:
                self.stage_conflict(a, b)
            if "large" in stages:
                self.stage_large(a, b, relay)
            if "kill" in stages:
                self.stage_kill(a, b)
            if "network" in stages:
                self.stage_network(a, b, relay)
            if "diskfull" in stages:
                self.stage_diskfull(a, args.small_volume)
            if "clock" in stages:
                self.stage_clock(a, os.path.abspath(args.clock_shim))
            log("all stages passed: %s" % ", ".join(sorted(stages)))
            if self.approvals:
                log("(%d large changes were approved when the client asked)" % self.approvals)
            if self.transient_partials:
                log("(%d times a file was seen while its source was still writing it)" % self.transient_partials)
            return 0
        except Failure as e:
            failed = True
            log("FAILED: %s" % e)
            for d in self.devices:
                s = d.status()
                log("%s: %s" % (d.name, json.dumps(s)[:600] if s else "not running"))
            return 1
        finally:
            # After a failure everything is left for looking at: the
            # devices stopped, their folders, homes and logs in place.
            keep = args.keep or failed
            for d in list(self.devices):
                try:
                    if keep:
                        d.stop()
                    else:
                        d.disconnect()
                except Exception as e:
                    log("clean-up of %s: %s" % (d.name, e))
            if keep:
                log("left in place: %s" % self.work)
            else:
                shutil.rmtree(self.work, ignore_errors=True)


def main():
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    p.add_argument("--url", required=True, help="the Hearth server's address")
    p.add_argument("--user", required=True, help="the temporary account's username")
    p.add_argument("--password-file", required=True, help="a file holding its password")
    p.add_argument("--bin", required=True, help="the built hearth-sync program")
    p.add_argument("--work", required=True, help="a scratch folder on disk")
    p.add_argument("--stage", action="append", default=[],
                   choices=["all", "basic", "conflict", "large", "kill", "network", "diskfull", "clock"])
    p.add_argument("--files", type=int, default=3000, help="files in the basic stage")
    p.add_argument("--seed", type=int, default=1)
    p.add_argument("--large-mib", type=int, default=192, help="the large file's size")
    p.add_argument("--large-kill-after", type=float, default=4.0,
                   help="seconds into the large upload before the kill, without --relay")
    p.add_argument("--kills", type=int, default=20)
    p.add_argument("--cuts", type=int, default=20)
    p.add_argument("--settle-timeout", type=int, default=900)
    p.add_argument("--relay", action="store_true",
                   help="put device a behind the script's relay (plain http servers only)")
    p.add_argument("--small-volume", help="a folder on a small mounted volume, for the diskfull stage")
    p.add_argument("--reserve-mib", type=int, default=1024,
                   help="the free space the engine keeps on a volume (its setting)")
    p.add_argument("--clock-shim", help="the built clockshim.so, for the clock stage")
    p.add_argument("--keep", action="store_true", help="leave the scratch folder and the devices")
    args = p.parse_args()
    if not args.stage:
        args.stage = ["all"]
    sys.exit(Run(args).main())


if __name__ == "__main__":
    main()
