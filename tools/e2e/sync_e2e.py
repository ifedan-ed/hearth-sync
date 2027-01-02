#!/usr/bin/env python3
"""End-to-end runs of hearth-sync against a real Hearth (see README.md here).

Two devices of one temporary account, generated files only. The script is
the only writer of content. It keeps, from its own actions alone and
never from a folder after sync has had it, the tree that every device
must hold when it settles (`Expected`), and every byte string it ever
wrote (`Written`): the first is what "nothing lost" is checked against,
the second what "nothing invented, nothing half written" is.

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
import traceback
import unicodedata
import urllib.request

ENGINE_DIR = ".hearthsync"


def log(text):
    print(time.strftime("%H:%M:%S"), text, flush=True)


class Failure(Exception):
    """A check that did not hold."""


class Unnoticed(Exception):
    """A deliberate fault (--sabotage) that no check caught: the harness
    itself is broken."""


# ----- content -----------------------------------------------------------


def content(ident, size):
    """The bytes of generated content number `ident`: reproducible, and
    different for every ident (the generator is seeded with a hash of the
    ident; its bytes do not repeat within a file, so no part of one file
    is another's). Made by the standard library's generator in C, so the
    gigabytes of the bulk stage take seconds, not hours."""
    seed = int.from_bytes(hashlib.sha256(b"hearth-e2e:%d" % ident).digest(), "big")
    return random.Random(seed).randbytes(size)


def sha(data):
    return hashlib.sha256(data).hexdigest()


# A block of streamed content (`stream_content`): large enough that the
# generator's per-call cost is small, small enough to hold.
STREAM_BLOCK = 4 << 20
# The compressible content's repeated pattern is drawn from 16 letters: a
# pattern of random bytes looks incompressible to btrfs's entropy check
# (it samples the bytes' spread, not their repeats) and is stored whole.
LETTERS16 = bytes(0x41 + (i & 15) for i in range(256))


def stream_content(ident, size, compressible):
    """The bytes of generated content number `ident`, `size` long, in
    blocks: for files too large to hold (the big stage's 20 GiB). With
    `compressible`, each 128 KiB is 8 KiB of random bytes and a 4 KiB
    pattern of 16 letters repeated: every byte still moves over the wire
    (the API never compresses file bodies), is hashed and is cut by the
    chunker, and every chunk (512 KiB at least) holds random bytes, so no
    two are equal; but a compressing file system (the bench machine's btrfs, zstd)
    stores about a tenth of it, so the three copies of a 50 GiB folder fit
    its disk beside the machine's other work. The random part is
    spread over every 128 KiB (btrfs's compressed extent), not put at
    the head of each MiB: an extent of random bytes at a file's start
    makes btrfs give up compressing the whole file. The pattern is not
    one repeat for the whole file: each 128 KiB draws its own."""
    seed = int.from_bytes(hashlib.sha256(b"hearth-e2e-stream:%d" % ident).digest(), "big")
    gen = random.Random(seed)
    left = size
    while left > 0:
        n = min(STREAM_BLOCK, left)
        if not compressible:
            yield gen.randbytes(n)
        else:
            out = bytearray()
            while len(out) < n:
                m = min(128 << 10, n - len(out))
                head = min(8 << 10, m)
                out += gen.randbytes(head)
                if m > head:
                    pattern = gen.randbytes(4096).translate(LETTERS16)
                    out += (pattern * ((m - head) // 4096 + 1))[: m - head]
            yield bytes(out)
        left -= n


def open_to_read(path, movable=True):
    """A file opened to be read. Python's own `open` on Windows does not
    share deletion: while it lasts, no program can rename, replace or
    remove the file, as with one open in Word. `movable` asks for an open
    that lets them, as everywhere else, so that the script's looks at a
    folder do not hold the client up."""
    if os.name != "nt":
        return open(path, "rb")
    import _winapi
    import msvcrt
    share = 0x1 | 0x2 | (0x4 if movable else 0)  # READ, WRITE, DELETE
    h = _winapi.CreateFile(path, _winapi.GENERIC_READ, share, 0, _winapi.OPEN_EXISTING, 0, 0)
    return os.fdopen(msvcrt.open_osfhandle(h, os.O_RDONLY | os.O_BINARY), "rb")


def person_moves(act, src, dst):
    """A rename as a person makes it. Windows refuses to rename a folder
    while any program has a file in it open (the client reading one it is
    about to send, for instance), and Explorer then offers to try again:
    so does this, for half a minute."""
    deadline = time.time() + 30
    while True:
        try:
            return act(src, dst)
        except PermissionError:
            if os.name != "nt" or time.time() > deadline:
                raise
            time.sleep(0.2)


def set_placeholder(path, on):
    """Windows: turns the file or folder at `path` into a reparse point where
    it stands, as a cloud drive or data deduplication does, or back. The tag
    is no known program's; a folder that holds something may have it."""
    import ctypes
    from ctypes import wintypes
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    k.CreateFileW.restype = wintypes.HANDLE
    k.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, wintypes.LPVOID,
                              wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
    k.DeviceIoControl.argtypes = [wintypes.HANDLE, wintypes.DWORD, wintypes.LPVOID, wintypes.DWORD,
                                  wintypes.LPVOID, wintypes.DWORD, wintypes.LPVOID, wintypes.LPVOID]
    k.CloseHandle.argtypes = [wintypes.HANDLE]
    # Read and write, sharing all; the item itself, a folder too.
    h = k.CreateFileW(path, 0xC0000000, 7, None, 3, 0x02200000, None)
    if h == wintypes.HANDLE(-1).value:
        raise Failure("cannot open %s: error %d" % (path, ctypes.get_last_error()))
    data = (0x10000F0F).to_bytes(4, "little") + bytes(4) + b"hearth-sync-test"
    done = wintypes.DWORD()
    ok = k.DeviceIoControl(h, 0x900A4 if on else 0x900AC, data, len(data), None, 0, ctypes.byref(done), None)
    error = ctypes.get_last_error()
    k.CloseHandle(h)
    if not ok:
        raise Failure("cannot change the tag of %s: error %d" % (path, error))


def file_sha(path):
    h = hashlib.sha256()
    with open_to_read(path) as f:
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

    def knows(self, digest):
        return digest in self.by_hash

    def new_streamed(self, size, compressible):
        """A new content too large to hold: its number and the blocks
        that make it (`stream_content`)."""
        ident = self.next_ident
        self.next_ident += 1
        return ident, stream_content(ident, size, compressible)

    def note(self, digest, what):
        """A content the script made by other means (an edit in place)."""
        self.by_hash[digest] = what


def nfc(path):
    return unicodedata.normalize("NFC", path)


class Expected:
    """The tree every device must hold when it settles, kept from the
    script's own actions: a write sets a path's content, a rename moves a
    file or a folder with everything below it, a delete removes a file, a
    recursive delete everything below a folder. Paths are relative to the
    synced folder, in NFC, as Hearth holds names.

    It also counts the files the script itself removed or overwrote since
    the last settle: the only reason a client may have to ask before a
    large removal or overwrite."""

    def __init__(self):
        self.lock = threading.Lock()
        self.files = {}
        self.folders = set()
        self.destroyed = 0

    def _with_parents(self, rel):
        parent = os.path.dirname(rel)
        while parent:
            self.folders.add(parent)
            parent = os.path.dirname(parent)

    def wrote(self, rel, digest):
        rel = nfc(rel)
        with self.lock:
            if rel in self.files:
                self.destroyed += 1
            self.files[rel] = digest
            self._with_parents(rel)

    def made_folder(self, rel):
        rel = nfc(rel)
        with self.lock:
            self.folders.add(rel)
            self._with_parents(rel)

    def moved(self, src, dst):
        src, dst = nfc(src), nfc(dst)
        with self.lock:
            if src in self.files:
                self.files[dst] = self.files.pop(src)
            elif src in self.folders:
                below = src + os.sep
                for p in [p for p in self.files if p.startswith(below)]:
                    self.files[dst + os.sep + p[len(below):]] = self.files.pop(p)
                for p in [p for p in self.folders if p.startswith(below)]:
                    self.folders.remove(p)
                    self.folders.add(dst + os.sep + p[len(below):])
                self.folders.remove(src)
                self.folders.add(dst)
            else:
                raise Failure("the script moved %s, which it does not know" % src)
            self._with_parents(dst)

    def removed(self, rel):
        rel = nfc(rel)
        with self.lock:
            del self.files[rel]
            self.destroyed += 1

    def removed_tree(self, rel):
        rel = nfc(rel)
        with self.lock:
            below = rel + os.sep
            gone = [p for p in self.files if p.startswith(below)]
            for p in gone:
                del self.files[p]
            self.destroyed += len(gone)
            self.folders = {p for p in self.folders if p != rel and not p.startswith(below)}

    def adopt(self, files, folders):
        """Takes over paths whose names the script cannot know beforehand
        (conflict copies, named by the client). The caller has checked
        their contents against what the script wrote."""
        with self.lock:
            self.files.update(files)
            self.folders.update(folders)

    def under(self, top):
        """The files and folders at or below a folder, as lists."""
        top = nfc(top)
        with self.lock:
            below = top + os.sep
            return (
                sorted(p for p in self.files if p.startswith(below)),
                sorted(p for p in self.folders if p == top or p.startswith(below)),
            )

    def tree(self):
        with self.lock:
            return dict(self.files), set(self.folders)

    def settled(self):
        with self.lock:
            self.destroyed = 0


# ----- the folders --------------------------------------------------------


def snapshot(root):
    """The synced folder as {relative path: sha256} for files and a set of
    folders, leaving out the engine's own folder. Names are compared in
    NFC, as Hearth holds them. A file that goes away between the listing
    and the read is left out: it is gone."""
    files, folders = {}, set()
    for base, dirs, names in os.walk(root):
        if base == root and ENGINE_DIR in dirs:
            dirs.remove(ENGINE_DIR)
        rel = os.path.relpath(base, root)
        for d in dirs:
            folders.add(nfc(os.path.normpath(os.path.join(rel, d))))
        for n in names:
            p = os.path.join(base, n)
            if os.path.islink(p) or not os.path.isfile(p):
                continue
            if n.endswith(".hearthtmp"):
                continue
            try:
                files[nfc(os.path.normpath(os.path.join(rel, n)))] = file_sha(p)
            except FileNotFoundError:
                pass
    return files, folders


def without(tree, tops):
    """A tree without what is at or below the given top folders."""
    files, folders = tree

    def kept(p):
        return not any(p == t or p.startswith(t + os.sep) for t in tops)

    return {p: h for p, h in files.items() if kept(p)}, {p for p in folders if kept(p)}


def describe_difference(a, b, limit=12, first="the first", second="the second"):
    fa, da = a
    fb, db = b
    lines = []
    for p in sorted(set(fa) | set(fb)):
        if fa.get(p) != fb.get(p):
            lines.append("  %s: %s | %s" % (p, (fa.get(p) or "absent")[:12], (fb.get(p) or "absent")[:12]))
    for p in sorted(da ^ db):
        lines.append("  folder %s: only in %s" % (p, first if p in da else second))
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
        self.downstream_bytes = 0
        # A line's speed in bytes a second each way, shared by every
        # connection (`set_rate`); None: as fast as the machine.
        self.rate = None
        self.free_at = {True: 0.0, False: 0.0}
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
                data = src.recv(65536 if self.rate is None else 2048)
                if not data:
                    break
                while time.time() < self.stall_until:
                    time.sleep(0.05)
                self._pace(upstream, len(data))
                dst.sendall(data)
                with self.lock:
                    if upstream:
                        self.upstream_bytes += len(data)
                    else:
                        self.downstream_bytes += len(data)
        except OSError:
            pass
        finally:
            # Shut down first: a close alone does not end the other thread's
            # read of the same socket, and the far end then waits for an
            # answer on a connection nobody serves.
            for s in pair:
                try:
                    s.shutdown(socket.SHUT_RDWR)
                except OSError:
                    pass
            for s in pair:
                try:
                    s.close()
                except OSError:
                    pass
            with self.lock:
                self.pairs.discard(pair)

    def set_rate(self, bytes_per_s):
        """Hold the line to this many bytes a second each way, shared by
        every connection under way (None: no limit)."""
        with self.lock:
            self.rate = bytes_per_s
            self.free_at = {True: 0.0, False: 0.0}

    def _pace(self, upstream, n):
        """Waits until n bytes fit the line's rate in that direction: each
        piece takes its turn on the one line, whichever connection it is
        on."""
        with self.lock:
            rate = self.rate
            if rate is None:
                return
            now = time.time()
            start = max(now, self.free_at[upstream])
            self.free_at[upstream] = start + n / rate
            until = self.free_at[upstream]
        time.sleep(max(0.0, until - now))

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
            # A folder the caller made new for this device.
            self.root = root
        else:
            os.mkdir(self.root)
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
            # On Windows the client listens on a named pipe: asked, not looked for.
            if os.name == "nt" or os.path.exists(sock):
                s = self.status()
                if s is not None:
                    if not s.get("watching"):
                        raise Failure("%s does not watch its folder; see %s" % (self.name, self.log_path))
                    return
            time.sleep(0.2)
        raise Failure("%s: run did not come up" % self.name)

    def kill(self):
        """SIGKILL (TerminateProcess on Windows): the process dies between
        any two instructions."""
        if self.proc and self.proc.poll() is None:
            self.proc.kill()
            self.proc.wait()
        self.proc = None

    def stop(self):
        if self.proc and self.proc.poll() is None:
            if os.name == "nt":
                # No SIGTERM on Windows: the client's own `stop`, which
                # ends it between two steps as SIGTERM does.
                self.cmd("stop", check=False)
            else:
                self.proc.send_signal(signal.SIGTERM)
            try:
                self.proc.wait(timeout=120)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()
                raise Failure("%s: did not stop when told to" % self.name)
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


class DockerDevice(Device):
    """A device on a second machine: a container of its own (its own
    processes, mounts and file system view; its folder and home are bind
    mounts at the same paths, so the script's paths hold in both), on the
    host's network to reach Hearth or its relay. The container's first
    process stands for the machine: `kill` kills the container and starts
    it again, every process gone between two instructions, as a reboot
    or a cut of power takes them (one kernel, so the page cache stays:
    not a power cut of the disk). Runs as the script's own user, so the
    script can change the folder as a person would."""

    def __init__(self, name, binary, work, url, image, env=None, run_name=None):
        super().__init__(name, binary, work, url, env)
        self.image = image
        # A run that lasts days (the soak) names its machine after the run
        # and labels it as with-hearth.sh labels the run's database
        # containers (HEARTH_E2E_NAME there), so nobody takes it for a
        # leftover; a short run's name carries the script's process id.
        if run_name:
            self.container = "%s-%s" % (run_name, name)
            self.labels = ["--label", "hearth.keep=" + run_name, "--label", "hearth-ci.slot=" + run_name]
        else:
            self.container = "hearth-e2e-%s-%d" % (name, os.getpid())
            self.labels = []
        # The client's home is its owner's alone (it refuses one others
        # can enter); made here because the container mounts it.
        os.makedirs(self.home, exist_ok=True)
        os.chmod(self.home, 0o700)
        self.log_path = os.path.join(self.home, "run.log")
        self.reboots = 0
        # The container's id once this run has made it: only that one is
        # ever removed. Its name may be another run's.
        self.made = None

    def docker(self, *args, check=True, timeout=330, **kw):
        r = subprocess.run(["sudo", "-n", "docker", *args], capture_output=True, text=True,
                           timeout=timeout, **kw)
        if check and r.returncode != 0:
            raise Failure("%s: docker %s failed: %s" % (self.name, args[0], r.stderr.strip()))
        return r

    def machine_up(self):
        """Starts the machine (the container), once, or again after a
        kill."""
        if self.made:
            r = self.docker("inspect", "-f", "{{.State.Running}}", self.made)
            if r.stdout.strip() != "true":
                self.docker("start", self.made)
            return
        if not os.path.isdir(self.root):
            os.mkdir(self.root)
        mounts = []
        for path, ro in ((self.root, ""), (self.home, ""), (self.binary, ":ro")):
            mounts += ["-v", "%s:%s%s" % (path, path, ro)]
        # Fails where the name is taken.
        r = self.docker("create", "--name", self.container, *self.labels, "--network", "host",
                        "--user", "%d:%d" % (os.getuid(), os.getgid()), "-e", "HOME=/tmp",
                        *mounts, "--entrypoint", "sleep", self.image, "infinity")
        self.made = r.stdout.split()[-1]
        self.docker("start", self.made)

    def exec_args(self, *args, interactive=False, detach=False):
        """`docker exec` of a command in the machine, with the client's
        trace setting passed on."""
        env = []
        for k in ("HEARTH_SYNC_TRACE",):
            if k in self.env:
                env += ["-e", "%s=%s" % (k, self.env[k])]
        flags = (["-i"] if interactive else []) + (["-d"] if detach else [])
        return ["sudo", "-n", "docker", "exec", *flags, *env, self.made or self.container, *args]

    def cmd(self, *args, check=True, timeout=330):
        r = subprocess.run(self.exec_args(self.binary, "--home", self.home, *args),
                           capture_output=True, text=True, timeout=timeout)
        if check and r.returncode != 0:
            raise Failure("%s: hearth-sync %s failed: %s" % (self.name, " ".join(args), r.stderr.strip()))
        return r

    def connect(self, web, root=None, env=None):
        self.machine_up()
        p = subprocess.Popen(
            self.exec_args(self.binary, "--home", self.home, "connect", self.url, self.root,
                           "--name", "e2e-" + self.name, "--token-store", "file", "--code"),
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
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

    def pids(self):
        """The client's processes in the machine."""
        r = subprocess.run(self.exec_args(
            "sh", "-c", "for p in /proc/[0-9]*; do [ \"$(cat $p/comm 2>/dev/null)\" = hearth-sync ] "
            "&& echo ${p#/proc/}; done"), capture_output=True, text=True, timeout=60)
        return [int(x) for x in r.stdout.split()]

    def start(self):
        self.starts += 1
        self.machine_up()
        subprocess.run(self.exec_args(
            "sh", "-c", "exec %s --home %s run >> %s 2>&1" % (self.binary, self.home, self.log_path),
            detach=True), check=True, timeout=60)
        deadline = time.time() + 60
        sock = os.path.join(self.home, "control.sock")
        while time.time() < deadline:
            if os.path.exists(sock):
                s = self.status()
                if s is not None:
                    if not s.get("watching"):
                        raise Failure("%s does not watch its folder; see %s" % (self.name, self.log_path))
                    return
            time.sleep(0.5)
        raise Failure("%s: run did not come up; see %s" % (self.name, self.log_path))

    def kill(self):
        """The machine goes down at once and comes back: every process
        killed (SIGKILL to the container), the container started again."""
        self.docker("kill", "-s", "KILL", self.made, check=False)
        self.docker("start", self.made)
        self.reboots += 1

    def stop(self):
        pids = self.pids()
        if not pids:
            return
        subprocess.run(self.exec_args("kill", "-TERM", *map(str, pids)), timeout=60)
        deadline = time.time() + 120
        while self.pids():
            if time.time() > deadline:
                self.kill()
                raise Failure("%s: did not stop on SIGTERM" % self.name)
            time.sleep(0.5)

    def peak_memory(self):
        pids = self.pids()
        if not pids:
            return -1
        r = subprocess.run(self.exec_args("cat", "/proc/%d/status" % pids[0]),
                           capture_output=True, text=True, timeout=60)
        for line in r.stdout.splitlines():
            if line.startswith("VmHWM:"):
                return int(line.split()[1]) // 1024
        return -1

    def remove_machine(self):
        if self.made:
            self.docker("rm", "-f", self.made, check=False)


# ----- the run -----------------------------------------------------------

NASTY = [
    "with space", "trailing.dots..x", "ünïcödé", "日本語のファイル", "emoji-😀", "UPPER and lower",
    ".hidden", "many.dots.in.name", "a'b\"c", "semi;colon", "amp&ersand", "per%cent", "hash#tag",
    "plus+sign", "paren(1)", "bracket[1]", "curly{1}", "comma,name", "equals=sign", "at@sign",
]
if os.name == "nt":
    # Windows refuses these characters in a name: such a name is a
    # problem the client lists (`NameNotHoldable`), not a file the script
    # could make there.
    NASTY = [n for n in NASTY if not set('<>:"|?*\\') & set(n)]


# The top folder whose settled content the conflict stage checks by
# itself: the client names the conflict copies, so the script cannot know
# the paths beforehand. Once that stage has checked them, they are part
# of the expected tree like everything else.
CONFLICTS = "conflicts"


class Run:
    def __init__(self, args):
        self.args = args
        self.rng = random.Random(args.seed)
        self.written = Written()
        self.expected = Expected()
        # Top folders left out of the comparison with the expected tree
        # while a stage checks them itself.
        self.self_checked = set()
        # A folder of the script's own inside --work: made new, and the
        # only thing removed at the end. What else is in --work is not
        # the script's and is never touched.
        os.makedirs(args.work, exist_ok=True)
        self.work = os.path.join(os.path.abspath(args.work), "sync-e2e-%d" % os.getpid())
        os.mkdir(self.work)
        with open(args.password_file) as f:
            password = f.read().strip()
        self.web = Web(args.url, args.user, password)
        self.web.sign_in()
        self.devices = []
        self.empties_seen = 0
        self.approvals = 0
        self.conflicts_seen = {}
        self.serial = 0
        self.first_settle = True
        # Folders `reuse_names` made, to be written into at its next turn,
        # and how often it did each of its acts.
        self.write_later = []
        self.reused = {}
        self.held = {}
        # With --faults-in-groups: how many faults of each kind were made
        # with a grouped request under way.
        self.faults_in_groups = {}
        # Where the last look at each device's trace ended (`grouped_now`).
        self.trace_looked = {}
        # Every act of the script on a synced folder, with its time: when
        # a check fails, this is the history of the path it failed on.
        self.acts = open(os.path.join(self.work, "acts.log"), "w", buffering=1, encoding="utf-8")
        self.acts_lock = threading.Lock()

    def act(self, device, what, *paths):
        now = time.time()
        stamp = time.strftime("%H:%M:%S", time.localtime(now)) + ".%03d" % (now % 1 * 1000)
        with self.acts_lock:
            self.acts.write("%s %s %s %s\n" % (stamp, device.name, what, " -> ".join(paths)))

    def device(self, name, url=None, env=None, image=None):
        if self.args.trace:
            # The client's own trace (crates/cli/src/trace.rs), one file per
            # device beside its log (in its home on another machine, the
            # one folder of the script's it sees besides its own).
            where = os.path.join(self.work, name + "-home") if image else self.work
            os.makedirs(where, mode=0o700, exist_ok=True)
            env = dict(env or {}, HEARTH_SYNC_TRACE=os.path.join(where, name + ".trace"))
        if image:
            d = DockerDevice(name, os.path.abspath(self.args.bin), self.work, url or self.args.url,
                             image, env, self.args.run_name)
        else:
            d = Device(name, os.path.abspath(self.args.bin), self.work, url or self.args.url, env)
        self.devices.append(d)
        return d

    # -- writing files as a person's programs do; every act is recorded
    #    in the expected tree before or as it is made, never read back --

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

    def put(self, path, size=None, in_place=None):
        """Writes new content at an absolute path: in one write to the
        name itself (small files, as many programs do), or beside it and
        renamed over it (as editors do). Not recorded: `write` is the
        recorded form."""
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
            person_moves(os.replace, tmp, path)
        return sha(data)

    def write(self, device, rel, size=None, in_place=None):
        digest = self.put(os.path.join(device.root, rel), size, in_place)
        self.act(device, "write %s" % digest[:12], rel)
        self.expected.wrote(rel, digest)
        return digest

    def mkdir(self, device, rel):
        os.makedirs(os.path.join(device.root, rel), exist_ok=True)
        self.act(device, "mkdir", rel)
        self.expected.made_folder(rel)

    def rename(self, device, src, dst):
        person_moves(os.rename, os.path.join(device.root, src), os.path.join(device.root, dst))
        self.act(device, "rename", src, dst)
        self.expected.moved(src, dst)

    def remove(self, device, rel):
        os.remove(os.path.join(device.root, rel))
        self.act(device, "remove", rel)
        self.expected.removed(rel)

    def rmtree(self, device, rel):
        shutil.rmtree(os.path.join(device.root, rel))
        self.act(device, "remove with everything below", rel)
        self.expected.removed_tree(rel)

    def populate(self, device, top, count):
        """A tree of `count` files under `top`, several folders deep."""
        folders = [top]
        for _ in range(max(1, count // 12)):
            parent = self.rng.choice(folders)
            if parent.count(os.sep) - top.count(os.sep) < 5:
                folders.append(os.path.join(parent, self.name()))
        for _ in range(count):
            self.write(device, os.path.join(self.rng.choice(folders), self.name() + ".dat"))
        for f in folders:
            self.mkdir(device, f)

    def churn(self, device, top, steps):
        """Random changes under `top`, made on the one device that writes
        there: new files, edits, renames, moves of files and folders,
        deletes. What is there to change is taken from the script's own
        record, so a file that sync took away from the device that wrote
        it shows as the failure it is (the act on it fails)."""
        for _ in range(steps):
            files, folders = self.expected.under(top)
            r = self.rng.random()
            try:
                if r < 0.30 or not files:
                    self.write(device, os.path.join(self.rng.choice(folders), self.name() + ".dat"))
                elif r < 0.55:
                    self.write(device, self.rng.choice(files))
                elif r < 0.70:
                    src = self.rng.choice(files)
                    self.rename(device, src, os.path.join(os.path.dirname(src), self.name() + ".dat"))
                elif r < 0.80:
                    src = self.rng.choice(files)
                    self.rename(device, src, os.path.join(self.rng.choice(folders), self.name() + ".dat"))
                elif r < 0.88:
                    self.remove(device, self.rng.choice(files))
                elif r < 0.93:
                    self.mkdir(device, os.path.join(self.rng.choice(folders), self.name()))
                elif r < 0.98 and len(folders) > 1:
                    src = self.rng.choice(folders[1:])
                    dst_parent = self.rng.choice(folders)
                    if not (dst_parent + os.sep).startswith(src + os.sep) and dst_parent != src:
                        self.rename(device, src, os.path.join(dst_parent, self.name()))
                elif len(folders) > 1:
                    self.rmtree(device, self.rng.choice(folders[1:]))
            except FileNotFoundError as e:
                self.act(device, "FAILED: %s" % e)
                raise Failure(
                    "%s: something the script wrote under %s and did not remove is gone from "
                    "the device that wrote it: %s" % (device.name, top, e)
                )

    def reuse_names(self, device, top):
        """One of the ways a person's programs use a folder's name again at
        once: what they make under a path a moment before the path leads
        elsewhere. A watcher that goes by paths loses such a folder, and
        what is written in it later is not seen. So each act leaves its new
        folders in `write_later`, and the next one first writes into them
        (seconds to a minute later, in the soak), when only a watch on the
        very folder can tell. Every act is in the record like `churn`'s."""
        due, self.write_later = self.write_later, []
        for d, rel in due:
            if d is device and nfc(rel) in self.expected.under(top)[1]:
                self.write(d, os.path.join(rel, self.name() + ".dat"))
            elif d is not device:
                self.write_later.append((d, rel))
        folders = self.expected.under(top)[1]
        below = folders[1:]
        how = self.rng.choice(["working-name", "next-version", "link", "file", "swap", "moved-out"])
        try:
            if how == "working-name":
                # A folder made under a working name and renamed when it
                # is done, the next one under the same name, and so on.
                parent = self.rng.choice(folders)
                work = os.path.join(parent, self.name())
                for _ in range(self.rng.randrange(1, 4)):
                    self.mkdir(device, work)
                    done = os.path.join(parent, self.name())
                    self.rename(device, work, done)
                    self.write_later.append((device, done))
                self.mkdir(device, work)
                self.write_later.append((device, work))
            elif how == "next-version":
                # A tree replaced by its next version, both with the same
                # folders inside, one of them made at the last moment.
                parent = self.rng.choice(folders)
                live, staged, old = (os.path.join(parent, self.name()) for _ in range(3))
                self.mkdir(device, os.path.join(live, "sub"))
                self.write(device, os.path.join(staged, "sub", "new", self.name() + ".dat"))
                time.sleep(self.rng.uniform(0, 3))
                self.mkdir(device, os.path.join(live, "sub", "new"))
                self.rename(device, live, old)
                self.rename(device, staged, live)
                for version in (old, live):
                    self.write_later.append((device, os.path.join(version, "sub", "new")))
            elif how in ("link", "file") and below:
                # A folder renamed just after one was made in it, and a
                # link to it, or a file, left at its old name.
                src = self.rng.choice(below)
                made, dst = self.name(), os.path.join(os.path.dirname(src), self.name())
                self.mkdir(device, os.path.join(src, made))
                self.rename(device, src, dst)
                if how == "link":
                    os.symlink(os.path.basename(dst), os.path.join(device.root, src))
                    self.act(device, "link", src, dst)
                else:
                    self.write(device, src)
                self.write_later.append((device, os.path.join(dst, made)))
            elif how in ("swap", "moved-out") and len(below) > 1:
                one, other = self.rng.sample(below, 2)
                if (one + os.sep).startswith(other + os.sep) or (other + os.sep).startswith(one + os.sep):
                    return
                if how == "swap":
                    aside = os.path.join(os.path.dirname(one), self.name())
                    made = self.name()
                    self.mkdir(device, os.path.join(one, made))
                    self.rename(device, one, aside)
                    self.rename(device, other, one)
                    self.rename(device, aside, other)
                    self.write_later += [(device, one), (device, os.path.join(other, made))]
                else:
                    # Out of the synced folder, and another in its place.
                    out = os.path.join(self.work, "moved-out-%d" % self.serial)
                    os.rename(os.path.join(device.root, one), out)
                    self.act(device, "move out of the synced folder", one)
                    self.expected.removed_tree(one)
                    self.rename(device, other, one)
                    shutil.rmtree(out)
                    self.write_later.append((device, one))
            else:
                return
        except FileNotFoundError as e:
            self.act(device, "FAILED: %s" % e)
            raise Failure("%s: something the script made under %s and did not remove is gone from "
                          "the device that made it: %s" % (device.name, top, e))
        self.reused[how] = self.reused.get(how, 0) + 1

    def remove_links(self, device, top):
        """Takes away the links `reuse_names` left under `top`. A link is
        listed as not synced, which is right and not what a comparison
        checks."""
        for base, dirs, names in os.walk(os.path.join(device.root, top)):
            for n in dirs + names:
                path = os.path.join(base, n)
                if os.path.islink(path):
                    os.unlink(path)
                    self.act(device, "remove link", os.path.relpath(path, device.root))

    def out_of_reach(self, device, other, top):
        """A file taken for a while to where the device's client cannot
        follow it, and out again: into a folder whose name is not UTF-8, or
        is that of the folder beside it in the other accent form (neither
        ever syncs), or into a folder that cannot be read. Meanwhile it is
        gone from its place, and a client that takes that for a delete
        removes it on Hearth and on `other`: so `other`, which had it,
        must have it still when it comes out. One at a time on a device, in
        a top folder of its own, so that nothing else moves it."""
        if device.name in self.held:
            if self.rng.random() < 0.3:
                self.back_in_reach(device)
            return
        files, _ = self.expected.under(top)
        if len(files) < 8:
            self.write(device, os.path.join(top, self.name(), self.name() + ".dat"))
            return
        src = self.rng.choice(files)
        digest = self.expected.tree()[0][src]
        if self.digest_at(other, src) != digest:
            return
        how = self.rng.choice(["not-utf8", "other-accent", "unreadable"])
        self.serial += 1
        root = os.fsencode(device.root)
        dst = src
        if how == "unreadable":
            into = os.path.join(top, "closed-%d" % self.serial)
            self.write(device, os.path.join(into, "keep.dat"))
            dst = os.path.join(into, "moved-%d.dat" % self.serial)
            self.rename(device, src, dst)
            place = os.path.join(root, os.fsencode(into))
            os.chmod(place, 0)
            self.act(device, "take the rights from", into)
        else:
            if how == "not-utf8":
                name = b"held-\xff-%d" % self.serial
            else:
                beside = os.path.join(top, "caf\u00e9-%d" % self.serial)
                self.write(device, os.path.join(beside, "keep.dat"))
                name = ("cafe\u0301-%d" % self.serial).encode()
            place = os.path.join(root, os.fsencode(top), name)
            os.mkdir(place)
            os.rename(os.path.join(root, os.fsencode(src)), os.path.join(place, b"x"))
            self.act(device, "out of reach (%s)" % how, src, repr(name))
        self.held[device.name] = (how, other, src, dst, digest, place)

    def digest_at(self, device, rel):
        """The content a device has at a path, or None."""
        try:
            return file_sha(os.path.join(device.root, rel))
        except (FileNotFoundError, NotADirectoryError):
            return None

    def back_in_reach(self, device):
        """The end of what `out_of_reach` did on this device, if it did."""
        if device.name not in self.held:
            return
        how, other, src, dst, digest, place = self.held.pop(device.name)
        if digest not in (self.digest_at(other, src), self.digest_at(other, dst)):
            raise Failure("%s was out of %s's reach (%s) and is gone from %s, where nobody deleted it"
                          % (src, device.name, how, other.name))
        to = None
        if self.rng.random() < 0.7:
            to = os.path.join(src.split(os.sep)[0], self.name(), self.name() + ".dat")
            self.mkdir(device, os.path.dirname(to))
        if how == "unreadable":
            os.chmod(place, 0o755)
            self.act(device, "give the rights back to", os.fsdecode(place))
            if to:
                self.rename(device, dst, to)
        else:
            to = to or src
            os.rename(os.path.join(place, b"x"), os.path.join(os.fsencode(device.root), os.fsencode(to)))
            os.rmdir(place)
            self.act(device, "in reach again", src, to)
            if to != src:
                self.expected.moved(src, to)
        self.reused[how] = self.reused.get(how, 0) + 1

    # -- checks --

    def check_received(self, device, own_tops):
        """While not settled: every file a device holds that it only
        receives (everything outside the top folders the script writes on
        that very device) is whole content the script wrote, or empty.

        Whole, because a download becomes visible only when complete (I4)
        and an upload is of a file at rest. Empty is let through and
        counted: an in-place overwrite on the writing device truncates
        the file first, and a client may fairly see it at rest in that
        instant. Half of a content is neither."""
        files, _ = snapshot(device.root)
        for path, digest in files.items():
            if any(path == t or path.startswith(t + os.sep) for t in own_tops):
                continue
            if self.written.knows(digest):
                continue
            if digest == sha(b""):
                self.empties_seen += 1
                continue
            raise Failure(
                "%s holds, in a file it only receives, content the script never wrote "
                "(half written, or invented): %s (%s)" % (device.name, path, digest[:12])
            )

    def approve_if_asked(self, device, status):
        """The mass-change guard asks before many files are removed or
        overwritten at once. The script is the person here, and says yes
        only to what it did itself: at most as many files as it removed
        or overwrote since the last settle. Anything more is a removal
        the engine should not have planned, and fails the run."""
        if not (status and status["state"] == "stopped" and status["mass_change"]):
            return
        n = sum(m["count"] for m in status["mass_change"])
        mine = self.expected.destroyed
        if n > mine:
            raise Failure(
                "%s asks before %d files are removed or overwritten, but the script removed or "
                "overwrote only %d since the last settle: %s"
                % (device.name, n, mine, json.dumps(status["mass_change"])[:600])
            )
        log("%s asks before %d files are removed or overwritten (the script did %d); approved"
            % (device.name, n, mine))
        self.approvals += 1
        device.cmd("approve")

    def adopt_new_account_folders(self, snaps):
        """At the first settle: Hearth makes a few empty folders in every new
        account (Documents, Photos, ...; Hearth's starter folders, since
        main 37c7a55da). Those, empty, at the top and the same on every
        device, are taken into the record as if the script had made them.
        Anything else (a file, a folder below another, devices that
        differ) means the account is not the empty one made for this run,
        and the run stops before it changes anything."""
        files = set().union(*(set(s[0]) for s in snaps))
        folders = set().union(*(s[1] for s in snaps))
        if files or any(os.sep in f for f in folders) or any(s[1] != folders for s in snaps):
            raise Failure(
                "the account is not the empty one made for this run: the devices hold %s"
                % sorted(files | folders)[:8]
            )
        for f in sorted(folders):
            self.expected.made_folder(f)
        log("the new account's own folders, taken into the record: %s" % ", ".join(sorted(folders)))

    def settle(self, devices, timeout=None, expect_problems=False, expect_conflicts=False):
        """Waits until every device says it is up to date and holds exactly
        the expected tree; then checks that nothing is left out. What the
        devices hold is compared with what the script did, not with each
        other alone: a change lost on every device alike is still lost."""
        timeout = timeout or self.args.settle_timeout
        deadline = time.time() + timeout
        calm = 0
        wrong = 0
        last = None
        while time.time() < deadline:
            states = [d.status() for d in devices]
            last = states
            for d, s in zip(devices, states):
                self.approve_if_asked(d, s)
            if all(s and s["state"] == "up_to_date" and s["in_flight"] == 0 for s in states):
                calm += 1
            else:
                calm = 0
            if calm >= 2:
                want = without(self.expected.tree(), self.self_checked)
                snaps = [snapshot(d.root) for d in devices]
                if self.first_settle and any(s != ({}, set()) for s in snaps):
                    self.adopt_new_account_folders(snaps)
                    want = without(self.expected.tree(), self.self_checked)
                agree = all(s == snaps[0] for s in snaps[1:])
                as_expected = all(without(s, self.self_checked) == want for s in snaps)
                if agree and as_expected:
                    # Still calm after the folders were read?
                    states = [d.status() for d in devices]
                    if all(s and s["state"] == "up_to_date" for s in states):
                        for d, s in zip(devices, states):
                            if s["problems"] and not expect_problems:
                                raise Failure("%s lists as not synced: %s" % (d.name, s["problems"][:5]))
                            # Conflict copies stay listed; only new
                            # ones since the last settle count.
                            known = self.conflicts_seen.get(d.name, 0)
                            if len(s["conflicts"]) > known and not expect_conflicts:
                                raise Failure("%s made conflict copies: %s" % (d.name, s["conflicts"][known:][:5]))
                            self.conflicts_seen[d.name] = len(s["conflicts"])
                        self.first_settle = False
                        self.expected.settled()
                        return snaps[0]
                # Calm, agreeing with each other, and not what the script
                # did: sync has settled on a tree that lost or altered
                # something. A device that has not yet seen a change of
                # the script's cannot look like this (the device the
                # script wrote on then differs from the others), so a
                # few looks in a row are enough to say so without
                # waiting out the whole time.
                wrong = wrong + 1 if agree and not as_expected else 0
                if wrong >= 5:
                    break
                calm = 0
            time.sleep(2)
        want = without(self.expected.tree(), self.self_checked)
        detail = ""
        for d in devices:
            got = without(snapshot(d.root), self.self_checked)
            if got != want:
                detail += "\n%s against what the script did (device | script):\n%s" % (
                    d.name, describe_difference(got, want, first="the device", second="the script's record"))
        if wrong >= 5:
            raise Failure("the devices settled on a tree that is not what the script did:%s" % detail)
        raise Failure(
            "not settled after %d s; states: %s%s"
            % (timeout, [(s or {}).get("state") for s in (last or [])], detail or "\n(the trees are as expected)")
        )

    def sabotage(self, device, top):
        """Does, behind the script's own record, what a faulty engine
        would do to the files under `top` on a device that only receives
        them. Sync then spreads it faithfully, every device agrees, and
        only the comparison with what the script did can tell. The run
        must fail; `--sabotage` exists to show that it does."""
        files, _ = self.expected.under(top)
        kind = self.args.sabotage
        if kind == "delete-behind":
            os.remove(os.path.join(device.root, files[0]))
            log("sabotage: %s removed on %s behind the script's back" % (files[0], device.name))
        elif kind == "edit-behind":
            self.put(os.path.join(device.root, files[0]), size=1234, in_place=False)
            log("sabotage: %s overwritten on %s behind the script's back" % (files[0], device.name))
        else:
            gone = files[: max(60, len(files) * 2 // 3)]
            for p in gone:
                os.remove(os.path.join(device.root, p))
            log("sabotage: %d files removed on %s behind the script's back" % (len(gone), device.name))

    # -- stages --

    def bulk_tree(self, device, top, total):
        """About `total` bytes of new files under `top`, written on one
        device: half in three large files, a third in files of 4 to 40
        MiB, the rest in small files across nested folders. Returns the
        large files' paths (edited later in the stage)."""
        folders = [top]
        for _ in range(60):
            parent = self.rng.choice(folders)
            if parent.count(os.sep) - top.count(os.sep) < 4:
                folders.append(os.path.join(parent, self.name()))
        for f in folders:
            self.mkdir(device, f)
        large = []
        for i in range(3):
            path = os.path.join(top, "large-%d.bin" % i)
            self.write(device, path, size=total // 6, in_place=False)
            large.append(path)
        left = total // 3
        while left > 0:
            size = min(left, self.rng.randrange(4 << 20, 40 << 20))
            self.write(device, os.path.join(self.rng.choice(folders), self.name() + ".bin"),
                       size=size, in_place=False)
            left -= size
        left = total - total // 2 - total // 3
        while left > 0:
            size = min(left, self.rng.randrange(0, 256 << 10))
            self.write(device, os.path.join(self.rng.choice(folders), self.name() + ".dat"), size=size)
            left -= max(size, 1)
        return large

    def transfer_faults(self, a, b, relay, kills, cuts, until, own=(("bulk-a",), ("bulk-b",)),
                        check=True, relays=None):
        """While transfers run: kill -9 of a and of b, and cuts of a's line
        (the relay), spread over the transfer, each only while the device
        has an operation in flight, so each one lands in the middle of a
        transfer. Checks between them that what each device only receives
        is whole. Ends when every fault was made, or at `until`."""
        plan = ["kill-a"] * kills + ["kill-b"] * (kills // 2) + ["cut"] * cuts
        self.rng.shuffle(plan)
        done = {"kill-a": 0, "kill-b": 0, "cut": 0}
        for fault in plan:
            device = b if fault == "kill-b" else a
            # Both devices up to date with nothing in flight for ten looks in
            # a row (five seconds): the transfers are over, and no fault can
            # land in one. One device alone at rest says nothing: the
            # receiver rests while the sender is still hashing. No shorter
            # limit than `until`: a first scan of 50 GiB hashes for many
            # minutes before the first transfer starts.
            other = a if device is b else b
            idle = 0
            while time.time() < until and idle < 10:
                s = device.status()
                if s and s["in_flight"] > 0:
                    break
                o = other.status()
                rest = all(x and x["state"] == "up_to_date" and x["in_flight"] == 0 for x in (s, o))
                idle = idle + 1 if rest else 0
                time.sleep(0.5)
            else:
                log("bulk: %s found nothing in flight; the transfers are done" % device.name)
                break
            in_group = False
            if self.args.faults_in_groups:
                # The fault waits for a grouped request of the device (a
                # cut: of either device): a batch sent or read, or a chunk,
                # written to its trace within the last second. It is then
                # made at once, so it falls among the requests that go
                # together, or between two of them.
                watch = [a, b] if fault == "cut" else [device]
                looks = 0
                while time.time() < until:
                    if any(self.grouped_now(d) for d in watch):
                        in_group = True
                        break
                    looks += 1
                    if looks % 20 == 0 and all(
                            x and x["state"] == "up_to_date" and x["in_flight"] == 0
                            for x in (a.status(), b.status())):
                        break
                    time.sleep(0.05)
                time.sleep(self.rng.uniform(0.0, 0.2))
            else:
                time.sleep(self.rng.uniform(1.0, 8.0))
            if fault == "cut":
                self.rng.choice(relays or [relay]).cut(self.rng.uniform(3, 15))
            else:
                device.kill()
                time.sleep(self.rng.uniform(0.5, 3.0))
                device.start()
            done[fault] += 1
            if in_group:
                self.faults_in_groups[fault] = self.faults_in_groups.get(fault, 0) + 1
            log("faults: %s in the middle of a transfer%s (%s)" % (
                fault, ", a grouped request under way" if in_group else "", done))
            if check:
                self.check_received(a, list(own[0]))
                self.check_received(b, list(own[1]))
        return done

    def stage_bulk(self, a, b, relay):
        total = self.args.bulk_gib << 30
        log("bulk: %d GiB of new files, half written on a and half on b, synced both ways"
            % self.args.bulk_gib)
        t0 = time.time()
        up0 = relay.upstream_bytes
        down0 = relay.downstream_bytes
        large_a = self.bulk_tree(a, "bulk-a", total // 2)
        large_b = self.bulk_tree(b, "bulk-b", total - total // 2)
        log("bulk: written in %.0f s (%d files); faults while it moves" % (
            time.time() - t0, len(self.expected.files)))
        timeout = self.args.bulk_settle_timeout
        done = self.transfer_faults(a, b, relay, self.args.bulk_kills, self.args.bulk_cuts,
                                    t0 + timeout)
        if done["kill-a"] == 0 or done["cut"] == 0:
            raise Failure("bulk: the transfers ended before a kill and a cut could land in them: %s" % done)
        snap = self.settle([a, b], timeout=timeout)
        took = time.time() - t0
        size = sum(os.path.getsize(os.path.join(a.root, p)) for p in snap[0])
        log("bulk: %d files, %d folders, %.2f GiB equal by SHA-256 on both devices after %.0f s "
            "(%s; a sent %.2f GiB and received %.2f GiB through the relay)" % (
                len(snap[0]), len(snap[1]), size / (1 << 30), took, done,
                (relay.upstream_bytes - up0) / (1 << 30), (relay.downstream_bytes - down0) / (1 << 30)))
        log("bulk: creates, edits, renames, moves and deletes on both sides, a large file "
            "replaced on each, with a kill and a cut in the middle")
        t1 = time.time()
        self.write(a, large_a[0], size=(total // 6) + 12345, in_place=False)
        self.write(b, large_b[0], size=(total // 6) - 12345, in_place=False)
        self.rename(a, large_a[1], os.path.join("bulk-a", "renamed-large.bin"))
        self.remove(b, large_b[2])
        for _ in range(4):
            self.churn(a, "bulk-a", 60)
            self.churn(b, "bulk-b", 60)
        files, folders = self.expected.under("bulk-a")
        movable = [f for f in folders[1:] if f.count(os.sep) == 1]
        if movable:
            self.rename(a, movable[0], os.path.join("bulk-a", self.name() + "-moved"))
        self.transfer_faults(a, b, relay, 1, 1, t1 + timeout)
        self.settle([a, b], timeout=timeout)
        log("bulk: after the changes, both equal to the script's record (%.0f s)" % (time.time() - t1))
        for d in (a, b):
            d.stop()
            d.start()
        snap = self.settle([a, b], timeout=timeout)
        # The last word, file by file: every file on each device hashed
        # again and compared with what the script wrote at that path.
        want = self.expected.tree()[0]
        for d in (a, b):
            for p, digest in want.items():
                got = file_sha(os.path.join(d.root, p))
                if got != digest:
                    raise Failure("bulk: %s holds %s with %s, the script wrote %s" % (
                        d.name, p, got[:12], digest[:12]))
        size = sum(os.path.getsize(os.path.join(a.root, p)) for p in snap[0])
        log("bulk: passed: %d files (%.2f GiB) hashed on both devices after a restart, each equal "
            "to what the script wrote; %.0f s in all" % (len(want), size / (1 << 30), time.time() - t0))

    # -- the soak (docs/sync.md 7.10) --

    def health(self, device):
        """One device's resident memory (MiB), open file handles and state
        database size (bytes), for the soak's record."""
        db = 0
        for base, _, names in os.walk(device.home):
            for n in names:
                if n.startswith("state.db"):
                    db += os.path.getsize(os.path.join(base, n))
        if isinstance(device, DockerDevice):
            pids = device.pids()
            if not pids:
                return (-1, -1, db)
            r = subprocess.run(device.exec_args(
                "sh", "-c", "grep VmRSS /proc/%d/status; ls /proc/%d/fd | wc -l" % (pids[0], pids[0])),
                capture_output=True, text=True, timeout=60)
            lines = r.stdout.split("\n")
            rss = int(lines[0].split()[1]) // 1024 if lines and lines[0].startswith("VmRSS") else -1
            fds = int(lines[1]) if len(lines) > 1 and lines[1].strip().isdigit() else -1
            return (rss, fds, db)
        pid = device.proc.pid
        rss = -1
        with open("/proc/%d/status" % pid) as f:
            for line in f:
                if line.startswith("VmRSS:"):
                    rss = int(line.split()[1]) // 1024
        return (rss, len(os.listdir("/proc/%d/fd" % pid)), db)

    def stage_soak(self, a, b, relay_a, relay_b):
        """Continuous random changes on both devices (b on a second machine
        with --peer-image) for `--soak-hours`, with cuts of either line,
        kills of a and reboots of b at random, and names used again at
        once (`reuse_names`) and files taken out of a client's reach for a
        while (`out_of_reach`); every `--soak-period`
        seconds both settle and are compared with the script's record, and
        each device's memory, file handles and database size are written
        to soak.csv in the run's folder. Any violation ends the soak
        (docs/sync.md 7.10)."""
        end = time.time() + self.args.soak_hours * 3600
        period = self.args.soak_period
        csv = open(os.path.join(self.work, "soak.csv"), "a", buffering=1)
        csv.write("time,round,a_rss_mib,a_fds,a_db_bytes,b_rss_mib,b_fds,b_db_bytes,faults\n")
        self.mkdir(a, "soak-a")
        self.mkdir(b, "soak-b")
        self.mkdir(a, "held-a")
        self.mkdir(b, "held-b")
        log("soak: %.1f hours of changes on both machines, compared every %d s; seed %d" % (
            self.args.soak_hours, period, self.args.seed))
        rounds = 0
        while time.time() < end:
            t = time.time()
            faults = []
            while time.time() < min(t + period, end):
                self.churn(a, "soak-a", self.rng.randrange(1, 20))
                self.churn(b, "soak-b", self.rng.randrange(1, 20))
                if self.rng.random() < 0.5:
                    self.reuse_names(a, "soak-a")
                if self.rng.random() < 0.5:
                    self.reuse_names(b, "soak-b")
                self.out_of_reach(a, b, "held-a")
                self.out_of_reach(b, a, "held-b")
                r = self.rng.random()
                if r < 0.04:
                    self.rng.choice([relay_a, relay_b]).cut(self.rng.uniform(3, 60))
                    faults.append("cut")
                elif r < 0.06:
                    a.kill()
                    time.sleep(self.rng.uniform(0.5, 3))
                    a.start()
                    faults.append("kill-a")
                elif r < 0.08:
                    b.kill()
                    time.sleep(self.rng.uniform(0.5, 3))
                    b.start()
                    faults.append("reboot-b")
                time.sleep(self.rng.uniform(5, 60))
            self.back_in_reach(a)
            self.back_in_reach(b)
            self.remove_links(a, "soak-a")
            self.remove_links(b, "soak-b")
            self.settle([a, b], timeout=self.args.settle_timeout)
            rounds += 1
            ha, hb = self.health(a), self.health(b)
            csv.write("%s,%d,%d,%d,%d,%d,%d,%d,%s\n" % (
                time.strftime("%Y-%m-%dT%H:%M:%S"), rounds, *ha, *hb, "+".join(faults) or "-"))
            log("soak: round %d equal to the script's record (%d files); a %s, b %s; faults %s; "
                "names used again and files out of reach %s" % (
                    rounds, len(self.expected.files), ha, hb, faults or "none", self.reused))
        log("soak: passed: %d rounds over %.0f hours" % (rounds, self.args.soak_hours))

    # -- the big stage: phase 2's proof (Hearth's
    #    docs/plans/sync-real-folders.md) --

    def put_streamed(self, device, rel, size):
        """A new file too large to hold, written in blocks beside its
        place and renamed over it; recorded as `write` records it."""
        path = os.path.join(device.root, rel)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        tmp = os.path.join(self.work, "staging-big")
        h = hashlib.sha256()
        ident, blocks = self.written.new_streamed(size, self.args.compressible)
        with open(tmp, "wb") as f:
            for block in blocks:
                h.update(block)
                f.write(block)
        digest = h.hexdigest()
        self.written.note(digest, (ident, size))
        os.replace(tmp, path)
        self.act(device, "write %s" % digest[:12], rel)
        self.expected.wrote(rel, digest)
        return digest

    def edit_inside(self, device, rel, offset, length):
        """`length` new bytes written over a file at `offset`, in place,
        as a program that edits part of a large file does."""
        path = os.path.join(device.root, rel)
        data = self.written.new(length)
        with open(path, "r+b") as f:
            f.seek(offset)
            f.write(data)
            f.flush()
            os.fsync(f.fileno())
        digest = file_sha(path)
        self.written.note(digest, ("edit", rel))
        self.act(device, "edit %d bytes at %d, now %s" % (length, offset, digest[:12]), rel)
        self.expected.wrote(rel, digest)
        return digest

    def trace_mark(self, device):
        path = device.env.get("HEARTH_SYNC_TRACE")
        return os.path.getsize(path) if path and os.path.exists(path) else 0

    def trace_calls(self, device, start):
        """The Hearth requests in a device's trace from byte `start`: how
        many of each, and the file bytes moved by chunks and reads."""
        counts, moved = {}, {}
        with open(device.env["HEARTH_SYNC_TRACE"], "rb") as f:
            f.seek(start)
            for raw in f:
                parts = raw.decode("utf-8", "replace").split(" ", 3)
                if len(parts) < 3 or parts[1] != "hearth" or parts[2] == "send":
                    continue
                name = parts[2]
                counts[name] = counts.get(name, 0) + 1
                m = re.search(r" \+(\d+)", parts[3] if len(parts) > 3 else "")
                if m and name in ("blocks_chunk", "upload_chunk", "read"):
                    moved[name] = moved.get(name, 0) + int(m.group(1))
        return counts, moved

    def grouped_now(self, device):
        """Whether a device's trace gained a grouped request since the last
        look: a batch sent or read, or a chunk of a large file (those go
        several at once), written within the last second. Read from where
        the last look ended, not from the file's end: a batch read is one
        line followed by hundreds of the disk's, so its line is soon far
        from the end."""
        path = device.env.get("HEARTH_SYNC_TRACE")
        try:
            with open(path, "rb") as f:
                f.seek(0, 2)
                end = f.tell()
                start = self.trace_looked.get(device.name, end)
                # After a long gap between looks only the last part counts.
                f.seek(max(min(start, end), end - (1 << 20)))
                new = f.read().decode("utf-8", "replace")
                self.trace_looked[device.name] = end
        except (OSError, TypeError):
            return False
        now_ms = time.time() * 1000
        for line in new.splitlines():
            parts = line.split(" ", 4)
            if len(parts) < 3 or not parts[0].isdigit() or now_ms - int(parts[0]) > 1000:
                continue
            name = parts[3] if parts[2] == "send" and len(parts) > 3 else parts[2]
            if parts[1] == "hearth" and name in ("batch_files", "batch_read", "blocks_chunk",
                                                 "upload_chunk"):
                return True
        return False

    def groups_hit(self, device):
        """From a device's trace: the grouped requests a fault landed in.
        A batch sent whose answer never came (the process was killed with
        it in flight: its `send` line has no answer line), and the batches
        and grouped reads whose answer says a file was lost (the line was
        cut). Chunks sent together have no `send` line, so a kill among
        them does not show here; a cut does, as a lost answer."""
        sent, killed, cut = {}, 0, {"batch_files": 0, "batch_read": 0, "chunk": 0}
        with open(device.env["HEARTH_SYNC_TRACE"], "rb") as f:
            for raw in f:
                parts = raw.decode("utf-8", "replace").rstrip("\n").split(" ", 3)
                if len(parts) < 4 or parts[1] != "hearth":
                    continue
                name, rest = parts[2], parts[3]
                if name == "send":
                    if rest.startswith("batch_files "):
                        sent[rest] = sent.get(rest, 0) + 1
                    continue
                call, _, answer = rest.partition(" -> ")
                if name == "batch_files":
                    key = "batch_files " + call
                    if sent.get(key):
                        sent[key] -= 1
                    if "Lost(" in answer:
                        cut["batch_files"] += 1
                elif name == "batch_read" and "Lost(" in answer:
                    cut["batch_read"] += 1
                elif name in ("blocks_chunk", "upload_chunk") and "Lost(" in answer:
                    cut["chunk"] += 1
        killed = sum(sent.values())
        return killed, cut

    WRITES = ("create_file", "replace_content", "make_folder", "move", "copy", "delete_file",
              "delete_folder", "upload_start", "upload_chunk", "upload_finish", "blocks_start",
              "blocks_chunk", "blocks_finish", "batch_files")

    def stage_big(self, a, b, relay_a, relay_b):
        """Phase 2's proof: a generated folder of `--big-gib` GiB (by
        default 200,000 small files, media files of 4 to 40 MiB, and files
        of 4, 5, 10 and 20 GiB at 50 GiB) written on a, synced up and down
        to b on a second machine (a container), with kills of a, reboots
        of b's machine and cuts of both lines in the middle of transfers;
        then a 10 GiB folder renamed on a, which must cost one request and
        no transfer; then 1 MiB changed inside the 4 GiB file on b, which
        must move a few chunks up and down, not the file; then new files
        on b, with faults, the other way; every file hashed on both
        devices against what the script wrote, and on Hearth's storage."""
        total = self.args.big_gib << 30
        scale = total / (50 << 30)
        large = [("l4", int((4 << 30) * scale)), ("l5", int((5 << 30) * scale)),
                 ("l10", int((10 << 30) * scale)), ("l20", int((20 << 30) * scale))]
        smalls = self.args.big_small_files
        log("big: %d GiB on a (%d small files, media, files of %s), up and down to b on another "
            "machine" % (self.args.big_gib, smalls, ", ".join("%.1f GiB" % (n / (1 << 30)) for _, n in large)))
        t0 = time.time()
        self.mkdir(a, "big")
        for i in range(smalls):
            if i % 100 == 0:
                self.mkdir(a, os.path.join("big", "small", "d%04d" % (i // 100)))
            rel = os.path.join("big", "small", "d%04d" % (i // 100), "s%06d.dat" % i)
            self.write(a, rel, size=self.rng.randrange(0, 16 << 10), in_place=True)
        for folder, size in large:
            self.put_streamed(a, os.path.join("big", folder, "large-%s.bin" % folder[1:]), size)
        media_left = total - sum(n for _, n in large) - smalls * (8 << 10)
        k = 0
        while media_left > 0:
            size = min(media_left, self.rng.randrange(4 << 20, 40 << 20))
            k += 1
            self.put_streamed(a, os.path.join("big", "media", "m%04d.bin" % k), size)
            media_left -= size
        log("big: written in %.0f s (%d files)" % (time.time() - t0, len(self.expected.files)))
        timeout = self.args.bulk_settle_timeout
        done = self.transfer_faults(a, b, relay_a, self.args.bulk_kills, self.args.bulk_cuts,
                                    t0 + timeout, own=(("big",), ()), check=False,
                                    relays=[relay_a, relay_b])
        if done["kill-a"] == 0 or done["cut"] == 0:
            raise Failure("big: the transfers ended before a kill and a cut could land in them: %s" % done)
        snap = self.settle([a, b], timeout=timeout)
        size = sum(os.path.getsize(os.path.join(a.root, p)) for p in snap[0])
        log("big: %d files, %.2f GiB equal by SHA-256 on both machines and to the script's record "
            "after %.0f s (%s; %d reboots of b; a sent %.2f GiB, b received %.2f GiB)" % (
                len(snap[0]), size / (1 << 30), time.time() - t0, done, getattr(b, "reboots", 0),
                relay_a.upstream_bytes / (1 << 30), relay_b.downstream_bytes / (1 << 30)))
        self.big_progress("%.2f GiB equal on both machines" % (size / (1 << 30)), snap)
        if self.args.faults_in_groups:
            hit = self.faults_in_groups
            log("big: faults made with a grouped request under way: %s" % hit)
            if not (hit.get("kill-a") and hit.get("kill-b") and hit.get("cut")):
                raise Failure("big: no kill of each device and no cut fell among the grouped "
                              "requests: %s" % hit)
        if self.args.trace:
            # Where the faults landed among the grouped transfers: read
            # from the traces, for the record of the proof.
            for d in (a, b):
                killed, cut = self.groups_hit(d)
                log("big: %s: %d batches were in flight when it was killed; lost to a cut line: "
                    "%d batches sent, %d batches read, %d chunks" % (
                        d.name, killed, cut["batch_files"], cut["batch_read"], cut["chunk"]))

        # A 10 GiB folder renamed: one request, no transfer.
        marks = [self.trace_mark(d) for d in (a, b)]
        bytes0 = (relay_a.upstream_bytes, relay_b.downstream_bytes)
        t1 = time.time()
        self.rename(a, os.path.join("big", "l10"), os.path.join("big", "l10-renamed"))
        self.settle([a, b], timeout=timeout)
        (ca, _), (cb, mb) = (self.trace_calls(a, marks[0]), self.trace_calls(b, marks[1]))
        writes_a = {n: c for n, c in ca.items() if n in self.WRITES}
        writes_b = {n: c for n, c in cb.items() if n in self.WRITES}
        sent = relay_a.upstream_bytes - bytes0[0]
        got = relay_b.downstream_bytes - bytes0[1]
        log("big: the %.1f GiB folder renamed in %.0f s: a's writes %s, b's writes %s, b's reads %s; "
            "%d bytes up from a, %d bytes down to b" % (large[2][1] / (1 << 30), time.time() - t1,
                                                        writes_a, writes_b, cb.get("read", 0), sent, got))
        if (writes_a != {"move": 1} or writes_b or cb.get("read", 0) or cb.get("batch_read", 0)
                or cb.get("manifest", 0)):
            raise Failure("big: a folder rename cost more than one request: a %s, b %s %s"
                          % (writes_a, writes_b, mb))
        if sent > (4 << 20) or got > (4 << 20):
            raise Failure("big: a folder rename moved file bytes: %d up, %d down" % (sent, got))

        # 1 MiB changed inside the 4 GiB file, on b: a few chunks up, a
        # few ranges down.
        marks = [self.trace_mark(d) for d in (a, b)]
        bytes0 = (relay_b.upstream_bytes, relay_a.downstream_bytes)
        t2 = time.time()
        big4 = os.path.join("big", "l4", "large-4.bin")
        self.edit_inside(b, big4, large[0][1] // 2, 1 << 20)
        self.settle([a, b], timeout=timeout)
        (ca, ma), (cb, mb) = (self.trace_calls(a, marks[0]), self.trace_calls(b, marks[1]))
        up = relay_b.upstream_bytes - bytes0[0]
        down = relay_a.downstream_bytes - bytes0[1]
        log("big: 1 MiB changed inside the %.1f GiB file in %.0f s: b sent %d chunks (%d bytes; "
            "%d on the line), a asked %d manifest and %d ranges (%d bytes; %d on the line)" % (
                large[0][1] / (1 << 30), time.time() - t2, cb.get("blocks_chunk", 0),
                mb.get("blocks_chunk", 0), up, ca.get("manifest", 0), ca.get("read", 0),
                ma.get("read", 0), down))
        if not 1 <= cb.get("blocks_chunk", 0) <= 4 or cb.get("upload_chunk", 0):
            raise Failure("big: the change went up as %s, not a few chunks" % cb)
        if ca.get("manifest", 0) != 1 or ma.get("read", 0) > 4 * (8 << 20):
            raise Failure("big: the change came down as %s %s, not a few ranges" % (ca, ma))
        if up > 40 << 20 or down > 48 << 20:
            raise Failure("big: the change moved %d bytes up and %d down" % (up, down))

        # The other way, with faults: new files written on b.
        t3 = time.time()
        self.mkdir(b, "big-b")
        left = total // 20
        k = 0
        while left > 0:
            size = min(left, self.rng.randrange(4 << 20, 400 << 20))
            k += 1
            self.put_streamed(b, os.path.join("big-b", "b%04d.bin" % k), size)
            left -= size
        done = self.transfer_faults(a, b, relay_a, 2, 2, t3 + timeout, own=((), ("big-b",)),
                                    check=False, relays=[relay_a, relay_b])
        self.settle([a, b], timeout=timeout)
        log("big: %.1f GiB the other way (b to a) with %s, equal in %.0f s" % (
            (total // 20) / (1 << 30), done, time.time() - t3))

        # The last word: both restarted, every file hashed on both, and
        # Hearth's own copy of every file. Peak memory before the restart:
        # a new process starts its count again.
        peak = (self.peak_memory(a), b.peak_memory() if isinstance(b, DockerDevice) else -1)
        for d in (a, b):
            d.stop()
            d.start()
        snap = self.settle([a, b], timeout=timeout)
        self.check_hearth_storage(snap[0])
        size = sum(os.path.getsize(os.path.join(a.root, p)) for p in snap[0])
        log("big: passed: %d files (%.2f GiB) equal on both machines, on Hearth and to the "
            "script's record; %.0f s in all; peak memory before the last restart a %d MiB, "
            "b %d MiB" % (len(snap[0]), size / (1 << 30), time.time() - t0, peak[0], peak[1]))

    def big_progress(self, what, snap):
        """A line for the coordinator's report, in the run's log."""
        log("big: milestone: %s (%d files)" % (what, len(snap[0])))

    def check_hearth_storage(self, files):
        """Every file's bytes in Hearth's storage (`--hearth-files`: the
        folder of the account's files on the server's disk) hash as the
        script wrote them."""
        store = self.args.hearth_files
        if not store:
            log("big: Hearth's storage not checked (no --hearth-files)")
            return
        # The account's own folder in the store: the one that holds the
        # stage's top folder as the devices do (a few levels down).
        root = None
        for base, dirs, _ in os.walk(store):
            if os.path.isdir(os.path.join(base, "big", "media")):
                root = base
                break
            if base.count(os.sep) - store.count(os.sep) >= 4:
                dirs.clear()
        if root is None:
            raise Failure("big: no folder of the account's files found in %s" % store)
        for p, digest in files.items():
            got = file_sha(os.path.join(root, p))
            if got != digest:
                raise Failure("big: Hearth's storage holds %s with %s, the script wrote %s"
                              % (p, got[:12], digest[:12]))
        log("big: Hearth's storage holds all %d files, each with the bytes the script wrote" % len(files))

    def peak_memory(self, device):
        """The client process's peak resident memory, in MiB (VmHWM)."""
        with open("/proc/%d/status" % device.proc.pid) as f:
            for line in f:
                if line.startswith("VmHWM:"):
                    return int(line.split()[1]) // 1024
        return -1

    def stage_scale(self, a, b):
        """The budgets of docs/sync.md 7.9 at `--scale-files` files: the
        first sync up from a and down to b, each client's peak memory, and
        a restart of both (the rescan of every file) until both are up to
        date again. Small generated files in folders of a hundred, so the
        time is the engine's and not the network's."""
        n = self.args.scale_files
        log("scale: %d files up from a, down to b" % n)
        marks = [self.trace_mark(d) for d in (a, b)] if self.args.trace else None
        t0 = time.time()
        for i in range(n):
            rel = os.path.join("scale", "f%04d" % (i // 100), "s%06d.dat" % i)
            self.write(a, rel, size=self.rng.randrange(0, 2048), in_place=True)
        written = time.time() - t0
        snap = self.settle([a, b], timeout=self.args.bulk_settle_timeout)
        first = time.time() - t0 - written
        mem = (self.peak_memory(a), self.peak_memory(b))
        log("scale: %d files written in %.0f s; both up to date and equal %.0f s later "
            "(%.0f files a second); peak memory a %d MiB, b %d MiB" % (
                len(snap[0]), written, first, len(snap[0]) / max(first, 1), mem[0], mem[1]))
        if marks:
            # With --trace: the requests each device made for the first
            # sync, by kind (the figure the batches and the parallel
            # transfers are judged by, docs/performance.md).
            for d, mark in zip((a, b), marks):
                counts, _ = self.trace_calls(d, mark)
                log("scale: %s made %d requests: %s" % (
                    d.name, sum(counts.values()),
                    ", ".join("%s %d" % kv for kv in sorted(counts.items()))))
        t1 = time.time()
        for d in (a, b):
            d.stop()
            d.start()
        self.settle([a, b], timeout=self.args.bulk_settle_timeout)
        log("scale: restart of both, rescan of %d files, up to date again after %.0f s; "
            "peak memory a %d MiB, b %d MiB; passed" % (
                len(snap[0]), time.time() - t1, self.peak_memory(a), self.peak_memory(b)))

    def stage_slowline(self, a, b, relay_a, relay_b):
        """A slow line both ways (`--line-kib`, 16 by default: the slowest
        line the client's time limits wait for): `--slow-files` small files
        and `--slow-large` of 3 MiB up from a and down to b, with several requests
        under way at once on the one line. Each request's time limit must
        allow for the line it shares (review of 2026-12-10, M1): if every
        request were given the whole line's time, four at once would all
        time out, be sent again, and never end."""
        rate = self.args.line_kib << 10
        n = self.args.slow_files
        log("slowline: %d small files and %d of 3 MiB up from a, down to b, both lines at %d KiB/s" % (
            n, self.args.slow_large, self.args.line_kib))
        relay_a.set_rate(rate)
        relay_b.set_rate(rate)
        marks = [self.trace_mark(d) for d in (a, b)] if self.args.trace else None
        t0 = time.time()
        for i in range(n):
            rel = os.path.join("slow", "f%03d" % (i // 100), "s%05d.dat" % i)
            self.write(a, rel, size=self.rng.randrange(self.args.slow_min, self.args.slow_max), in_place=True)
        for i in range(self.args.slow_large):
            self.write(a, os.path.join("slow", "large%d.bin" % i), size=3 << 20, in_place=False)
        snap = self.settle([a, b], timeout=self.args.bulk_settle_timeout)
        took = time.time() - t0
        relay_a.set_rate(None)
        relay_b.set_rate(None)
        log("slowline: %d files equal on both machines after %.0f s; a sent %.1f MiB, b received %.1f MiB" % (
            len(snap[0]), took, relay_a.upstream_bytes / 2**20, relay_b.downstream_bytes / 2**20))
        if marks:
            for d, mark in zip((a, b), marks):
                counts, _ = self.trace_calls(d, mark)
                log("slowline: %s made %d requests: %s" % (
                    d.name, sum(counts.values()),
                    ", ".join("%s %d" % kv for kv in sorted(counts.items()))))
        log("slowline: passed")

    def stage_basic(self, a, b):
        n = self.args.files
        log("basic: %d files up from a, down to b" % n)
        t0 = time.time()
        self.populate(a, "a-side", n)
        # Two files large enough for an upload session.
        self.write(a, os.path.join("a-side", "session-1.bin"), size=9 << 20, in_place=False)
        self.write(a, os.path.join("a-side", "session-2.bin"), size=21 << 20, in_place=False)
        snap = self.settle([a, b])
        log("basic: %d files, %d folders as written, on both after %.0f s" % (len(snap[0]), len(snap[1]), time.time() - t0))
        if self.args.sabotage:
            self.sabotage(b, "a-side")
            self.settle([a, b])
            raise Unnoticed("the sabotage (%s) went unnoticed" % self.args.sabotage)
        log("basic: a second tree up from b")
        self.populate(b, "b-side", max(50, n // 10))
        self.settle([a, b])
        log("basic: edits, renames, moves, deletes on both sides")
        for _ in range(3):
            self.churn(a, "a-side", max(40, n // 20))
            self.churn(b, "b-side", max(20, n // 40))
            self.settle([a, b])
        log("basic: a folder with everything in it renamed, then moved")
        self.rename(a, "a-side", "a-renamed")
        self.settle([a, b])
        self.mkdir(a, os.path.join("deep", "er"))
        self.rename(a, "a-renamed", os.path.join("deep", "er", "a-side"))
        self.settle([a, b])
        self.rename(a, os.path.join("deep", "er", "a-side"), "a-side")
        snap = self.settle([a, b])
        log("basic: folders made and filled, and the folder above them renamed in the same moment")
        for i in range(10):
            top = "turn-%d" % i
            self.mkdir(a, os.path.join(top, "b"))
            self.settle([a, b])
            self.write(a, os.path.join(top, "b", "new", "deeper", "f.txt"), size=100)
            self.rename(a, top, "turned-%d" % i)
            self.write(a, os.path.join("turned-%d" % i, "b", "new", "later.txt"), size=100)
        snap = self.settle([a, b])
        log("basic: restart of both devices changes nothing")
        for d in (a, b):
            d.stop()
            d.start()
        if self.settle([a, b]) != snap:
            raise Failure("a restart changed the tree")
        log("basic: passed (%d files, %d folders)" % (len(snap[0]), len(snap[1])))

    def stage_conflict(self, a, b):
        log("conflict: the same files changed on both devices while paused")
        for i in range(6):
            self.write(a, os.path.join(CONFLICTS, "doc-%d.txt" % i), size=2000 + i, in_place=False)
        self.settle([a, b])
        before = {p for d in (a, b) for p in (d.status() or {}).get("conflicts", [])}
        # From here the stage checks this folder itself: where the two
        # versions of a file end up is the client's choice of name.
        self.self_checked.add(CONFLICTS)
        top_a = os.path.join(a.root, CONFLICTS)
        top_b = os.path.join(b.root, CONFLICTS)
        a.cmd("pause")
        b.cmd("pause")
        both = {}
        # 0, 1: edited on both. 2: edited on a, deleted on b. 3: renamed
        # on a, edited on b. 4: edited on b only. 5: deleted on both.
        for i in (0, 1):
            both[i] = (
                self.put(os.path.join(top_a, "doc-%d.txt" % i), size=3000 + i, in_place=False),
                self.put(os.path.join(top_b, "doc-%d.txt" % i), size=4000 + i, in_place=False),
            )
        kept_2 = self.put(os.path.join(top_a, "doc-2.txt"), size=3002, in_place=False)
        os.remove(os.path.join(top_b, "doc-2.txt"))
        os.rename(os.path.join(top_a, "doc-3.txt"), os.path.join(top_a, "doc-3-renamed.txt"))
        kept_3 = self.put(os.path.join(top_b, "doc-3.txt"), size=4003, in_place=False)
        kept_4 = self.put(os.path.join(top_b, "doc-4.txt"), size=4004, in_place=False)
        os.remove(os.path.join(top_a, "doc-5.txt"))
        os.remove(os.path.join(top_b, "doc-5.txt"))
        a.cmd("resume")
        b.cmd("resume")
        files, folders = self.settle([a, b], expect_conflicts=True)
        here = {p: h for p, h in files.items() if p.startswith(CONFLICTS + os.sep)}
        held = set(here.values())
        for p, h in here.items():
            if not self.written.knows(h):
                raise Failure("%s holds content nobody wrote (%s)" % (p, h[:12]))
        for i, (ha, hb) in both.items():
            if ha not in held or hb not in held:
                raise Failure("doc-%d: one of the two versions is gone" % i)
            copies = [p for p in here if p.startswith(os.path.join(CONFLICTS, "doc-%d" % i))]
            if len(copies) != 2:
                raise Failure("doc-%d: expected the file and one conflict copy, found %s" % (i, copies))
        for what, digest in (("the edit against a delete", kept_2), ("the edit against a rename", kept_3), ("the plain edit", kept_4)):
            if digest not in held:
                raise Failure("%s is gone" % what)
        if any(p.startswith(os.path.join(CONFLICTS, "doc-5")) for p in here):
            raise Failure("a file deleted on both sides came back")
        # Each device lists the copies it made and those that arrived.
        for d in (a, b):
            made = set((d.status() or {}).get("conflicts", [])) - before
            want = {p.replace(os.sep, "/") for p in here if "(conflict " in p}
            if len(want) != 2 or made != want:
                raise Failure("expected %s to list the 2 conflict copies %s, it lists %s" % (d.name, sorted(want), sorted(made)))
        # Checked: from now on this folder is held to what it is, like
        # every other (nothing in it may be lost in a later stage).
        old_files, old_folders = self.expected.under(CONFLICTS)
        for p in old_files:
            self.expected.removed(p)
        self.expected.adopt(here, {p for p in folders if p == CONFLICTS or p.startswith(CONFLICTS + os.sep)})
        self.expected.settled()
        self.self_checked.discard(CONFLICTS)
        log("conflict: both versions kept everywhere (%d files in the folder); passed" % len(here))

    def stage_large(self, a, b, relay):
        size = self.args.large_mib << 20
        log("large: a %d MiB upload killed in the middle" % self.args.large_mib)
        before = relay.upstream_bytes if relay else 0
        self.write(a, os.path.join("large", "big.bin"), size=size, in_place=False)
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
        # The settled tree is the expected one: the file arrived whole.
        self.settle([a, b], timeout=max(self.args.settle_timeout, 1800))
        if relay:
            sent_after = relay.upstream_bytes - mark
            log("large: %d MiB sent before the kill, %d MiB after" % (sent_before >> 20, sent_after >> 20))
            if sent_after > size - sent_before // 2:
                raise Failure("the upload started again from the beginning instead of resuming")
        log("large: passed")

    def stage_kill(self, a, b):
        kills = self.args.kills
        log("kill: changes on both sides while a is killed %d times" % kills)
        self.populate(a, "kill-a", 150)
        self.populate(b, "kill-b", 60)
        stop = threading.Event()
        errors = []

        def writer():
            try:
                while not stop.is_set():
                    self.churn(a, "kill-a", 6)
                    self.churn(b, "kill-b", 2)
                    time.sleep(0.2)
            except BaseException as e:  # reported by the main thread
                errors.append(e)

        t = threading.Thread(target=writer)
        t.start()
        try:
            for i in range(kills):
                time.sleep(self.rng.uniform(0.3, 5.0))
                a.kill()
                # What b shows of a's files while a is down is whole.
                self.check_received(b, ["kill-b"])
                time.sleep(self.rng.uniform(0.0, 1.0))
                a.start()
                if errors:
                    break
        finally:
            stop.set()
            t.join()
        if errors:
            raise errors[0]
        snap = self.settle([a, b], timeout=max(self.args.settle_timeout, 900))
        log("kill: %d kills, both folders hold exactly what was written (%d files); passed" % (kills, len(snap[0])))

    def stage_network(self, a, b, relay):
        cuts = self.args.cuts
        log("network: changes on both sides while a's line is cut or held %d times" % cuts)
        self.populate(a, "net-a", 120)
        self.populate(b, "net-b", 40)
        self.write(a, os.path.join("net-a", "mid-transfer.bin"), size=30 << 20, in_place=False)
        for i in range(cuts):
            self.churn(a, "net-a", 8)
            self.churn(b, "net-b", 3)
            time.sleep(self.rng.uniform(0.2, 3.0))
            if self.rng.random() < 0.5:
                relay.cut(self.rng.uniform(1, 8))
            else:
                relay.stall(self.rng.uniform(1, 8))
            self.check_received(b, ["net-b"])
            self.check_received(a, ["net-a"])
        time.sleep(9)
        self.settle([a, b], timeout=max(self.args.settle_timeout, 900))
        if a.proc.poll() is not None:
            raise Failure("a ended during the network faults")
        log("network: %d faults, both folders hold exactly what was written; passed" % cuts)

    def wait_listed(self, device, rel, kind="InUse"):
        """Waits until `device` lists the item at `rel`: as held open by
        another program, or as another `kind`."""
        deadline = time.time() + 300
        while time.time() < deadline:
            s = device.status()
            if s and any(p["path"] == rel.replace(os.sep, "/") and p["kind"] == kind for p in s["problems"]):
                return
            time.sleep(1)
        raise Failure("%s does not list %s as %s: %s" % (device.name, rel, kind, (s or {}).get("problems")))

    def stage_placeholder(self, a, b):
        """Windows: another program turns a synced file and a synced folder
        on a into placeholders. Nothing leaves Hearth or b."""
        log("placeholder: a file and a folder on a become placeholders where they stand")
        names = [os.path.join("taken", *n) for n in (("a.txt",), ("dir", "b.txt"), ("dir", "in", "c.txt"))]
        held = {n: self.write(a, n, size=5000) for n in names}
        self.settle([a, b])
        tops = [os.path.join("taken", "a.txt"), os.path.join("taken", "dir")]
        for top in tops:
            set_placeholder(os.path.join(a.root, top), True)
        for turn in range(2):
            for top in tops:
                self.wait_listed(a, top, kind="Denied")
            # The rest syncs, both ways, and a delete too; meanwhile more
            # time passes than a delete takes to be believed.
            self.write(a, "beside-%d.txt" % turn, size=100)
            gone = "gone-%d.txt" % turn
            self.write(a, gone, size=100)
            self.wait_for(b, gone, True)
            self.remove(a, gone)
            self.wait_for(b, gone, False)
            held[names[1]] = self.write(b, names[1], size=6000)
            time.sleep(60)
            for n, digest in held.items():
                if not os.path.exists(os.path.join(b.root, n)) or file_sha(os.path.join(b.root, n)) != digest:
                    raise Failure("b lost or changed %s, which is a placeholder on a" % n)
            if turn == 0:
                log("placeholder: the same after a start of a")
                a.stop()
                a.start()
        log("placeholder: they are an ordinary file and folder again")
        for top in tops:
            set_placeholder(os.path.join(a.root, top), False)
        self.settle([a, b])
        self.write(a, names[0], size=7000)
        self.settle([a, b])
        log("placeholder: passed")

    def stage_link(self, a, b):
        """A synced folder moved out of a's folder, a link to it (on Windows
        a junction) left in its place. Nothing leaves Hearth or b, and it syncs on once it is back."""
        log("link: a folder on a moved away, with a link left in its place")
        names = [os.path.join("linked", *n) for n in (("a.txt",), ("in", "b.txt"))]
        held = {n: self.write(a, n, size=5000) for n in names}
        self.settle([a, b])
        here = os.path.join(a.root, "linked")
        away = os.path.join(self.work, "moved-away")
        person_moves(os.rename, here, away)
        if os.name == "nt":
            # A junction: any account may make one.
            import _winapi
            _winapi.CreateJunction(away, here)
        else:
            os.symlink(away, here)
        for turn in range(2):
            self.wait_listed(a, "linked", kind="Denied")
            # The rest syncs, a delete too; meanwhile more time passes than
            # a delete takes to be believed.
            gone = "gone-%d.txt" % turn
            self.write(a, gone, size=100)
            self.wait_for(b, gone, True)
            self.remove(a, gone)
            self.wait_for(b, gone, False)
            held[names[1]] = self.write(b, names[1], size=6000)
            time.sleep(60)
            for n, digest in held.items():
                if not os.path.exists(os.path.join(b.root, n)) or file_sha(os.path.join(b.root, n)) != digest:
                    raise Failure("b lost or changed %s, whose folder is a link on a" % n)
            if not os.path.samefile(here, away):
                raise Failure("the link on a is gone")
            if turn == 0:
                log("link: the same after a start of a")
                a.stop()
                a.start()
        log("link: the folder is put back")
        os.unlink(here)
        person_moves(os.rename, away, here)
        self.settle([a, b])
        self.write(a, names[0], size=7000)
        self.settle([a, b])
        log("link: passed")

    def wait_for(self, device, rel, there):
        """Waits until the item at `rel` is on `device`, or is not."""
        deadline = time.time() + 300
        while os.path.exists(os.path.join(device.root, rel)) != there:
            if time.time() > deadline:
                raise Failure("%s on %s: still %s" % (rel, device.name, "missing" if there else "there"))
            time.sleep(1)

    def stage_inuse(self, a, b):
        """Windows: what Hearth sends for a file a program on b has open."""
        size = self.args.large_mib << 20
        rel = os.path.join("inuse", "open.bin")
        at_b = os.path.join(b.root, rel)
        log("inuse: a %d MiB file replaced on a while a program reads it on b" % self.args.large_mib)
        first = self.write(a, rel, size=size, in_place=False)
        self.settle([a, b])
        with open_to_read(at_b) as f:
            second = self.write(a, rel, size=size, in_place=False)
            self.settle([a, b])
            if sha(f.read()) != first:
                raise Failure("the program on b no longer reads the file it opened")
        log("inuse: the same, held as Word holds a document: b keeps the file it has")
        with open_to_read(at_b, movable=False) as f:
            self.write(a, rel, size=size, in_place=False)
            self.wait_listed(b, rel)
            if file_sha(at_b) != second or sha(f.read()) != second:
                raise Failure("b's file changed while a program held it")
        # Closing a file tells nobody: the next change beside it, or the
        # hourly try, puts the new one in place.
        self.write(a, os.path.join("inuse", "beside.txt"), size=100)
        self.settle([a, b])
        log("inuse: the folder moved on a while a program holds the file in it on b")
        with open_to_read(at_b):
            self.rename(a, "inuse", "inuse-moved")
            self.wait_listed(b, "inuse")
            if not os.path.exists(at_b):
                raise Failure("b's file left its name while a program held it")
        self.write(a, "after-inuse.txt", size=100)
        self.settle([a, b])
        log("inuse: passed")

    def stage_spelling(self, a, b):
        """A disk that takes case and the Unicode forms of a name for one
        name (APFS; NTFS takes case only): a rename of the case alone, and
        a file reached by another spelling than the one it is held by."""
        log("spelling: names renamed in their case alone, on a and on b")
        cafe = os.path.join("spelling", "caf\u00e9.txt")
        for rel in (os.path.join("spelling", "Letter.txt"), os.path.join("spelling", "Folder", "inside.txt"), cafe):
            self.write(a, rel, size=100)
        self.settle([a, b])
        self.rename(a, os.path.join("spelling", "Letter.txt"), os.path.join("spelling", "lETTER.txt"))
        self.rename(b, os.path.join("spelling", "Folder"), os.path.join("spelling", "FOLDER"))
        self.settle([a, b])
        if sys.platform == "darwin":
            log("spelling: an edit by the decomposed form of a name held composed")
            self.write(b, os.path.join("spelling", "cafe\u0301.txt"), size=200, in_place=True)
            self.settle([a, b])
        for d in (a, b):
            held = sorted(os.listdir(os.path.join(d.root, "spelling")))
            if held != sorted(["lETTER.txt", "FOLDER", "caf\u00e9.txt"]):
                raise Failure("%s holds other names than were given: %s" % (d.name, held))
        log("spelling: passed")

    def stage_signout(self, a, b):
        log("signout: a signs out; its folder stays as it was, and b goes on")
        snap = self.settle([a, b])
        a.stop()
        a.cmd("disconnect")
        if os.path.exists(os.path.join(a.home, "settings.json")):
            raise Failure("a still has its settings after disconnect")
        if a.cmd("status", "--json", check=False).returncode == 0:
            raise Failure("a still answers status as connected after disconnect")
        if snapshot(a.root) != snap:
            raise Failure("signing out changed a's folder")
        self.write(b, os.path.join("after-signout", "b.txt"), size=100)
        self.settle([b])
        if os.path.exists(os.path.join(a.root, "after-signout")):
            raise Failure("a, signed out, still received a change")
        self.devices.remove(a)
        log("signout: passed")

    def stage_diskfull(self, a, small_root):
        log("diskfull: a device on a small volume meets more than fits")
        # A new folder of the script's own on the small volume: whatever
        # else is there is not synced and not touched.
        root = os.path.join(os.path.abspath(small_root), "sync-e2e-%d" % os.getpid())
        os.mkdir(root)
        c = self.device("c")
        c.connect(self.web, root=root)
        # It lists the conflict copies of earlier stages as they arrive.
        self.conflicts_seen[c.name] = sum("(conflict " in p for p in self.expected.tree()[0])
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
        for i in range(count):
            self.write(a, os.path.join("too-much", "part-%03d.bin" % i), size=chunk, in_place=False)
        # A full disk stops nothing (I10): the downloads that do not fit
        # are listed as waiting for space, and everything else goes on.
        deadline = time.time() + max(self.args.settle_timeout, 1800)
        listed = None
        while time.time() < deadline:
            s = c.status()
            if s and s["state"] == "stopped":
                raise Failure("c stopped for a full volume: %s" % (s.get("stopped") or "")[:200])
            if s and s["problems"]:
                listed = s
                break
            # Up to date with nothing listed is a fault only once a has sent
            # everything: before that, Hearth does not hold the files yet.
            sa = a.status()
            # A device that has not noticed the new files yet says the same.
            a_done = (sa and sa["state"] == "up_to_date" and sa["in_flight"] == 0
                      and sa["files"] >= count)
            if a_done and s and s["state"] == "up_to_date" and s["in_flight"] == 0:
                raise Failure("c says it is up to date with more than fits on its volume")
            time.sleep(2)
        if not listed:
            raise Failure("c listed nothing with its volume full")
        kinds = {p["kind"] for p in listed["problems"]}
        if kinds != {"NoSpace"}:
            raise Failure("c lists other than waiting for space: %s" % json.dumps(listed["problems"])[:600])
        log("diskfull: c lists %d downloads waiting for space, and is not stopped" % len(listed["problems"]))
        self.check_received(c, [])
        if c.proc.poll() is not None:
            raise Failure("c ended when its volume filled")
        # Room is made on Hearth's side: the files are deleted on a. c must
        # take the deletes and settle with no act of the person's.
        self.rmtree(a, "too-much")
        self.settle([a, c], timeout=max(self.args.settle_timeout, 1800))
        log("diskfull: nothing damaged, and in step again after room was made; passed")
        c.disconnect()
        self.devices.remove(c)
        shutil.rmtree(root)

    def stage_clock(self, a, shim):
        log("clock: a device whose clock is three years behind, then five ahead")
        for label, offset in (("behind", -3 * 365 * 86400), ("ahead", 5 * 365 * 86400)):
            d = self.device("clock-" + label)
            d.connect(self.web)
            # Connected with the true time, run with the wrong one.
            d.env = dict(d.env, LD_PRELOAD=shim, HEARTH_E2E_CLOCK_OFFSET=str(offset))
            d.start()
            self.clock_was_moved(d, offset)
            self.settle([a, d])
            top = "clock-" + label
            self.populate(d, top, 40)
            self.churn(d, top, 30)
            self.settle([a, d])
            # The same folder is then written from a: d only receives.
            self.write(a, os.path.join(top, "from-a.dat"))
            self.churn(a, top, 20)
            self.settle([a, d])
            d.disconnect()
            self.devices.remove(d)
        log("clock: passed")

    def clock_was_moved(self, device, offset):
        """The stage is about a wrong clock, so the device's clock must be
        wrong: a preload library that was not found, or a program that
        does not take one, would leave an ordinary device, and the stage
        would pass having tested nothing. The device's own log lines
        begin with its time; their year says which clock it sees."""
        want = time.localtime(time.time() + offset).tm_year
        with open(device.log_path, errors="replace") as f:
            stamps = re.findall(r"^(\d{4})-\d\d-\d\d \d\d:\d\d:\d\d ", f.read(), re.M)
        if not stamps:
            raise Failure("%s wrote no line with a time into its log" % device.name)
        seen = int(stamps[-1])
        if abs(seen - want) > 1:
            raise Failure(
                "%s runs in the year %d, not %d: its clock was not moved (is the preload "
                "library built and found?)" % (device.name, seen, want)
            )
        log("clock: %s runs in the year %d" % (device.name, seen))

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
        failed = True
        try:
            relay = None
            url_a = args.url
            if args.relay:
                m = re.fullmatch(r"http://([^:/]+):(\d+)", args.url.rstrip("/"))
                if not m:
                    raise Failure("--relay needs a plain http://host:port address (a throwaway server)")
                relay = Relay(m.group(1), int(m.group(2)))
                url_a = "http://127.0.0.1:%d" % relay.port
            if stages & {"network", "bulk", "big", "soak", "slowline"} and not relay:
                raise Failure("the network, bulk, big, soak and slowline stages need --relay")
            relay_b = None
            url_b = None
            if stages & {"big", "soak", "slowline"}:
                # b's own line, to cut and to count what it moves.
                relay_b = Relay(relay.target[0], relay.target[1])
                url_b = "http://127.0.0.1:%d" % relay_b.port
            a = self.device("a", url=url_a)
            b = self.device("b", url=url_b, image=args.peer_image)
            a.connect(self.web)
            b.connect(self.web)
            a.start()
            b.start()
            # Nothing was written yet: both folders must be empty, or the
            # account is not the one made for this run.
            self.settle([a, b])
            if "bulk" in stages:
                self.stage_bulk(a, b, relay)
            if "scale" in stages:
                self.stage_scale(a, b)
            if "slowline" in stages:
                self.stage_slowline(a, b, relay, relay_b)
            if "big" in stages:
                self.stage_big(a, b, relay, relay_b)
            if "soak" in stages:
                self.stage_soak(a, b, relay, relay_b)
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
            if "inuse" in stages:
                self.stage_inuse(a, b)
            if "placeholder" in stages:
                self.stage_placeholder(a, b)
            if "link" in stages:
                self.stage_link(a, b)
            if "spelling" in stages:
                self.stage_spelling(a, b)
            if "signout" in stages:
                self.stage_signout(a, b)
            log("all stages passed: %s" % ", ".join(sorted(stages)))
            if self.approvals:
                log("(%d large changes the script had made itself were approved when the client asked)" % self.approvals)
            if self.empties_seen:
                log("(%d times a received file was seen empty: its source was caught between the "
                    "truncation and the write of an in-place overwrite)" % self.empties_seen)
            failed = False
            return 0
        except Failure as e:
            log("FAILED: %s" % e)
            self.say_states()
            return 1
        except Unnoticed as e:
            log("THE HARNESS IS BROKEN: %s" % e)
            return 3
        except BaseException:
            # Not a check that failed but the script itself (a time-out, a
            # reply that cannot be read, an interrupt): the run has failed
            # all the same, and what it leaves behind is kept.
            log("FAILED, by an error of the run itself:")
            traceback.print_exc()
            self.say_states()
            return 2
        finally:
            # After any failure everything is left for looking at: the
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
                if isinstance(d, DockerDevice):
                    d.remove_machine()
            if keep:
                log("left in place: %s" % self.work)
            else:
                shutil.rmtree(self.work, ignore_errors=True)

    def say_states(self):
        for d in self.devices:
            try:
                s = d.status()
            except Exception as e:
                s = {"status": "cannot be asked: %s" % e}
            log("%s: %s" % (d.name, json.dumps(s)[:600] if s else "not running"))


def main():
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    p.add_argument("--url", required=True, help="the Hearth server's address")
    p.add_argument("--user", required=True, help="the temporary account's username")
    p.add_argument("--password-file", required=True, help="a file holding its password")
    p.add_argument("--bin", required=True, help="the built hearth-sync program")
    p.add_argument("--work", required=True,
                   help="a folder on disk; the script makes a folder of its own in it and removes only that")
    p.add_argument("--stage", action="append", default=[],
                   choices=["all", "bulk", "scale", "big", "soak", "basic", "conflict", "large", "kill", "network", "diskfull",
                            "clock", "slowline", "inuse", "placeholder", "link", "spelling", "signout"])
    p.add_argument("--files", type=int, default=3000, help="files in the basic stage")
    p.add_argument("--seed", type=int, default=1)
    p.add_argument("--large-mib", type=int, default=192, help="the large file's size")
    p.add_argument("--large-kill-after", type=float, default=4.0,
                   help="seconds into the large upload before the kill, without --relay")
    p.add_argument("--kills", type=int, default=20)
    p.add_argument("--cuts", type=int, default=20)
    p.add_argument("--settle-timeout", type=int, default=900)
    p.add_argument("--bulk-gib", type=int, default=5, help="the bulk stage's size in GiB")
    p.add_argument("--scale-files", type=int, default=200000, help="files in the scale stage")
    p.add_argument("--line-kib", type=int, default=16,
                   help="the slowline stage's line in KiB a second, each way, for both devices")
    p.add_argument("--slow-files", type=int, default=1200, help="small files in the slowline stage")
    p.add_argument("--slow-min", type=int, default=512, help="least bytes of a small file in the slowline stage")
    p.add_argument("--slow-max", type=int, default=2048, help="bytes a small file there stays below")
    p.add_argument("--slow-large", type=int, default=1, help="files of 3 MiB in the slowline stage")
    p.add_argument("--big-gib", type=int, default=50, help="the big stage's size in GiB")
    p.add_argument("--soak-hours", type=float, default=168, help="the soak's length")
    p.add_argument("--soak-period", type=int, default=3600,
                   help="seconds of changes between two comparisons in the soak")
    p.add_argument("--big-small-files", type=int, default=200000, help="small files in the big stage")
    p.add_argument("--compressible", action="store_true",
                   help="large generated files a quarter random (see stream_content), to fit a "
                        "compressing disk")
    p.add_argument("--peer-image",
                   help="run device b on a second machine: a container of this image (sudo docker)")
    p.add_argument("--run-name", default=os.environ.get("HEARTH_E2E_NAME"),
                   help="name the second machine's container RUN_NAME-b and label it (a run of "
                        "days; with-hearth.sh names its containers after HEARTH_E2E_NAME, the default)")
    p.add_argument("--hearth-files", default=os.environ.get("HEARTH_E2E_FILES"),
                   help="Hearth's file store on its disk, to hash the account's files in the big "
                        "stage (with-hearth.sh sets HEARTH_E2E_FILES)")
    p.add_argument("--bulk-kills", type=int, default=3,
                   help="kills of a in the bulk stage's transfers (and half as many of b)")
    p.add_argument("--bulk-cuts", type=int, default=3, help="cuts of a's line in the bulk stage")
    p.add_argument("--bulk-settle-timeout", type=int, default=4 * 3600)
    p.add_argument("--faults-in-groups", action="store_true",
                   help="bulk and big stages: each fault waits for a batch or a chunk of the "
                        "device to be under way (needs --trace)")
    p.add_argument("--relay", action="store_true",
                   help="put device a behind the script's relay (plain http servers only)")
    p.add_argument("--small-volume",
                   help="a folder on a small mounted volume, for the diskfull stage "
                        "(the script makes a folder of its own in it and removes that)")
    p.add_argument("--reserve-mib", type=int, default=1024,
                   help="the free space the engine keeps on a volume (its setting)")
    p.add_argument("--clock-shim", help="the built clockshim.so, for the clock stage")
    p.add_argument("--trace", action="store_true",
                   help="have each device write the client's trace (HEARTH_SYNC_TRACE) to <work>/<device>.trace")
    p.add_argument("--keep", action="store_true", help="leave the script's folder and the devices")
    p.add_argument("--sabotage", choices=["delete-behind", "edit-behind", "mass-delete-behind"],
                   help="break one thing behind the script's back after the basic stage's first "
                        "upload, to show that the run then fails (it must: see the README)")
    args = p.parse_args()
    if not args.stage:
        args.stage = ["all"]
    # A stop by SIGTERM (a long run ended early) goes through the same
    # clean-up as an interrupt: the devices stopped, peers' containers gone.
    def stop(signum, frame):
        raise KeyboardInterrupt("SIGTERM")
    signal.signal(signal.SIGTERM, stop)
    sys.exit(Run(args).main())


if __name__ == "__main__":
    main()
