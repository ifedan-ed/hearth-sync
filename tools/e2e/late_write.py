#!/usr/bin/env python3
"""An upload whose answer is lost and which Hearth carries out only later
(docs/sim-findings.md, E153 and E154), made on purpose against a real,
throwaway Hearth.

Device a goes through `Line`, which reads whole requests: it takes the
upload, never answers it, and gives it to Hearth when the scene says so,
or never. The client is killed meanwhile (`kill`) or only loses the
connection (`cut`). Device b goes to Hearth directly and shows what
Hearth holds.

  remove   the file is removed on a; the upload lands 5 s after a's first
           feed round
  move     the file is renamed on a; the same
  late     the file is removed on a; the upload lands after 75 s. A file
           written on a meanwhile shows whether others wait
  other    the upload never lands; the file is removed on a, and b puts the
           same content at the same place with another time
  othertime0  the same with the same time

For a new file (`create`), new content (`replace`), eight new files at
once (`group`), and new content where a's removal or rename of the file
is itself held on the line until the upload has landed (`race`).

It prints what came out and judges nothing: one line `CASE` each. Run it
with with-hearth.sh, EXTERNAL_LOCAL_ROOTS set to an empty folder (a
mount without a trash is made there).
"""
import argparse
import http.client
import json
import os
import re
import secrets
import socket
import subprocess
import threading
import time
import urllib.parse

import sync_e2e as e2e

WRITES = ("PUT", "DELETE", "PATCH")


class Held:
    def __init__(self, method, path, raw, names):
        self.method, self.path, self.raw, self.names = method, path, raw, names
        self.answers = []


class Line:
    """An HTTP relay that reads every request whole before it goes on."""

    def __init__(self, host, port):
        self.target = (host, port)
        self.lock = threading.Condition()
        self.want = {}
        self.held = []
        self.clients = []
        self.feed_of = None
        self.feed_at = None
        self.changes_wait = False
        self.log = []
        self.listener = socket.create_server(("127.0.0.1", 0), backlog=64)
        self.port = self.listener.getsockname()[1]
        threading.Thread(target=self._accept, daemon=True).start()

    def note(self, text):
        self.log.append((time.time(), text))

    def _accept(self):
        while True:
            c, _ = self.listener.accept()
            threading.Thread(target=self._serve, args=(c,), daemon=True).start()

    def _serve(self, c):
        try:
            f = c.makefile("rb")
            while True:
                head = b""
                while not head.endswith(b"\r\n\r\n"):
                    line = f.readline()
                    if not line:
                        return
                    head += line
                method, path, _ = head.split(b"\r\n", 1)[0].decode().split(" ")
                size = re.search(rb"(?im)^content-length: *(\d+)", head)
                if re.search(rb"(?im)^(transfer-encoding|expect):", head):
                    raise ValueError("a request this line cannot read: %r" % head[:200])
                raw = head + f.read(int(size.group(1)) if size else 0)
                if self._take(c, method, path, raw):
                    return
                code, answer = self._ask(method, raw)
                c.sendall(answer)
                url = urllib.parse.urlsplit(path)
                with self.lock:
                    if url.path.endswith("/changes") and code == 200 and self.feed_at is None \
                            and self.feed_of is not None \
                            and (urllib.parse.parse_qs(url.query)["mount"][0] == "home") == self.feed_of:
                        self.feed_at = time.time()
                        self.note("first feed round")
                        self.lock.notify_all()
        except (OSError, http.client.HTTPException):
            pass
        finally:
            c.close()

    def _ask(self, method, raw):
        s = socket.create_connection(self.target)
        try:
            s.sendall(raw)
            r = http.client.HTTPResponse(s, method=method)
            r.begin()
            body = r.read()
        finally:
            s.close()
        out = "HTTP/1.1 %d %s\r\n" % (r.status, r.reason)
        for k, v in r.getheaders():
            if k.lower() not in ("transfer-encoding", "content-length", "connection"):
                out += "%s: %s\r\n" % (k, v)
        if r.status != 204:
            out += "Content-Length: %d\r\n" % len(body)
        if method in WRITES or b"/batch/files" in raw[:200] or b"/move" in raw[:200]:
            self.note("%s -> %d" % (raw.split(b"\r\n", 1)[0].decode(), r.status))
        return r.status, out.encode("latin-1") + b"\r\n" + body

    def _take(self, c, method, path, raw):
        """Whether the request stays here. A removal or a rename only waits
        here, in a `race`, until the upload has landed."""
        url = urllib.parse.urlsplit(path)
        with self.lock:
            names = []
            if self.want:
                if method == "PUT" and url.path.endswith("/files"):
                    names = [urllib.parse.parse_qs(url.query)["name"][0]]
                elif method == "PUT" and url.path.endswith("/content"):
                    names = list(self.want)
                elif method == "POST" and url.path.endswith("/batch/files"):
                    names = [n for n in self.want if b'"%s"' % n.encode() in raw]
                names = [n for n in names if n in self.want]
            if names:
                for n in names:
                    del self.want[n]
                self.held.append(Held(method, url.path, raw, names))
                self.clients.append(c)
                self.note("held %s %s %s" % (method, url.path, names))
                self.lock.notify_all()
                while c in self.clients:
                    self.lock.wait()
                return True
            if self.changes_wait and (method == "DELETE" or url.path.endswith("/move")):
                self.note("waits: %s %s" % (method, url.path))
                while self.changes_wait:
                    self.lock.wait()
        return False

    def hold(self, names):
        with self.lock:
            self.want = dict.fromkeys(names)
            self.held, self.feed_of, self.feed_at, self.changes_wait, self.log = [], None, None, False, []

    def wait(self, what, timeout):
        with self.lock:
            return self.lock.wait_for(what, timeout)

    def drop(self, home):
        """Ends the held requests' connections; from now on a's first feed
        round is looked for."""
        with self.lock:
            self.feed_of, self.feed_at = home, None
            self.clients = []
            self.note("connection closed without an answer")
            self.lock.notify_all()

    def land(self):
        for h in self.held:
            _, answer = self._ask(h.method, h.raw)
            code = int(answer.split(b" ", 2)[1])
            if h.path.endswith("/batch/files") and code == 200:
                h.answers = [r["status"] for r in json.loads(answer.split(b"\r\n\r\n", 1)[1])["results"]]
            else:
                h.answers = [code]
        self.release()
        self.note("landed: %s" % [h.answers for h in self.held])

    def release(self):
        with self.lock:
            self.changes_wait = False
            self.lock.notify_all()


class Scenes:
    def __init__(self, args):
        self.args = args
        self.n = 0
        self.web = e2e.Web(args.url, args.user, open(args.password_file).read().strip())
        self.web.sign_in()
        port = urllib.parse.urlsplit(args.url).port
        self.line = Line("127.0.0.1", port)
        self.outside_storage()
        self.devices = []
        for name, url in (("a", "http://127.0.0.1:%d" % self.line.port), ("b", args.url)):
            d = e2e.Device(name, os.path.abspath(args.bin), args.work, url,
                           {"HEARTH_SYNC_TRACE": os.path.join(args.work, name + ".trace")})
            d.connect(self.web)
            d.start()
            d.cmd("folders", "include", "Ext")
            self.devices.append(d)
        self.a, self.b = self.devices
        self.until(lambda: all(os.path.isdir(os.path.join(d.root, "Ext")) for d in self.devices), 120, "Ext")
        self.calm()

    def outside_storage(self):
        """A mount without a trash: a folder of the server's, which only an
        administrator can add."""
        password = secrets.token_urlsafe(18)
        subprocess.run([os.environ["HEARTH_E2E_SERVER"], "user", "create", "--username", "synce2eadm",
                        "--display-name", "Admin", "--admin"],
                       input=password, text=True, check=True, stdout=subprocess.DEVNULL)
        admin = e2e.Web(self.args.url, "synce2eadm", password)
        admin.sign_in()
        admin.call("POST", "/api/v1/admin/mounts",
                   {"name": "Ext", "kind": "local", "params": {"path": os.environ["EXTERNAL_LOCAL_ROOTS"]}})

    def until(self, what, timeout, name):
        end = time.time() + timeout
        while not what():
            if time.time() > end:
                raise e2e.Failure("waited %d s for: %s; %s" % (
                    timeout, name, json.dumps([d.status() for d in self.devices])[:1500]))
            time.sleep(0.25)

    def calm(self, least=0.0, timeout=420):
        """Both devices up to date three looks in a row, `least` seconds
        from now at the earliest."""
        begun, looks = time.time(), 0
        while looks < 3:
            states = [d.status() for d in self.devices]
            for d, s in zip(self.devices, states):
                if s and s["state"] == "stopped" and s["mass_change"]:
                    e2e.log("%s asks about removals; approved" % d.name)
                    d.cmd("approve")
            ok = all(s and s["state"] == "up_to_date" and s["in_flight"] == 0 for s in states)
            looks = looks + 1 if ok and time.time() - begun >= least else 0
            if time.time() - begun > timeout:
                raise e2e.Failure("not calm: %s" % json.dumps(states)[:1500])
            time.sleep(1)

    def put(self, device, rel, data, mtime_ns=None):
        """Beside it and renamed over it, outside the synced folder first."""
        tmp = os.path.join(self.args.work, "staging")
        with open(tmp, "wb") as f:
            f.write(data)
        if mtime_ns is not None:
            os.utime(tmp, ns=(mtime_ns, mtime_ns))
        os.replace(tmp, os.path.join(device.root, rel))

    def holds(self, device, top, data):
        """The files of the folder on a device, by name, with whether the
        content is the one of this scene."""
        out = {}
        where = os.path.join(device.root, top)
        for n in sorted(os.listdir(where)):
            with open(os.path.join(where, n), "rb") as f:
                out[n] = f.read() == data.get(n.replace("moved-", ""))
        return out

    def scene(self, scene, kind, how, trash):
        a, b, line = self.a, self.b, self.line
        self.n += 1
        top = os.path.join("" if trash else "Ext", "%03d-%s-%s-%s" % (self.n, scene, kind, how))
        names = ["f%d-%d.dat" % (self.n, i) for i in range(8 if kind == "group" else 1)]
        data = {n: (n + " new ").encode() * 200 for n in names}
        os.mkdir(os.path.join(a.root, top))
        self.put(a, os.path.join(top, "stays.dat"), b"stays")
        if kind in ("replace", "race"):
            self.put(a, os.path.join(top, names[0]), b"before" * 100)
        self.until(lambda: os.path.exists(os.path.join(b.root, top, "stays.dat")), 120, top)
        self.calm()

        # Written while a is stopped, so that all of it is found at once.
        a.stop()
        for n in names:
            self.put(a, os.path.join(top, n), data[n])
        sent = {n: os.stat(os.path.join(a.root, top, n)).st_mtime_ns for n in names}
        line.hold(names)
        a.start()
        if not line.wait(lambda: not line.want, 90):
            raise e2e.Failure("%s: not every upload came: %s missing" % (top, list(line.want)))
        grouped = sum(len(h.names) for h in line.held if h.path.endswith("/batch/files"))
        line.changes_wait = kind == "race"

        if how == "kill":
            a.kill()
        for n in names:
            p = os.path.join(a.root, top, n)
            if scene == "move":
                os.rename(p, os.path.join(a.root, top, "moved-" + n))
            else:
                os.remove(p)
        if scene.startswith("other"):
            for n in names:
                self.put(b, os.path.join(top, n), data[n],
                         sent[n] if scene == "othertime0" else sent[n] - 7200 * 10**9)
            time.sleep(3)
            self.until(lambda: (lambda s: s and s["state"] == "up_to_date" and s["in_flight"] == 0)(b.status()),
                       60, "b has sent its file")
        line.drop(trash)
        if how == "kill":
            a.start()
        if not line.wait(lambda: line.feed_at, 60):
            raise e2e.Failure("%s: no feed round" % top)
        t0, seen = line.feed_at, None
        if scene == "late":
            self.put(a, os.path.join(top, "meanwhile.dat"), b"meanwhile")
            w = time.time()
            while time.time() < t0 + 74 and not os.path.exists(os.path.join(b.root, top, "meanwhile.dat")):
                time.sleep(0.1)
            seen = time.time() - w
        landed = None
        if not scene.startswith("other"):
            time.sleep(max(0.0, t0 + (75 if scene == "late" else 5) - time.time()))
            line.land()
            landed = time.time()
        self.calm(least=10)
        on = [self.holds(d, top, data) for d in (a, b)]
        line.release()

        def count(prefix):
            return "/".join(str(sum(bool(h.get(prefix + n)) for n in names)) for h in on)

        said = ["old place %s" % count("")]
        if scene == "move":
            said.append("new place %s" % count("moved-"))
        odd = [h for h in on if h.get("stays.dat") is None or any(
            not ok for n, ok in h.items() if n not in ("stays.dat", "meanwhile.dat"))]
        in_trash = json.dumps(self.web.call("GET", "/api/v1/trash"))
        print("CASE %s %s %s %s %s | %s (of %d, a/b) | grouped %d | landed %s%s%s | in Hearth's trash %d%s" % (
            self.args.version, scene, kind, how, "trash" if trash else "no-trash", ", ".join(said), len(names), grouped,
            [h.answers for h in line.held] if landed else "never",
            " %.1f s after the first feed" % (landed - t0) if landed else "",
            "" if seen is None else " | other file at b after %.1f s" % seen,
            sum(('"%s"' % n) in in_trash for n in names),
            " | ODD %s" % on if odd else ""), flush=True)
        for t, text in line.log:
            print("    %+7.2f %s" % (t - t0, text))


def main():
    p = argparse.ArgumentParser()
    for n in ("url", "user", "password-file", "bin", "work", "version"):
        p.add_argument("--" + n, required=True)
    args = p.parse_args()
    s = Scenes(args)
    failed = 0
    plan = [(sc, k, True) for sc in ("remove", "move") for k in ("create", "replace", "race", "group")]
    plan += [(sc, k, t) for sc, t in (("other", True), ("other", False), ("othertime0", False), ("late", True))
             for k in ("create", "replace", "group")]
    try:
        for scene, kind, trash in plan:
            for how in ("kill", "cut"):
                try:
                    s.scene(scene, kind, how, trash)
                except (e2e.Failure, OSError, ValueError, KeyError) as e:
                    failed += 1
                    print("NO VERDICT %s %s %s %s %s: %r" % (args.version, scene, kind, how, trash, e), flush=True)
                    for t, text in s.line.log:
                        print("    %s %s" % (time.strftime("%H:%M:%S", time.gmtime(t)), text))
                    s.line.hold([])
                    s.line.drop(None)
                    if s.a.proc is None or s.a.proc.poll() is not None:
                        s.a.start()
    finally:
        for d in s.devices:
            d.kill()
    raise SystemExit(1 if failed else 0)


if __name__ == "__main__":
    main()
