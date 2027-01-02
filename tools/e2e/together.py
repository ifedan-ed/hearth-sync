#!/usr/bin/env python3
"""The desktop sync program and people in Hearth's web interface, at the
same time, against a real Hearth.

Two devices (two homes, two folders) of account 1, the web API as the web
app calls it for both accounts, and WebDAV with an app password. Needs two
EMPTY temporary accounts on a throwaway Hearth; refuses anything else.

Where an expectation comes from is written beside it:
  sync.md      = Hearth's docs/sync.md
  sync-api.md  = Hearth's docs/sync-api.md
  client.md    = hearth-sync's docs/client.md
  README       = hearth-sync's crates/cli/README.md
  a .go or .rs file = the code.
What no document promises is printed as NOTE and never decides PASS or FAIL.

Only the standard library, and sync_e2e.py from the folder given with --e2e.
"""

import argparse
import base64
import collections
import concurrent.futures
import contextlib
import hashlib
import http.client
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import threading
import time
import traceback
import unicodedata
import urllib.error
import urllib.parse
import urllib.request

S = None  # the sync_e2e module, loaded in main (load_e2e)

MIB = 1 << 20
CHUNK = 10 * MIB        # web/src/screens/files/upload.ts: CHUNK_MIN
PARALLEL = 3            # the same file: PARALLEL chunks of one file at a time
ALL_RIGHTS = 31         # internal/files/files.go: PermAll
READ_ONLY = 1           # internal/files/files.go: PermRead
# sync.md 3.5.1: "<stem> (conflict <device>, <yyyy-MM-dd HH.mm.ss>)<.ext>",
# " 2", " 3" before the closing bracket when the name is taken. The devices
# here are called e2e-A and e2e-B (sync_e2e.Device.connect's --name).
COPY = re.compile(r"^(?P<stem>.*) \(conflict e2e-(?P<dev>[AB]), \d{4}-\d\d-\d\d \d\d\.\d\d\.\d\d(?: \d+)?\)(?P<ext>\.[^.]*)?$", re.S)
# sync-api.md section 4: "<stem> (restored YYYY-MM-DD HH.MM)<ext>".
RESTORED = re.compile(r"^(?P<stem>.*) \(restored \d{4}-\d\d-\d\d \d\d\.\d\d\)(?P<ext>\.[^.]*)?$", re.S)

SECRETS = set()


def clean(text):
    """The text without any password or token this script holds."""
    text = str(text)
    for s in SECRETS:
        if s:
            text = text.replace(s, "[secret]").replace(urllib.parse.quote(s), "[secret]")
    return text


SAY = threading.Lock()


def say(text):
    with SAY:
        print(time.strftime("%H:%M:%S"), clean(text), flush=True)


class Refused(Exception):
    """The run must not start (an account that holds something, ...)."""


# ----- comparing (tested with plain folders by together_test.py) -----------


def sha(data):
    return hashlib.sha256(data).hexdigest()


def top_of(path):
    return path.split("/", 1)[0]


def only(tree, prefix):
    """The part of a tree whose top-level name begins with the prefix: what
    one case made. Everything else in the account is not looked at."""
    files, folders = tree
    return ({p: h for p, h in files.items() if top_of(p).startswith(prefix)},
            {p for p in folders if top_of(p).startswith(prefix)})


def with_parents(files, folders):
    """The folders, and every folder above a file or a folder."""
    out = set(folders)
    for p in list(files) + list(folders):
        while "/" in p:
            p = p.rsplit("/", 1)[0]
            out.add(p)
    return out


def is_copy_of(path, original):
    """Whether path is a conflict copy's name for original (sync.md 3.5.1;
    a long stem may be shortened, never the extension or the marker)."""
    folder, name = os.path.split(path)
    ofolder, oname = os.path.split(original)
    m = COPY.match(name)
    if not m or folder != ofolder:
        return False
    # sync.md 3.17, R2: the extension is what follows the last dot, when that
    # dot is neither the first nor the last character of the name.
    dot = oname.rfind(".")
    stem, ext = (oname[:dot], oname[dot:]) if 0 < dot < len(oname) - 1 else (oname, "")
    if (m.group("ext") or "") != ext:
        return False
    got = m.group("stem")
    return got == stem or (len(oname.encode()) > 180 and got != "" and stem.startswith(got))


def complaints(tree, files, folders, copies=()):
    """What is wrong with a tree that must hold exactly `files` ({path:
    sha256}), `folders` (and those above), and one conflict copy for every
    (original path, sha256) of `copies`. An empty list: nothing."""
    got_files, got_folders = dict(tree[0]), set(tree[1])
    want_folders = with_parents(files, folders)
    out = []
    for p in sorted(files):
        if p not in got_files:
            at = sorted(q for q, h in got_files.items() if h == files[p])
            out.append("missing: %s%s" % (p, " (its content is at %s)" % at[:3] if at else " (its content is nowhere)"))
        elif got_files[p] != files[p]:
            out.append("other content: %s (has %s, want %s)" % (p, got_files[p][:12], files[p][:12]))
    rest = {p: h for p, h in got_files.items() if p not in files}
    for original, digest in copies:
        at = sorted(p for p, h in rest.items() if h == digest and is_copy_of(p, original))
        if at:
            del rest[at[0]]
        else:
            where = sorted(q for q, h in got_files.items() if h == digest)
            out.append("no conflict copy of %s with content %s (that content is at %s)"
                       % (original, digest[:12], where[:3] or "no place"))
    for p in sorted(rest):
        out.append("not expected: %s (%s)" % (p, rest[p][:12]))
    for p in sorted(want_folders - got_folders):
        out.append("missing folder: %s" % p)
    for p in sorted(got_folders - want_folders):
        out.append("folder not expected: %s" % p)
    return out


def short(lines, n=8):
    lines = list(lines)
    return "; ".join(lines[:n]) + ("; and %d more" % (len(lines) - n) if len(lines) > n else "")


class Eye:
    """Looks at a folder as sync_e2e.snapshot does, but hashes a file again
    only when its inode, size or times changed: the large files of this run
    would otherwise be read at every look."""

    def __init__(self, root):
        self.root = root
        self.known = {}
        self.lock = threading.Lock()

    def tree(self, prefix=""):
        files, folders = {}, set()
        if not os.path.isdir(self.root):
            return files, folders
        for base, dirs, names in os.walk(self.root):
            if base == self.root:
                dirs[:] = [d for d in dirs if d != S.ENGINE_DIR and unicodedata.normalize("NFC", d).startswith(prefix)]
                names = [n for n in names if unicodedata.normalize("NFC", n).startswith(prefix)]
            rel = os.path.relpath(base, self.root)
            at = (lambda n: n) if rel == "." else (lambda n: rel + "/" + n)
            for d in dirs:
                folders.add(S.nfc(at(d)))
            for n in names:
                p = os.path.join(base, n)
                if n.endswith(".hearthtmp") or os.path.islink(p) or not os.path.isfile(p):
                    continue
                try:
                    files[S.nfc(at(n))] = self.sha(p)
                except FileNotFoundError:
                    pass
        return files, folders

    def sha(self, path):
        st = os.stat(path)
        key = (st.st_ino, st.st_size, st.st_mtime_ns, st.st_ctime_ns)
        with self.lock:
            had = self.known.get(path)
        if had and had[0] == key:
            return had[1]
        digest = S.file_sha(path)
        after = os.stat(path)
        # Remembered only once the file has been at rest for two seconds: two
        # writes within the clock's step leave the same times.
        if (after.st_ino, after.st_size, after.st_mtime_ns, after.st_ctime_ns) == key and \
                time.time_ns() - max(key[2], key[3]) > 2_000_000_000 and key[2] <= time.time_ns():
            with self.lock:
                self.known[path] = (key, digest)
        return digest


# ----- people: the web API and WebDAV -------------------------------------

Answer = collections.namedtuple("Answer", "status headers body")


class Line(Exception):
    """No answer (the server is away)."""


class Http:
    """One person's requests. Every one has a time limit and goes to
    acts.log: method, path, status, seconds; never a body or a header."""

    def __init__(self, url, name, acts):
        self.url = url.rstrip("/")
        self.name = name
        self.acts = acts
        # No proxy: the Hearth of a test is on this machine or its network.
        self.opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))

    def send(self, method, path, data=None, headers=None, timeout=120, into=None):
        req = urllib.request.Request(self.url + path, data=data, method=method, headers=headers or {})
        t0 = time.time()
        try:
            try:
                with self.opener.open(req, timeout=timeout) as r:
                    status, got = r.status, r.headers
                    if into is None:
                        body = r.read()
                    else:
                        while True:
                            block = r.read(MIB)
                            if not block:
                                break
                            into.update(block)
                        body = b""
            except urllib.error.HTTPError as e:
                status, got, body = e.code, e.headers, e.read()
        except (OSError, http.client.HTTPException) as e:
            self.acts("%s %s %s: no answer (%s)" % (self.name, method, path, type(e).__name__))
            raise Line("%s %s: no answer: %s" % (method, path, e)) from None
        self.acts("%s %s %s: %d (%.2f s)" % (self.name, method, path, status, time.time() - t0))
        return Answer(status, got, body)


def q(**params):
    return "?" + urllib.parse.urlencode({k: v for k, v in params.items() if v is not None}, quote_via=urllib.parse.quote)


def make_person(base):
    """Person, a sync_e2e.Web (so Device.connect takes it) with the file
    routes of internal/httpapi/files.go and shares.go."""

    class Person(base):
        def __init__(self, url, user, password, name, acts):
            super().__init__(url, user, password)
            self.http = Http(url, name, acts)
            self.http.opener = urllib.request.build_opener(
                urllib.request.ProxyHandler({}), urllib.request.HTTPCookieProcessor(self.jar))
            self.opener = self.http.opener
            self.seen = {}

        def req(self, method, path, body=None, data=None, headers=None, ok=None, timeout=120, into=None):
            h = {"Origin": self.url, "X-CSRF-Token": self.csrf}
            if body is not None:
                data = json.dumps(body).encode()
                h["Content-Type"] = "application/json"
            elif data is not None:
                h["Content-Type"] = "application/octet-stream"
            h.update(headers or {})
            a = self.http.send(method, "/api/v1" + path, data, h, timeout, into)
            good = (200 <= a.status < 300) if ok is None else a.status in ok
            if not good:
                raise S.Failure("the web API answered %s %s with %d: %s"
                                % (method, path, a.status, a.body[:300].decode("utf-8", "replace")))
            return a

        def json(self, method, path, body=None, **kw):
            a = self.req(method, path, body, **kw)
            return json.loads(a.body) if a.body else {}

        # files.go: files-list, files-stat, files-mkdir, files-move, files-delete
        def list(self, path):
            return self.json("GET", "/files/list" + q(path="/" + path))["children"]

        def stat(self, path):
            a = self.req("GET", "/files/stat" + q(path="/" + path), ok=(200, 404))
            return json.loads(a.body) if a.status == 200 else None

        def mkdir(self, path):
            return self.json("POST", "/files/folder", {"path": "/" + path})

        def move(self, src, dst):
            return self.json("POST", "/files/move", {"from": "/" + src, "to": "/" + dst})

        def delete(self, path):
            self.req("DELETE", "/files" + q(path="/" + path))

        def put(self, path, data, etag=None, overwrite=True, mtime=None, ok=None):
            """A small file, in one request, as upload.ts sends it; with an
            etag as an editor saves (files.go: putInput.IfMatch)."""
            h = {"If-Match": '"%s"' % etag} if etag else None
            return self.req("PUT", "/files/content" + q(path="/" + path, overwrite="true" if overwrite else "false", mtime=mtime),
                            data=data, headers=h, ok=ok)

        def sha(self, path, entry=None):
            h = hashlib.sha256()
            self.req("GET", "/files/content" + q(path="/" + path), into=h, timeout=900)
            return h.hexdigest()

        def tree(self, prefix=""):
            """What Hearth lists for this person, files by the SHA-256 of
            what it hands out, as a snapshot of a folder."""
            files, folders = {}, set()
            todo = [c for c in self.list("") if top_of(c["path"].strip("/")).startswith(prefix)]
            with concurrent.futures.ThreadPoolExecutor(8) as pool:
                while todo:
                    deeper, need = [], []
                    for c in todo:
                        p = c["path"].strip("/")
                        if c["isDir"]:
                            folders.add(p)
                            deeper.append(p)
                            continue
                        key = (c["id"], c["etag"], c["size"])
                        if key in self.seen:
                            files[p] = self.seen[key]
                        else:
                            need.append((p, key))
                    for (p, key), digest in zip(need, pool.map(lambda n: self.sha(n[0]), need)):
                        files[p] = self.seen[key] = digest
                    todo = [c for kids in pool.map(self.list, deeper) for c in kids]
            return files, folders

        # upload.ts: start with inPlace, chunks with their offset, finish
        def upload(self, path, maker, hold=None, give_up=None, patient=0):
            """A chunked upload, PARALLEL chunks at a time. maker: a Maker.
            hold(n): called before chunk n (from 0) is made. give_up: a fraction
            after which the upload is dropped (uploads-abort). patient: for
            so many seconds a request without an answer, or a 502 to 504,
            is sent again (the browser's retry), and a 401 signs in anew."""
            uid = "tog%d-%s" % (os.getpid(), os.urandom(6).hex())
            end = time.time() + patient

            def again(method, where, body=None, data=None, ok=None, timeout=300):
                while True:
                    try:
                        a = self.req(method, where, body, data, ok=(ok or tuple(range(200, 300))) + (401, 502, 503, 504), timeout=timeout)
                    except Line:
                        if time.time() > end:
                            raise
                        time.sleep(1)
                        continue
                    if a.status not in (401, 502, 503, 504):
                        return a
                    if time.time() > end:
                        raise S.Failure("the web API answered %s %s with %d" % (method, where, a.status))
                    time.sleep(1)
                    if a.status == 401:
                        with contextlib.suppress(Exception):
                            self.sign_in()

            # 409 upload_exists: a start repeated after a lost answer.
            again("POST", "/files/uploads?inPlace=true", {"id": uid, "path": "/" + path, "size": maker.size}, ok=(201, 409))
            count = (maker.size + CHUNK - 1) // CHUNK
            stop = int(count * give_up) if give_up is not None else count
            with concurrent.futures.ThreadPoolExecutor(PARALLEL) as pool:
                going = collections.deque()
                for n in range(stop):
                    if hold:
                        hold(n)
                    data = maker.chunk(n)
                    going.append(pool.submit(again, "PUT", "/files/uploads/%s/%d?offset=%d" % (uid, n + 1, n * CHUNK), None, data))
                    if len(going) >= PARALLEL:
                        going.popleft().result()
                while going:
                    going.popleft().result()
            if give_up is not None:
                self.req("DELETE", "/files/uploads/" + uid)
                return uid
            a = again("POST", "/files/uploads/%s/finish" % uid,
                      {"path": "/" + path, "size": maker.size, "mtime": int(time.time()), "overwrite": True},
                      ok=(200, 404), timeout=1800)
            if a.status == 404:
                # The finish may have happened and only its answer was lost
                # (sync-api.md 14.5: "may or may not have happened").
                n = self.stat(path)
                if not n or n["size"] != maker.size:
                    raise S.Failure("the finish of the upload of %s answered 404, and the file is not there whole" % path)
            return uid

        # files.go: trash, versions
        def trash(self):
            return self.json("GET", "/trash")["items"] or []

        def trash_item(self, path):
            for t in self.trash():
                if t["originalPath"].strip("/") == path:
                    return t
            return None

        def restore(self, item_id, ok=None):
            return self.req("POST", "/trash/%d/restore" % item_id, ok=ok)

        def empty_trash(self):
            self.req("DELETE", "/trash", timeout=600)

        def versions(self, path):
            """{sha256: version id} of a file's kept contents."""
            out = {}
            for v in self.json("GET", "/files/versions" + q(path="/" + path))["versions"] or []:
                h = hashlib.sha256()
                self.req("GET", "/files/versions/%d/content" % v["id"] + q(path="/" + path), into=h, timeout=900)
                out[h.hexdigest()] = v["id"]
            return out

        def restore_version(self, path, vid):
            self.req("POST", "/files/versions/%d/restore" % vid, {"path": "/" + path})

        # shares.go: share-recipients, share-create, share-update, share-delete
        def user_id(self, username):
            people = self.json("GET", "/shares/recipients" + q(q=username))["people"]
            for p in people:
                if p.get("sub", "").lower() == username.lower():
                    return p["id"]
            raise S.Failure("Hearth's sharing panel does not find the other account")

        def share(self, path, with_id, rights):
            return self.json("POST", "/shares", {"path": "/" + path, "type": "user", "withId": with_id, "permissions": rights})["id"]

        def set_rights(self, share_id, rights):
            self.req("PATCH", "/shares/%d" % share_id, {"permissions": rights})

        def unshare(self, share_id):
            self.req("DELETE", "/shares/%d" % share_id)

    return Person


class Dav:
    """WebDAV as a file manager speaks it: HTTP Basic with an app password
    (internal/webdav/handler.go, authenticate: the account's own password
    is never accepted there)."""

    BASE = "/remote.php/dav/files/"
    LOCK = (b'<?xml version="1.0" encoding="utf-8"?><d:lockinfo xmlns:d="DAV:"><d:lockscope><d:exclusive/></d:lockscope>'
            b'<d:locktype><d:write/></d:locktype><d:owner>together</d:owner></d:lockinfo>')

    def __init__(self, person, acts):
        # settings.go: app-password-create (answers appPassword, loginName, secret)
        made = person.json("POST", "/me/app-passwords", {"name": "together"})
        SECRETS.add(made["secret"])
        basic = base64.b64encode((made["loginName"] + ":" + made["secret"]).encode()).decode()
        SECRETS.add(basic)
        self.person, self.id = person, made["appPassword"]["id"]
        self.auth = {"Authorization": "Basic " + basic}
        self.http = Http(person.url, "dav", acts)
        self.root = self.BASE + urllib.parse.quote(made["loginName"]) + "/"

    def at(self, path):
        return self.root + urllib.parse.quote(path)

    def full(self, path):
        return self.http.url + self.at(path)

    def do(self, method, path, want, data=None, **headers):
        h = dict(self.auth)
        h.update({k.replace("_", "-"): v for k, v in headers.items()})
        a = self.http.send(method, self.at(path), data, h)
        if want is not None and a.status != want:
            raise S.Failure("WebDAV %s %s answered %d, want %d" % (method, path, a.status, want))
        return a

    def lock(self, path, seconds, depth="0"):
        a = self.do("LOCK", path, 200, self.LOCK, Timeout="Second-%d" % seconds, Depth=depth, Content_Type="application/xml")
        return a.headers["Lock-Token"].strip("<> ")

    def unlock(self, path, token):
        self.do("UNLOCK", path, 204, Lock_Token="<%s>" % token)

    def held(self, path, token):
        return "<%s> (<%s>)" % (self.full(path), token)

    def end(self):
        self.person.req("DELETE", "/me/app-passwords/%d" % self.id)


class Maker:
    """The bytes of one large file, chunk by chunk, the same every time."""

    def __init__(self, ident, size):
        self.ident, self.size = ident, size
        self.digest = None

    def chunk(self, n):
        return S.content(self.ident * 1000003 + n, min(CHUNK, self.size - n * CHUNK))

    def chunks(self):
        return (self.size + CHUNK - 1) // CHUNK

    def sha(self):
        if self.digest is None:
            h = hashlib.sha256()
            for n in range(self.chunks()):
                h.update(self.chunk(n))
            self.digest = h.hexdigest()
        return self.digest

    def write(self, path):
        h = hashlib.sha256()
        with open(path, "wb") as f:
            for n in range(self.chunks()):
                data = self.chunk(n)
                h.update(data)
                f.write(data)
        self.digest = h.hexdigest()


# ----- the desktops --------------------------------------------------------


def make_desktop(base):
    class Desktop(base):
        """One device; its home, folder, log and trace lie in the case's
        folder. Every command has a short limit."""

        def __init__(self, name, binary, work, url, exclude=()):
            super().__init__(name, binary, work, url, {"HEARTH_SYNC_TRACE": os.path.join(work, name + ".trace")})
            self.exclude = list(exclude)
            self.eye = Eye(self.root)
            self.connected = False

        def cmd(self, *args, check=True, timeout=60):
            try:
                return super().cmd(*args, check=check, timeout=timeout)
            except subprocess.TimeoutExpired:
                raise S.Failure("%s: hearth-sync %s gave no answer in %d s" % (self.name, args[0], timeout)) from None

        def status(self):
            try:
                return super().status()
            except (S.Failure, ValueError):
                return None

        def connect(self, web):
            # As sync_e2e.Device.connect, with --exclude and a limit: the
            # folders a failed case left in the account stay out.
            os.mkdir(self.root)
            args = [self.binary, "--home", self.home, "connect", self.url, self.root,
                    "--name", "e2e-" + self.name, "--token-store", "file", "--code"]
            for x in self.exclude:
                args += ["--exclude", x]
            p = subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, env=self.env)
            limit = threading.Timer(120, p.kill)
            limit.start()
            seen, verify, code = [], None, None
            try:
                for line in p.stdout:
                    seen.append(line)
                    s = line.strip()
                    if s.startswith("http"):
                        verify = s
                    elif verify and code is None and re.fullmatch(r"[A-Z0-9]{4}-[A-Z0-9]{4}", s):
                        code = s
                        web.approve(verify, code)
                done = p.wait(timeout=130)
            finally:
                limit.cancel()
                if p.poll() is None:
                    p.kill()
            if done != 0:
                raise S.Failure("%s: connect failed (%s):\n%s" % (self.name, done, "".join(seen)))
            self.connected = True

        def tail(self, n=30):
            try:
                with open(self.log_path, "rb") as f:
                    f.seek(0, 2)
                    f.seek(max(0, f.tell() - 20000))
                    return f.read().decode("utf-8", "replace").splitlines()[-n:]
            except OSError as e:
                return ["(no log: %s)" % e]

    return Desktop


# ----- a case's ground -----------------------------------------------------


class Ground:
    """What one case works with: its own folder on disk, its own names in
    the accounts (`self.top` and names that begin with it), two fresh
    devices, and the record of what must be there (sync_e2e.Expected)."""

    def __init__(self, run, name):
        self.run, self.args, self.name = run, run.args, name
        self.web, self.web2 = run.web, run.web2
        self.work = os.path.join(run.work, name)
        os.mkdir(self.work)
        self.top = "t%d-%s" % (os.getpid(), name)
        self.acts_file = open(os.path.join(self.work, "acts.log"), "a", buffering=1)
        self.acts_lock = threading.Lock()
        run.acts_to = self.act
        self.E = S.Expected()
        self.copies = []
        self.A = run.Desktop("A", run.args.bin, self.work, run.args.url, run.left_out)
        self.B = run.Desktop("B", run.args.bin, self.work, run.args.url, run.left_out)
        self.devs = [self.A, self.B]
        self.destroyed = 0
        self.notes = 0
        self.dav = None
        self.ident = 0
        self.ident_lock = threading.Lock()

    def act(self, text):
        t = time.time()
        line = "%s.%03d %s\n" % (time.strftime("%H:%M:%S", time.localtime(t)), t % 1 * 1000, clean(text))
        with self.acts_lock:
            if not self.acts_file.closed:
                self.acts_file.write(line)

    def note(self, text):
        self.notes += 1
        say("  NOTE %s: %s" % (self.name, text))
        self.act("NOTE " + text)

    def info(self, text):
        say("  %s: %s" % (self.name, text))
        self.act("-- " + text)

    def up(self):
        for d in self.devs:
            self.act("connect and start " + d.name)
            d.connect(self.web)
            d.start()

    def down(self):
        for d in self.devs:
            try:
                d.stop()
            except Exception as e:  # noqa: BLE001  (must go on to the next)
                say("  %s: %s" % (self.name, e))

    # -- content and local acts

    def seed(self):
        """A number no other content of any run has."""
        with self.ident_lock:
            self.ident += 1
            ident = self.ident
        return ident, int.from_bytes(hashlib.sha256(("%s/%d" % (self.top, ident)).encode()).digest()[:6], "big")

    def new(self, size=None):
        ident, seed = self.seed()
        return S.content(seed, size or 2000 + 997 * (ident % 90))

    def maker(self, mib):
        return Maker(self.seed()[1], mib * MIB - 12345)

    def write(self, dev, rel, data, record=True):
        self.act("desktop %s writes %s (%s)" % (dev.name, rel, sha(data)[:12]))
        p = os.path.join(dev.root, rel)
        with open(p, "wb") as f:
            f.write(data)
        if record:
            self.E.wrote(rel, sha(data))
        return sha(data)

    def remove(self, dev, rel, record=True):
        self.act("desktop %s removes %s" % (dev.name, rel))
        p = os.path.join(dev.root, rel)
        if os.path.isdir(p):
            files = len(self.E.under(rel)[0])
            shutil.rmtree(p)
            self.destroyed += files
            if record:
                self.E.removed_tree(rel)
        else:
            os.remove(p)
            self.destroyed += 1
            if record:
                self.E.removed(rel)

    def rename(self, dev, src, dst, record=True):
        self.act("desktop %s renames %s to %s" % (dev.name, src, dst))
        os.rename(os.path.join(dev.root, src), os.path.join(dev.root, dst))
        if record:
            self.E.moved(src, dst)

    # -- web acts, recorded

    def web_mkdir(self, rel):
        self.web.mkdir(rel)
        self.E.made_folder(rel)

    def web_put(self, rel, data, **kw):
        a = self.web.put(rel, data, **kw)
        self.E.wrote(rel, sha(data))
        return a

    def web_fill(self, folder, names, size=None):
        """Many small files through the web, eight people's worth at once."""
        jobs = [(folder + "/" + n, self.new(size)) for n in names]
        with concurrent.futures.ThreadPoolExecutor(8) as pool:
            list(pool.map(lambda j: self.web_put(*j), jobs))

    # -- waiting

    def wait(self, what, fn, timeout, pause=0.5):
        """Until fn answers something true; a Failure after timeout."""
        t0 = time.time()
        while True:
            try:
                got = fn()
            except Line:
                got = None
            if got:
                return got
            if time.time() - t0 > timeout:
                raise S.Failure("waited %d s in vain for: %s" % (timeout, what))
            time.sleep(pause)

    def has(self, dev, rel, digest):
        p = os.path.join(dev.root, rel)
        try:
            return os.path.isfile(p) and dev.eye.sha(p) == digest
        except FileNotFoundError:
            return False

    def problem(self, dev, kind, rel):
        """The device's listing of an item, by kind (the names of
        ProblemKind in crates/core/src/tree.rs, as host.rs writes them)."""
        for p in (dev.status() or {}).get("problems", []):
            if p["kind"] == kind and S.nfc(p["path"]).strip("/") == rel:
                return p
        return None

    def approve(self, d, s):
        """The mass-change guard (sync.md 3.11: more than 50 files and more
        than a quarter of a mount). The script is the person, and says yes
        to no more than the people of this case removed or overwrote."""
        if not (s and s["state"] == "stopped" and s.get("mass_change")):
            return
        n = sum(m["count"] for m in s["mass_change"])
        if n > self.destroyed:
            raise S.Failure("%s asks before %d files are removed or overwritten, but the people of this case removed "
                            "or overwrote only %d: %s" % (d.name, n, self.destroyed, json.dumps(s["mass_change"])[:600]))
        self.info("%s asks before %d files are removed or overwritten (people did %d); approved" % (d.name, n, self.destroyed))
        d.cmd("approve")

    def settle(self, judge=None, timeout=None, problems=None, devs=None):
        """Waits until every device says it is up to date with nothing in
        flight, twice in a row, and `judge` finds nothing to complain of in
        ({device: its tree}, Hearth's tree). Without a judge: every device
        and Hearth hold exactly the record (self.E) and one conflict copy
        for each of self.copies. `problems(device name, problem)` says
        whether a listed item is expected; none is otherwise
        (README: `status` says what is not synced and why)."""
        timeout = timeout or self.args.settle_timeout
        devs = devs or self.devs

        def exact(trees, hearth):
            files, folders = self.E.tree()
            out = []
            for name, t in list(trees.items()) + [("Hearth", hearth)]:
                out += ["%s: %s" % (name, c) for c in complaints(t, files, folders, self.copies)]
            # The copies' names must be the same everywhere.
            for name, t in trees.items():
                if not out and t != hearth:
                    out.append("%s and Hearth differ: %s" % (name, S.describe_difference(t, hearth, 5, name, "Hearth")))
            return out

        judge = judge or exact
        t0 = time.time()
        calm = wrong = 0
        last, states = ["never up to date"], []
        while time.time() - t0 < timeout:
            states = [d.status() for d in devs]
            for d, s in zip(devs, states):
                self.approve(d, s)
                if d.proc is not None and d.proc.poll() is not None:
                    raise S.Failure("%s: hearth-sync ended by itself (%s)" % (d.name, d.proc.returncode))
            calm = calm + 1 if all(s and s["state"] == "up_to_date" and s["in_flight"] == 0 for s in states) else 0
            if calm < 2:
                time.sleep(1)
                continue
            before = last
            try:
                trees = {d.name: only(d.eye.tree(self.top), self.top) for d in devs}
                hearth = only(self.web.tree(self.top), self.top)
                last = judge(trees, hearth)
            except S.Failure as e:
                # A file moved or removed between the listing and its read.
                last = ["Hearth's tree could not be read whole: %s" % e]
            except Line as e:
                last = [str(e)]
            if not last:
                states = [d.status() for d in devs]
                if all(s and s["state"] == "up_to_date" for s in states):
                    odd = ["%s: %s (%s: %s)" % (d.name, p["path"], p["kind"], p["reason"])
                           for d, s in zip(devs, states) for p in s["problems"]
                           if top_of(S.nfc(p["path"]).strip("/")) not in self.run.left_out
                           and not (problems and problems(d.name, p))]
                    if not odd:
                        return trees, hearth
                    last = ["listed as not synced: " + x for x in odd]
            # At rest and wrong in the same way for over two minutes (longer
            # than the client takes to confirm a missing item: config.rs,
            # missing_confirm_s and confirm_scan_gap_s): it stays so.
            wrong = wrong + 1 if last == before else 0
            if wrong >= 45:
                break
            time.sleep(3)
        raise S.Failure("not as it must be after %d s (devices: %s): %s"
                        % (time.time() - t0, [(s or {}).get("state") for s in states], short(last, 12)))

    def begin(self, files=()):
        """The case's folder made on the web with files in it, and both
        devices brought level."""
        self.web_mkdir(self.top)
        for rel in files:
            self.web_put(self.top + "/" + rel, self.new())
        self.up()
        self.settle()

    def evidence(self):
        """After a failure: each folder against what Hearth lists, the
        client's status, the end of its log. Nothing here may raise."""
        def part(title, fn):
            try:
                say("  %s\n%s" % (title, fn() or "  (the same)"))
            except Exception as e:  # noqa: BLE001
                say("  %s: cannot be told: %s" % (title, e))

        hearth = None
        try:
            hearth = only(self.web.tree(self.top), self.top)
        except Exception as e:  # noqa: BLE001
            say("  Hearth's tree cannot be read: %s" % e)
        for d in self.devs:
            if hearth is not None:
                part("%s against Hearth (this device | Hearth):" % d.name, lambda d=d: S.describe_difference(
                    only(d.eye.tree(self.top), self.top), hearth, 40, "this device", "Hearth"))
            part("%s: status" % d.name, lambda d=d: self.status_text(d))
            part("%s: the last lines of %s" % (d.name, d.log_path), lambda d=d: "\n".join("    " + x for x in d.tail()))

    @staticmethod
    def status_text(d):
        s = d.status()
        if s is None:
            return "    no answer (process: %s)" % (d.proc and d.proc.poll())
        out = ["    state %s, %s in flight, stopped: %s" % (s["state"], s["in_flight"], s.get("stopped"))]
        out += ["    not synced: %s (%s: %s)" % (p["path"], p["kind"], p["reason"]) for p in s["problems"][:20]]
        out += ["    conflict copy: %s" % c for c in s["conflicts"][:20]]
        out += ["    large change waits: %s" % json.dumps(m) for m in s.get("mass_change", [])[:5]]
        out += ["    lately: %s %s" % (a["kind"], a["path"]) for a in s.get("activity", [])[:10]]
        return "\n".join(out)


def need(ok, text):
    if not ok:
        raise S.Failure(text)


# ----- the cases -----------------------------------------------------------


def case_web_edit(g):
    T, A, B = g.top, g.A, g.B
    rounds = [("desktop-first", A), ("web-first", A), ("same-instant", A),
              ("desktop-first-b", B), ("web-first-b", B), ("paused", A)]
    g.begin(["idle.txt"] + [r + ".txt" for r, _ in rounds])

    # A web edit reaches an idle desktop: sync.md 3.5, row none/edit:
    # "download"; sync-api.md 6.7 (the client holds a wait open).
    data = g.new()
    g.web_put(T + "/idle.txt", data)
    t0 = time.time()
    for d in g.devs:
        g.wait("the web's edit on " + d.name, lambda: g.has(d, T + "/idle.txt", sha(data)), 120, 0.1)
    g.info("a web edit was on both idle desktops after %.1f s" % (time.time() - t0))
    g.settle()

    # Both edit one file within a second. sync.md 3.5, A (edit against
    # edit): "the remote version is downloaded to the name, the local version
    # becomes a conflict copy beside it, and the conflict copy is uploaded as
    # a new file. Both versions end up on every device"; I9: exactly one copy.
    # The web saves with If-Match, as an editor does (files.go, putInput).
    done = []
    for name, dev in rounds:
        rel = T + "/" + name + ".txt"
        etag = g.web.stat(rel)["etag"]
        here, there = g.new(), g.new()
        if name == "paused":
            # Sure to collide, whatever the speeds: the desktop's edit is
            # made while it is paused (README: pause, resume).
            dev.cmd("pause")
            g.write(dev, rel, here, record=False)
            st = g.web.put(rel, there, etag=etag, ok=(200, 412)).status
            dev.cmd("resume")
        elif name.startswith("desktop-first"):
            g.write(dev, rel, here, record=False)
            st = g.web.put(rel, there, etag=etag, ok=(200, 412)).status
        elif name.startswith("web-first"):
            st = g.web.put(rel, there, etag=etag, ok=(200, 412)).status
            g.write(dev, rel, here, record=False)
        else:
            with concurrent.futures.ThreadPoolExecutor(1) as pool:
                f = pool.submit(g.web.put, rel, there, etag, True, None, (200, 412))
                g.write(dev, rel, here, record=False)
                st = f.result().status
        done.append((name, rel, sha(here), sha(there), st))

    real = []

    def judge(trees, hearth):
        out = []
        real.clear()
        for name, rel, here, there, st in done:
            copies = sorted(p for p, h in hearth[0].items() if is_copy_of(p, rel))
            if st == 412:
                # files.go: "412 'The file changed meanwhile'": the desktop
                # was first, and the web's person was told; nothing of theirs
                # was taken. Only the desktop's content can be there.
                want = {rel: here}
                if copies or hearth[0].get(rel) != here:
                    out.append("%s: the web's save was refused, yet Hearth has %s and copies %s"
                               % (name, hearth[0].get(rel, "nothing")[:12], copies))
                real.append((name, "the desktop was first, the web's save was refused (412)"))
            elif hearth[0].get(rel) == here and not copies and there in g.web.versions(rel):
                # The desktop had already taken in the web's edit: an edit
                # after an edit (restore.go/write.go: the older is a version).
                want = {rel: here}
                real.append((name, "the desktop's edit came after the web's; the web's is a version"))
            else:
                want = {rel: there}
                if hearth[0].get(rel) != there:
                    out.append("%s: %s must hold the web's content" % (name, rel))
                if [hearth[0][c] for c in copies] != [here]:
                    out.append("%s: want exactly one conflict copy with the desktop's content, there are %s; that content is at %s"
                               % (name, copies, [p for p, h in hearth[0].items() if h == here]))
                real.append((name, None))
            for c in copies:
                want[c] = hearth[0][c]
            for dn, t in trees.items():
                for p, h in want.items():
                    if t[0].get(p) != h:
                        out.append("%s: %s is not as on Hearth" % (dn, p))
        for dn, t in trees.items():
            if t != hearth and not out:
                out.append("%s and Hearth differ" % dn)
        return out

    g.settle(judge)
    for name, why in real:
        if why:
            g.note("round %s was no collision: %s" % (name, why))
    need(not dict(real)["paused"], "the round made while the desktop was paused must be a collision, and was not")
    g.info("%d of %d rounds collided; each gave one conflict copy, both contents on both desktops and Hearth"
           % (sum(1 for _, w in real if not w), len(real)))


def case_web_rename(g):
    T, A, B = g.top, g.A, g.B
    g.web_mkdir(T)
    for d in ("work", "moved", "del-run", "del-paused"):
        g.web_mkdir(T + "/" + d)
    n = g.args.rename_files
    g.web_fill(T + "/work", ["f%03d.txt" % i for i in range(n)], 3000)
    g.web_fill(T + "/del-run", ["d%03d.txt" % i for i in range(n)], 3000)
    g.web_fill(T + "/del-paused", ["d%03d.txt" % i for i in range(20)], 3000)
    g.up()
    g.settle()

    # Moved and renamed on the web while a program on the desktop goes on
    # writing into it (through its open folder, as a program whose working
    # folder it is). sync.md 3.5, folders none/move: "move locally"; an entry
    # has an id and keeps it over a move (sync-api.md 6.10), and a create
    # names its parent by id (9.1), so what is written belongs to the folder
    # wherever it now is.
    made, errors = {}, []

    def writer():
        fd = os.open(os.path.join(A.root, T, "work"), os.O_RDONLY | os.O_DIRECTORY)
        try:
            for i in range(60):
                name, data = "new%02d.txt" % i, g.new(1500)
                f = os.open(name, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o644, dir_fd=fd)
                with os.fdopen(f, "wb") as out:
                    out.write(data)
                made[name] = sha(data)
                g.act("desktop A writes %s into the open folder" % name)
                time.sleep(0.15)
        except OSError as e:
            errors.append("after %d files: %s" % (len(made), e))
        finally:
            os.close(fd)

    w = threading.Thread(target=writer, daemon=True)
    w.start()
    time.sleep(2)
    g.web.move(T + "/work", T + "/moved/work renamed")
    time.sleep(3)
    g.web.move(T + "/moved/work renamed", T + "/moved/twice")
    w.join(120)
    need(not w.is_alive(), "the writer did not end")
    g.E.moved(T + "/work", T + "/moved/twice")
    for name, h in made.items():
        g.E.wrote(T + "/moved/twice/" + name, h)
    if errors:
        g.note("the folder the program had open was taken away under it, %s" % errors[0])
    g.settle()
    g.info("moved and renamed twice on the web during %d writes: %d files at the new place everywhere" % (len(made), n + len(made)))

    # Deleted on the web while the desktop edits a file in it. sync.md 3.5,
    # B: "The edit wins: the file is uploaded again as a new file at its
    # local path (its folders are made again if they went too)"; F: what was
    # unchanged goes. First with the desktop paused, so that the order is sure.
    A.cmd("pause")
    kept = T + "/del-paused/d007.txt"
    data = g.new()
    g.write(A, kept, data, record=False)
    g.web.delete(T + "/del-paused")
    g.destroyed += 20
    g.E.removed_tree(T + "/del-paused")
    g.E.wrote(kept, sha(data))
    A.cmd("resume")
    g.settle()
    g.info("deleted on the web, edited on the paused desktop: only the edited file is back, everywhere")

    # And with the desktop running: an edit before and one after the delete.
    first, second = T + "/del-run/d003.txt", T + "/del-run/d004.txt"
    d1, d2 = g.new(), g.new()
    g.write(A, first, d1, record=False)
    g.web.delete(T + "/del-run")
    g.destroyed += n
    late = True
    try:
        # Opened to be changed, not made: an editor saving an open file.
        with open(os.path.join(A.root, second), "r+b") as f:
            f.truncate(0)
            f.write(d2)
    except FileNotFoundError:
        late = False
        g.note("the folder had left the desktop before the second edit could be made")
    g.E.removed_tree(T + "/del-run")
    edits = {first: sha(d1)}
    if late:
        edits[second] = sha(d2)

    in_trash = set()

    def judge(trees, hearth):
        out = []
        in_trash.clear()
        files, folders = g.E.tree()
        for p, h in edits.items():
            if hearth[0].get(p) == h:
                files[p] = h
            else:
                in_trash.add(p)
        for name, t in list(trees.items()) + [("Hearth", hearth)]:
            out += ["%s: %s" % (name, c) for c in complaints(t, files, folders)]
        return out

    g.settle(judge)
    if in_trash:
        # The edit had reached Hearth before the delete, which then deleted
        # the edited file: sync-api.md 4 (`trash`: "A delete here goes to
        # Hearth's trash"). It must be in there, with the edited content.
        item = g.web.trash_item(T + "/del-run")
        need(item, "edits that are in no folder (%s) and no deleted folder in the trash" % sorted(in_trash))
        g.web.restore(item["id"])
        back = g.web.tree(g.top)[0]
        for p in sorted(in_trash):
            need(edits[p] in {h for q_, h in back.items() if q_.startswith(T + "/del-run")},
                 "the edit of %s is neither in the folder nor in Hearth's trash: lost" % p)
        g.note("%d of %d edits reached Hearth before the delete and went to its trash with the folder (found there, whole)"
               % (len(in_trash), len(edits)))
    else:
        g.info("deleted on the web while the running desktop edited: the %d edited files stay, everywhere" % len(edits))


def case_offline(g):
    T = g.top
    names = ["same", "only-a", "only-b", "only-web", "gone-web", "gone-a", "renamed-a", "equal"]
    g.begin(["base.txt"])
    for r, order in ((1, "AB"), (2, "BA")):
        R = "%s/round%d" % (T, r)
        g.web_mkdir(R)
        for n in names:
            g.web_put("%s/%s.txt" % (R, n), g.new())
        g.settle()
        for d in g.devs:
            d.stop()
        f = lambda n: "%s/%s.txt" % (R, n)  # noqa: E731
        # One file changed by all three: sync.md 3.5 A, twice: Hearth's
        # version keeps the name, each desktop's becomes its conflict copy.
        a, b, w = g.new(), g.new(), g.new()
        g.write(g.A, f("same"), a, record=False)
        g.write(g.B, f("same"), b, record=False)
        g.web_put(f("same"), w)
        g.copies += [(f("same"), sha(a)), (f("same"), sha(b))]
        # Different files: each change reaches everyone.
        g.write(g.A, f("only-a"), g.new())
        g.write(g.B, f("only-b"), g.new())
        g.web_put(f("only-web"), g.new())
        g.write(g.A, R + "/new-a.txt", g.new())
        g.write(g.B, R + "/new-b.txt", g.new())
        # Deleted on the web, edited on A: B (edit against delete), the edit wins.
        g.web.delete(f("gone-web"))
        g.write(g.A, f("gone-web"), g.new())
        # Deleted on A, edited on the web: E, the edit wins.
        g.remove(g.A, f("gone-a"), record=False)
        g.web_put(f("gone-a"), g.new())
        # Renamed on A, edited on the web: move/edit, "move on Hearth; download".
        g.rename(g.A, f("renamed-a"), R + "/new name.txt")
        data = g.new()
        g.web.put(f("renamed-a"), data)
        g.E.wrote(R + "/new name.txt", sha(data))
        # The same edit on both desktops: A, "If the two hashes are equal,
        # nothing moves": no conflict copy.
        data = g.new()
        g.write(g.A, f("equal"), data)
        g.write(g.B, f("equal"), data, record=False)
        # And one new file of the same name with two contents, one on each:
        # creations, "remote keeps the name; local becomes a conflict copy":
        # the desktop started first is the one Hearth hears first.
        one, two = (g.A, g.B) if order == "AB" else (g.B, g.A)
        g.write(one, R + "/both-new.txt", g.new())
        h = g.write(two, R + "/both-new.txt", g.new(), record=False)
        g.copies.append((R + "/both-new.txt", h))

        one.start()
        # Until Hearth has heard all of the first one.
        g.wait("%s to be up to date alone" % one.name,
               lambda: (one.status() or {}).get("state") == "up_to_date" and g.has_settled(one), g.args.settle_timeout, 1)
        two.start()
        g.settle()
        g.info("started again %s then %s: every change is everywhere, one conflict copy for each losing version" % tuple(order))


def _has_settled(self, dev):
    """Up to date twice, a second apart, with nothing in flight."""
    for _ in range(2):
        s = dev.status()
        if not s or s["state"] != "up_to_date" or s["in_flight"]:
            return False
        time.sleep(1)
    return True


Ground.has_settled = _has_settled


class Watch(threading.Thread):
    """Looks at paths on the devices four times a second while a case goes
    on. A file seen must have one of the whole sizes given (none: must not
    be there at all)."""

    def __init__(self, g, rel, sizes):
        super().__init__(daemon=True)
        self.g, self.rel, self.sizes = g, rel, sizes
        self.bad = []
        self.looks = 0
        self.over = threading.Event()
        self.start()

    def run(self):
        while not self.over.wait(0.25):
            self.looks += 1
            for d in self.g.devs:
                try:
                    size = os.stat(os.path.join(d.root, self.rel)).st_size
                except OSError:
                    continue
                if size not in self.sizes and len(self.bad) < 5:
                    self.bad.append("%s had %s with %d bytes" % (d.name, self.rel, size))

    def end(self):
        self.over.set()
        self.join(5)
        need(not self.bad, "%s: %s" % ("half a file was seen" if self.sizes else "a cancelled upload was seen", short(self.bad)))


def transfer(dev, rel, direction):
    for t in (dev.status() or {}).get("transfers", []):
        if t["direction"] == direction and S.nfc(t["path"]).strip("/") == rel:
            return t
    return None


def case_big(g):
    T, A, B = g.top, g.A, g.B
    big, web = g.args.big_mib, g.args.web_mib
    room = shutil.disk_usage(g.work).free // MIB
    # Two desktops, each with both versions of the large file and the
    # finished upload, a temporary copy of one of them, and the source.
    want = 5 * big + 2 * web + 1024
    need(room > want, "the case big needs about %d MiB free for the desktops' folders in --work, there are %d "
                      "(and Hearth's own disk needs about %d)" % (want, room, 3 * big + web))
    g.begin()
    slow = max(1200, g.args.settle_timeout)

    # A large file going up from the desktop is replaced from the web.
    rel = T + "/big.bin"
    mine, theirs = g.maker(big), g.maker(big)
    src = os.path.join(g.work, "source.bin")
    mine.write(src)
    theirs.sha()
    watch = Watch(g, rel, {mine.size})
    g.act("desktop A: big.bin put in place")
    os.rename(src, os.path.join(A.root, rel))
    t0 = time.time()
    g.wait("the desktop's upload to begin", lambda: transfer(A, rel, "up") or g.web.stat(rel), 300, 0.2)
    going = transfer(A, rel, "up")
    g.info("the desktop sends %d MiB (%s); the web's upload to the same name begins"
           % (big, "%d MiB done" % (going["done"] // MIB) if going else "done already"))
    if not going:
        g.note("the desktop's upload was over before the web's began: no overlap")
    g.web.upload(rel, theirs)
    g.info("the web's upload was finished after %.0f s" % (time.time() - t0))

    how = []

    def judge(trees, hearth):
        # Whichever finished first, the web's content has the name: the
        # desktop first, then the web's finish replaces it (uploads-finish,
        # overwrite) and the desktop's is kept as a version (sync-api.md 4,
        # `versions`); the web first, then "remote keeps the name; local
        # becomes a conflict copy, uploaded" (sync.md 3.5, creations).
        how.clear()
        files, folders = g.E.tree()
        files[rel] = theirs.sha()
        copies = [p for p in hearth[0] if is_copy_of(p, rel)]
        out = []
        for name, t in list(trees.items()) + [("Hearth", hearth)]:
            out += ["%s: %s" % (name, c) for c in complaints(t, files, folders, [(rel, mine.sha())] if copies else ())]
        if not out and not copies:
            if mine.sha() not in g.web.versions(rel):
                out.append("the desktop's content is neither a conflict copy nor a version of %s on Hearth: lost" % rel)
            how.append("the desktop finished first; its content is a version on Hearth")
        elif not out:
            how.append("the web finished first; the desktop's content is a conflict copy everywhere")
        return out

    _, hearth = g.settle(judge, slow)
    # sync.md 3.7: a file is put in place by one rename, never half written.
    watch.end()
    g.info(how[0] + " (%.0f s in all)" % (time.time() - t0))
    g.E.adopt({p: h for p, h in hearth[0].items()}, hearth[1])

    # A web upload cancelled half way: nothing anywhere. files.md and
    # uploads.go: the chunks are staged apart, the file is made by the
    # finish alone; AbortUpload "drops an upload and its chunks".
    rel = T + "/cancelled.bin"
    watch = Watch(g, rel, set())
    gone = g.maker(web)
    uid = g.web.upload(rel, gone, hold=lambda n: need(not (n % 20 == 0 and g.web.stat(rel)), "Hearth shows a file whose upload is not finished"),
                       give_up=0.5)
    need(g.web.stat(rel) is None, "a cancelled upload left a file on Hearth")
    g.web.req("GET", "/files/uploads/" + uid, ok=(404,))  # uploads.go: an upload dropped is not found
    time.sleep(20)
    g.settle()
    watch.end()
    g.info("a web upload of %d MiB cancelled half way: nothing on Hearth nor in %d looks at the desktops" % (web, watch.looks))

    # A web upload finished: whole on both desktops.
    rel = T + "/finished.bin"
    whole = g.maker(web)
    watch = Watch(g, rel, {whole.size})
    t0 = time.time()
    g.web.upload(rel, whole)
    g.E.wrote(rel, whole.sha())
    t1 = time.time()
    g.settle(timeout=slow)
    watch.end()
    g.info("a web upload of %d MiB: sent in %.0f s, whole on both desktops %.0f s later" % (web, t1 - t0, time.time() - t1))


def case_dav(g):
    T, A, B = g.top, g.A, g.B
    g.begin(["locked.txt", "locked-changed.txt", "gone.txt"])
    dav = g.dav = Dav(g.web, g.act)
    for d in ("dir", "dir/sub", "room", "other"):
        g.web_mkdir(T + "/" + d)
    for f in ("dir/a.txt", "dir/sub/b.txt", "room/in.txt", "other/inside.txt"):
        g.web_put(T + "/" + f, g.new())
    g.settle()

    # Statuses: internal/webdav/methods.go (put, wrote, copyMove, created,
    # delete) and its tests; that each reaches the desktops: sync-api.md 6.10.
    p = lambda n: T + "/" + n  # noqa: E731
    data = g.new()
    dav.do("PUT", p("put.txt"), 201, data)
    g.E.wrote(p("put.txt"), sha(data))
    data = g.new()
    dav.do("PUT", p("put.txt"), 204, data)
    g.E.wrote(p("put.txt"), sha(data))
    dav.do("MOVE", p("put.txt"), 201, Destination=dav.full(p("dir/put moved.txt")))
    g.E.moved(p("put.txt"), p("dir/put moved.txt"))
    dav.do("COPY", p("dir"), 201, Destination=dav.full(p("copy-all")), Depth="infinity")
    files, folders = g.E.under(p("dir"))
    now = g.E.tree()[0]
    for f in folders:
        g.E.made_folder(p("copy-all") + f[len(p("dir")):])
    for f in files:
        g.E.wrote(p("copy-all") + f[len(p("dir")):], now[f])
    # methods.go, copyMove: "A folder copied without its contents."
    dav.do("COPY", p("dir"), 201, Destination=dav.full(p("copy-empty")), Depth="0")
    g.E.made_folder(p("copy-empty"))
    dav.do("DELETE", p("gone.txt"), 204)
    g.E.removed(p("gone.txt"))
    dav.do("MOVE", p("dir"), 201, Destination=dav.full(p("dir moved")))
    g.E.moved(p("dir"), p("dir moved"))
    g.destroyed += 5
    g.settle()
    g.info("PUT, MOVE, COPY (infinity and 0) and DELETE are on both desktops")

    # Three things under a lock at once, as each waits for the lock's end.
    # The lock ends by itself after `hold` seconds: a desktop tries again
    # "when the feed shows the file changed, at `until`, or on the slow
    # timer" (sync-api.md 14.2, 423), and releasing a lock is in no feed
    # (6.10: "A lock taken or released: nothing"). So what waits must have
    # arrived soon after `until`, not at the UNLOCK.
    hold = g.args.lock_seconds
    t_lock = time.time()
    tok1 = dav.lock(p("locked.txt"), hold)
    tok2 = dav.lock(p("locked-changed.txt"), hold)
    tok3 = dav.lock(p("room"), hold, "infinity")
    # locks.go: "changes that do not present a covering lock's token are
    # refused (423 Locked)"; conditions_test.go, TestFolderInLockedFolder.
    dav.do("PUT", p("locked.txt"), 423, b"not mine")
    dav.do("MKCOL", p("room/without"), 423)
    dav.do("MKCOL", p("room/with token"), 201, If=dav.held(p("room"), tok3))
    g.E.made_folder(p("room/with token"))
    dav.do("COPY", p("other"), 423, Depth="0", Destination=dav.full(p("room/copied")))
    dav.do("COPY", p("other"), 201, Depth="0", Destination=dav.full(p("room/copied")), If=dav.held(p("room"), tok3))
    g.E.made_folder(p("room/copied"))

    before = g.web.sha(p("locked.txt"))
    one = g.write(A, p("locked.txt"), g.new())
    two = g.write(A, p("locked-changed.txt"), g.new(), record=False)
    g.write(A, p("room/new from A.txt"), g.new())
    # sync-api.md 14.2, 423 `locked`: "wait; show who; ... never make a
    # conflict copy for a lock". The listing is ProblemKind::Locked.
    for rel in ("locked.txt", "locked-changed.txt", "room/new from A.txt"):
        got = g.wait("A to list %s as locked" % rel, lambda: g.problem(A, "Locked", p(rel)), 60)
        g.act("A lists %s: %s" % (rel, got["reason"]))
    need(g.web.sha(p("locked.txt")) == before, "the locked file changed on Hearth without the lock's token")
    need(g.web.stat(p("room/new from A.txt")) is None, "a file was made in a locked folder without the token")
    need(g.has(A, p("locked.txt"), one), "the desktop's edit of the locked file is no longer at its place")
    need(not [x for x in A.eye.tree(T)[0] if COPY.match(os.path.basename(x))], "a conflict copy was made for a lock")
    g.info("edits of locked things wait on the desktop, listed, without a conflict copy")

    # The holder of the lock changes the file, then lets go: an edit
    # against an edit (sync.md 3.5 A): theirs has the name, A's is the copy.
    theirs = g.new()
    dav.do("PUT", p("locked-changed.txt"), 204, theirs, If="(<%s>)" % tok2)
    g.E.wrote(p("locked-changed.txt"), sha(theirs))
    g.copies.append((p("locked-changed.txt"), two))
    for path, tok in (("locked.txt", tok1), ("locked-changed.txt", tok2), ("room", tok3)):
        dav.unlock(p(path), tok)
    t_free = time.time()
    left = t_lock + hold - t_free
    need(left > 0, "the script was too slow: the locks ended before UNLOCK; give --lock-seconds more")
    g.wait("the desktop's edit on Hearth after UNLOCK", lambda: g.web.sha(p("locked.txt")) == one, left + 120, 1)
    g.note("after UNLOCK the desktop's edit reached Hearth in %.0f s (the lock would have ended by itself %.0f s after the "
           "UNLOCK; the documents promise the retry at that time, not at the UNLOCK)" % (time.time() - t_free, left))
    g.settle()
    g.info("everything that waited for a lock has arrived everywhere")
    dav.end()
    g.dav = None


def case_share(g):
    T, A, B, web, web2 = g.top, g.A, g.B, g.web, g.web2
    me = web2.user_id(web.username)
    shares = {}

    def make(name, files):
        web2.mkdir(name)
        for f in files:
            data = g.new()
            web2.put(name + "/" + f, data)
            g.E.wrote(name + "/" + f, sha(data))
        give(name)

    def give(name):
        # shares.go (internal/shares), Create: placed in the recipient's
        # files at once by default, else added by hand (share-place).
        shares[name] = web2.share(name, me, ALL_RIGHTS)
        for _ in range(20):
            if web.stat(name):
                return
            time.sleep(0.5)
        web.req("POST", "/shares/%d/place" % shares[name])

    RO, OUT = T + "-ro", T + "-out"
    make(RO, ["a.txt", "b.txt", "edit.txt", "delete.txt"])
    make(OUT, ["open.txt", "unsent.txt", "still.txt"])
    web2_top = lambda: only(web2.tree(T), T)  # noqa: E731
    g.up()
    g.settle()

    # Both edit, with full rights (31): sync-api.md 5.2; a share is a mount
    # of its own (4) and syncs like one's own files.
    g.write(A, RO + "/a.txt", g.new())
    data = g.new()
    web2.put(RO + "/b.txt", data)
    g.E.wrote(RO + "/b.txt", sha(data))
    g.write(B, RO + "/new from B.txt", g.new())
    g.write(A, OUT + "/still.txt", g.new())
    g.settle()
    t = web2_top()
    c = complaints(t, *g.E.tree())
    need(not c, "the owner's files are not as both made them: " + short(c))
    g.info("both edit in a shared folder: the same with the owner, the receiver and both desktops")

    # The rights cut to read while the desktop has changes not sent.
    # client.md, "Not built, and limits": "a new file is listed, and an
    # edited one comes back from Hearth with yours beside it as a conflict
    # copy"; sync.md 3.5, permissions: "local delete in a read-only folder:
    # the file is downloaded again".
    A.cmd("pause")
    edit = g.write(A, RO + "/edit.txt", g.new(), record=False)
    fresh = g.write(A, RO + "/fresh.txt", g.new(), record=False)
    g.remove(A, RO + "/delete.txt", record=False)
    web2.set_rights(shares[RO], READ_ONLY)
    A.cmd("resume")

    def readonly(trees, hearth):
        files, folders = g.E.tree()
        out = ["Hearth: " + c for c in complaints(hearth, files, folders)]
        out += ["B: " + c for c in complaints(trees["B"], files, folders)]
        mine = dict(files)
        mine[RO + "/fresh.txt"] = fresh
        out += ["A: " + c for c in complaints(trees["A"], mine, folders, [(RO + "/edit.txt", edit)])]
        if not out and not g.problem(A, "ReadOnly", RO + "/fresh.txt"):
            out.append("A: the new file is not listed as not sent")
        if not out:
            # sync.md 3.5: the edit's copy is "listed as 'not uploaded:
            # read-only'"; README: `status` also lists conflict copies.
            s = A.status() or {}
            if not any(is_copy_of(S.nfc(x), RO + "/edit.txt")
                       for x in [q_["path"] for q_ in s.get("problems", [])] + s.get("conflicts", [])):
                out.append("A: the unsent edit's conflict copy is not listed")
        return out

    g.settle(readonly, problems=lambda dev, p: dev == "A" and top_of(p["path"]) == RO)
    g.info("rights cut to read: the unsent edit is a conflict copy beside Hearth's, the unsent new file stays, both listed; "
           "the deleted file is back")

    # The rights back again: no document says what becomes of what waited.
    web2.set_rights(shares[RO], ALL_RIGHTS)
    try:
        g.wait("what waited to be sent", lambda: {edit, fresh} <= set(web2.tree(RO)[0].values()), 90, 3)
        g.note("rights given back: the edit's conflict copy and the new file were sent by themselves")
    except S.Failure:
        g.note("rights given back: after 90 s what waited was still not sent; A lists %s"
               % [(p["path"], p["kind"]) for p in (A.status() or {}).get("problems", [])][:5])
    need({edit, fresh} <= set(A.eye.tree(RO)[0].values()), "unsent content vanished from A when the rights came back")

    # Withdrawn while a file is open on the desktop and another is unsent.
    # sync.md 3.17, R6: "its local folder stays exactly as it is, at its
    # place and under its name, with everything in it. ... nothing in it is
    # uploaded anywhere ... listed once as `no_longer_shared`"
    # (ProblemKind::MountGone).
    owner_before = only(web2.tree(OUT), OUT)
    A.cmd("pause")
    unsent = g.write(A, OUT + "/unsent.txt", g.new(), record=False)
    brand = g.write(A, OUT + "/brand new.txt", g.new(), record=False)
    first, rest = g.new(), g.new()
    f = open(os.path.join(A.root, OUT, "open.txt"), "r+b")
    try:
        f.truncate(0)
        f.write(first)
        f.flush()
        g.act("desktop A: open.txt is open and half written")
        web2.unshare(shares[OUT])
        A.cmd("resume")
        for d in g.devs:
            g.wait("%s to list the folder as no longer shared" % d.name, lambda: g.problem(d, "MountGone", OUT), 180, 1)
        f.write(rest)
    finally:
        f.close()
    opened = sha(first + rest)
    kept_a = dict(owner_before[0])
    kept_a.update({OUT + "/unsent.txt": unsent, OUT + "/brand new.txt": brand, OUT + "/open.txt": opened})
    time.sleep(20)  # long enough for a wrong upload or removal to show

    def departed(trees, hearth):
        mine = lambda t: only(t, OUT)  # noqa: E731
        out = ["A: " + c for c in complaints(mine(trees["A"]), kept_a, {OUT})]
        out += ["B: " + c for c in complaints(mine(trees["B"]), *owner_before)]
        out += ["Hearth still shows the receiver " + p for p in sorted(mine(hearth)[1])]
        everywhere = set(web.tree(T)[0].values()) | set(web2.tree(T)[0].values())
        out += ["content of the departed folder was sent to Hearth: %s" % n for n, h in
                (("unsent.txt", unsent), ("brand new.txt", brand), ("open.txt", opened)) if h in everywhere]
        if only(web2.tree(OUT), OUT) != owner_before:
            out.append("the owner's folder changed")
        return out

    listed = lambda dev, p: top_of(p["path"]) in (OUT, RO)  # noqa: E731
    g.settle(departed, problems=listed)
    g.info("share withdrawn: the folder stays on both desktops, with the file that was open and both unsent ones; nothing of it was sent")

    # Shared again. R6 (ruling of 2026-12-30): "the folder is set aside whole
    # in `.hearthsync/recovered/`, listed there once, and the mount is made
    # from Hearth: nothing in the old folder is sent, compared or merged."
    give(OUT)

    def again(trees, hearth):
        out = ["%s: %s" % (n, c) for n, t in list(trees.items()) + [("Hearth", hearth)]
               for c in complaints(only(t, OUT), *owner_before)]
        found = set()
        for base, _, names in os.walk(os.path.join(A.root, S.ENGINE_DIR, "recovered")):
            for n in names:
                with contextlib.suppress(OSError):
                    found.add(S.file_sha(os.path.join(base, n)))
        out += ["%s of before is not in A's .hearthsync/recovered/: lost" % n for n, h in
                (("unsent.txt", unsent), ("brand new.txt", brand), ("open.txt", opened)) if h not in found]
        if only(web2.tree(OUT), OUT) != owner_before:
            out.append("the owner's folder changed")
        return out

    g.settle(again, problems=lambda dev, p: listed(dev, p) or p["kind"] == "Recovered" or "recovered" in p["path"])
    g.info("shared again: Hearth's state in the folder, the old one whole in .hearthsync/recovered/")


def case_trash(g):
    T, A, B, web = g.top, g.A, g.B, g.web
    p = lambda n: T + "/" + n  # noqa: E731
    g.begin(["back.txt", "taken.txt", "gone.txt", "edited.txt", "v.txt"])
    g.web_mkdir(p("folder"))
    g.web_fill(p("folder"), ["f%d.txt" % i for i in range(5)])
    g.settle()
    had = g.E.tree()[0]

    # Deleted on the desktop: in Hearth's trash (sync-api.md 9.7, 6.10).
    # Another file takes the name of one of them.
    for n in ("back.txt", "taken.txt", "folder"):
        g.remove(A, p(n))
    g.settle()
    g.write(A, p("taken.txt"), g.new())
    g.settle()
    # Restored on the web: 6.10, "upsert (same id; a folder has `list`), at
    # its own name or its restored name (section 4)".
    for n in ("back.txt", "taken.txt", "folder"):
        item = g.wait("%s in the trash" % n, lambda: web.trash_item(p(n)), 30)
        back = json.loads(web.restore(item["id"]).body)["path"].strip("/")
        if n == "taken.txt":
            m = RESTORED.match(os.path.basename(back))
            need(m and m.group("stem") == "taken" and m.group("ext") == ".txt", "the restored name is %s" % back)
            g.E.wrote(back, had[p(n)])
        else:
            need(back == p(n), "%s came back as %s" % (n, back))
            for f, h in had.items():
                if f == p(n) or f.startswith(p(n) + "/"):
                    g.E.wrote(f, h)
    g.settle()
    g.info("deleted on the desktop, restored on the web: back everywhere, one under its restored name, a folder whole")

    # An older version restored. Times far apart, or Hearth thins them
    # (history.go, expireVersions: one a minute in the first hour).
    now = int(time.time())
    v1, v2 = g.new(), g.new()
    g.web_put(p("v.txt"), v1, mtime=now - 3 * 3600)
    g.web_put(p("v.txt"), v2, mtime=now - 2 * 3600)
    g.settle()
    v3 = g.write(B, p("v.txt"), g.new())
    g.settle()
    kept = web.versions(p("v.txt"))
    need(sha(v1) in kept and sha(v2) in kept, "Hearth keeps not both earlier contents as versions (%d kept)" % len(kept))
    web.restore_version(p("v.txt"), kept[sha(v1)])
    g.E.wrote(p("v.txt"), sha(v1))
    g.settle()
    # restore.go: "the present content becomes a version in the same step".
    need(v3 in web.versions(p("v.txt")), "the content replaced by the restored version is not kept as a version")
    # And while the desktop has an edit not sent: a restore is a write like
    # any other (restore.go), so sync.md 3.5 A.
    A.cmd("pause")
    mine = g.write(A, p("v.txt"), g.new(), record=False)
    web.restore_version(p("v.txt"), web.versions(p("v.txt"))[sha(v2)])
    g.E.wrote(p("v.txt"), sha(v2))
    g.copies.append((p("v.txt"), mine))
    A.cmd("resume")
    g.settle()
    g.info("an older version restored on the web: on both desktops; an unsent edit beside it is a conflict copy")

    # The trash emptied meanwhile. 6.10, "Removed from the trash for good:
    # nothing"; and sync.md 3.5 B holds whether the trash has the old one or
    # not: the unsent edit of a file deleted on Hearth is uploaded again.
    g.remove(A, p("gone.txt"))
    g.settle()
    B.cmd("pause")
    g.write(B, p("edited.txt"), g.new())
    web.delete(p("edited.txt"))
    item = web.trash_item(p("gone.txt"))
    need(item, "the file deleted on the desktop is not in the trash")
    web.empty_trash()
    need(not web.trash(), "the trash is not empty after it was emptied")
    B.cmd("resume")
    g.settle()
    web.restore(item["id"], ok=(404,))  # restore.go: gone from the trash, ErrNotFound
    g.settle()
    g.info("trash emptied: the deleted file stays away, the file with an unsent edit is back with the edit")


def case_names(g):
    T, A, B, web = g.top, g.A, g.B, g.web
    p = lambda n: T + "/" + n  # noqa: E731
    g.begin()
    nfc, nfd = "caf\u00e9 \u00fc.txt", "cafe\u0301 u\u0308.txt"
    # sync-api.md 13: up to 250 bytes; "any case of letters; leading and
    # trailing spaces and dots; < > : \" | ? *; CON, NUL ...; names that
    # begin with a dot or a dash; emoji" are all accepted and kept as sent.
    names = ["L" * 246 + ".txt", "\U0001f600" * 61 + ".txt", "trailing dot.", "trailing space ", " leading space",
             "\U0001f469\u200d\U0001f4bb party \U0001f389.txt", nfc, "Report.txt", "report.txt", "REPORT.TXT",
             "CON", "a<b>c:d|e?f*.txt", "-dash", ".dot", "quote\"'%41&#.txt", "..two"]
    for n in names:
        g.web_put(p(n), g.new())
    for d in ("folder dot.", "folder space ", "\U0001f4c1 \u00e9", "Case", "case"):
        g.web_mkdir(p(d))
        g.web_put(p(d) + "/in.txt", g.new())
    # Over 250 bytes: files.go, CleanUserPath and ValidName: "Not a valid
    # name or path" (ErrInvalid).
    a = web.put(p("x" * 251), b"x", ok=(400, 422))
    need(b"invalid_path" in a.body, "a name of 251 bytes was refused for another reason")
    # Both accent forms are one name on Hearth: 13, "WebDAV and the web API
    # keep normalising silently"; so the other form is taken.
    a = web.put(p(nfd), b"other form", overwrite=False, ok=(200, 201, 409, 412))
    need(a.status in (409, 412), "the decomposed form of a name that is there was taken as another name")
    # This volume tells case apart (sync.md 3.8, ext4, btrfs, xfs): all are
    # synced, none is listed.
    g.settle()
    on_disk = {n for d in g.devs for n in os.listdir(os.path.join(d.root, T))}
    # sync.md 3.8: "Locally the engine writes the NFC form."
    need(all(unicodedata.is_normalized("NFC", n) for n in on_disk), "a name was not written in its composed form")
    g.info("%d hard names made on the web are on both desktops as Hearth has them" % (len(names) + 5))

    # Edited on a desktop, each goes back to the same name.
    for n in names:
        g.write(B, p(n), g.new())
    g.settle()
    # A name made on the desktop in the decomposed form: 3.8, "uploaded under
    # its NFC name; the local file is not renamed".
    other = "na\u00efve \u00e5.txt"
    raw = unicodedata.normalize("NFD", other)
    g.write(A, p(raw), g.new())
    g.settle()
    need(raw in os.listdir(os.path.join(A.root, T)), "the desktop's own file was renamed to the composed form")
    need(other in os.listdir(os.path.join(B.root, T)), "the other desktop has not the composed name")
    # Case alone changed on the web: 13, "an ordinary rename".
    web.move(p("Report.txt"), p("RePort.txt"))
    g.E.moved(p("Report.txt"), p("RePort.txt"))
    # A conflict in the longest name: 3.5.1, "the stem is shortened, never
    # the extension or the marker".
    A.cmd("pause")
    for n in (names[0], names[1], "trailing dot.", nfc):
        h = g.write(A, p(n), g.new(), record=False)
        g.copies.append((p(n), h))
        g.web_put(p(n), g.new())
    A.cmd("resume")
    _, hearth = g.settle()
    need(all(len(os.path.basename(x).encode()) <= 250 for x in hearth[0]), "a conflict copy's name is over 250 bytes")
    g.info("edited, renamed in case alone, and in conflict: every name holds")


def case_many(g):
    T, A, B, web = g.top, g.A, g.B, g.web
    folders, each = g.args.many_folders, g.args.many_each
    g.web_mkdir(T)
    ids = [web.mkdir(T + "/f%02d" % i)["id"] for i in range(folders)]
    for i in range(folders):
        g.E.made_folder(T + "/f%02d" % i)
    g.up()
    g.settle()
    where = {i: T + "/f%02d" % i for i in range(folders)}
    sent = collections.defaultdict(dict)
    again = [0]
    until = time.time() + 1200
    lock = threading.Lock()

    def one(job):
        """One file sent by a person who has the folder open. Where the
        folder was renamed meanwhile, the web answers that it is not there;
        the page is loaded again (files-by-id) and the file sent again."""
        i, k = job
        with lock:
            data = g.new(300 + (i * 31 + k * 7) % 1700)
        name = "m%03d.txt" % k
        while True:
            a = web.put(where[i] + "/" + name, data, ok=(200, 201, 404, 409))
            if a.status < 300:
                with lock:
                    sent[i][name] = sha(data)
                return
            need(time.time() < until, "the folder of %s could not be found again" % name)
            with lock:
                again[0] += 1
            where[i] = web.json("GET", "/files/by-id/%d" % ids[i])["path"].strip("/")
            time.sleep(0.1)

    # Spread over all folders, as when many are dropped at once.
    jobs = [(i, k) for k in range(each) for i in range(folders)]
    t0 = time.time()
    with concurrent.futures.ThreadPoolExecutor(8) as pool:
        going = [pool.submit(one, j) for j in jobs]
        # Two desktops' worth of renames, each folder once, while it fills:
        # spread over the first four fifths of the uploads.
        for i in range(folders):
            g.wait("the uploads to go on", lambda: sum(f.done() for f in going) >= len(jobs) * i * 4 // (5 * folders), 600, 0.05)
            dev = A if i % 3 else B
            g.rename(dev, T + "/f%02d" % i, T + "/renamed %02d \u00e9" % i)
        busy = sum(not f.done() for f in going)
        for f in going:
            f.result()
    g.info("%d files sent in %.0f s; %d were still to go when the last folder was renamed; %d sent again because their folder had moved"
           % (len(jobs), time.time() - t0, busy, again[0]))
    # sync.md 3.5, folders move/none: "move on Hearth"; and a folder keeps
    # its id, so a file the web put into it is in it under its new name.
    for i in range(folders):
        for name, h in sent[i].items():
            g.E.wrote(T + "/renamed %02d \u00e9/%s" % (i, name), h)
    t1 = time.time()
    g.settle(timeout=max(1200, g.args.settle_timeout))
    g.info("level %.0f s after the last upload: %d files in %d renamed folders everywhere" % (time.time() - t1, len(jobs), folders))


def case_restart(g):
    T, A, B, web = g.top, g.A, g.B, g.web
    p = lambda n: T + "/" + n  # noqa: E731
    size = g.args.restart_mib
    g.begin()
    # Three transfers when the server goes: one going up from A, one coming
    # down to both, one going up through the web.
    down, up, third = g.maker(size), g.maker(size), g.maker(size)
    src = os.path.join(g.work, "source.bin")
    up.write(src)
    third.sha()
    # README, `limits`: slow enough (45 s) that all are still under way.
    kib = str(max(1024, size * 1024 // 45))
    for d in g.devs:
        d.cmd("limits", "--upload", kib, "--download", kib)
    web.upload(p("down.bin"), down)
    g.E.wrote(p("down.bin"), down.sha())
    os.rename(src, os.path.join(A.root, p("up.bin")))
    g.E.wrote(p("up.bin"), up.sha())
    half, go_on = threading.Event(), threading.Event()
    total = third.chunks()

    def hold(n):
        if n >= total // 2 and not half.is_set():
            half.set()
            go_on.wait(120)

    small = [p("small%02d.txt" % i) for i in range(30)]
    with concurrent.futures.ThreadPoolExecutor(1) as pool:
        # sync-api.md 14.5: after a restart "a chunk is stored or absent, a
        # session is open with its stored chunks or finished".
        job = pool.submit(web.upload, p("third.bin"), third, hold, None, 900)
        g.E.wrote(p("third.bin"), third.sha())
        for s in small:
            g.write(B, s, g.new())
        half.wait(120)
        with contextlib.suppress(S.Failure):
            g.wait("transfers both ways", lambda: transfer(A, p("up.bin"), "up") and (
                transfer(A, p("down.bin"), "down") or transfer(B, p("down.bin"), "down")), 40, 0.3)
        seen = ["%s: %s of %s, %d%%" % (d.name, t["direction"], os.path.basename(t["path"]), 100 * t["done"] // max(1, t["size"]))
                for d in g.devs for t in (d.status() or {}).get("transfers", [])]
        g.info("the restart command is run now; under way: %s; the web's upload half done" % (", ".join(seen) or "nothing on the desktops"))
        if not any(": up" in s for s in seen) or not any(": down" in s for s in seen):
            g.note("the desktops had not both an upload and a download under way: give --restart-mib more for that")
        go_on.set()
        r = subprocess.run(g.args.restart_command, shell=True, capture_output=True, text=True, timeout=300)
        need(r.returncode == 0, "the restart command failed (%d): %s" % (r.returncode, r.stderr[-400:]))
        t0 = time.time()

        def alive():
            a = web.http.send("GET", "/readyz", timeout=5)  # app.go: GET /readyz
            return a.status == 200

        g.wait("Hearth to answer again", alive, 300, 1)
        g.info("Hearth answers again %.0f s after the command" % (time.time() - t0))
        for d in g.devs:
            d.cmd("limits", "--upload", "off", "--download", "off")
        job.result(timeout=1200)
    with contextlib.suppress(S.Failure, Line):
        if web.req("GET", "/files/list?path=/", ok=(200, 401)).status == 401:
            g.note("the web's sign-in did not outlast the restart; signed in again")
            web.sign_in()
    # 14.5: "Nothing half done is ever visible", "Every change that was
    # answered is in the feed after the restart (F9)"; a lost answer is
    # repeated or asked after (8.5). So everything arrives, whole.
    g.settle(timeout=max(1200, g.args.settle_timeout))
    g.info("everything arrived after the restart")


CASES = collections.OrderedDict([
    ("web-edit", case_web_edit), ("web-rename", case_web_rename), ("offline", case_offline), ("big", case_big),
    ("dav", case_dav), ("share", case_share), ("trash", case_trash), ("names", case_names), ("many", case_many),
    ("restart", case_restart)])
NOT_BY_DEFAULT = {"restart"}


# ----- the run -------------------------------------------------------------


class Run:
    def __init__(self, args):
        self.args = args
        self.acts_to = lambda text: None
        self.left_out = []  # what failed cases left in account 1's files
        self.failed, self.passed = [], []
        act = lambda text: self.acts_to(text)  # noqa: E731
        Person = make_person(S.Web)
        self.Desktop = make_desktop(S.Device)
        people = []
        for n, (user, file) in enumerate(((args.user, args.password_file), (args.user2, args.password_file2)), 1):
            with open(file) as f:
                password = f.read().rstrip("\r\n")
            SECRETS.add(password)
            people.append(Person(args.url, user, password, "web%d" % n, act))
        self.web, self.web2 = people
        for who in people:
            who.username = self.sign_in(who)
        if self.web.username.lower() == self.web2.username.lower():
            raise Refused("--user and --user2 are the same account")
        for who in people:
            self.must_be_empty(who)
        self.work = os.path.join(os.path.abspath(args.work), "together-%d" % os.getpid())
        # sun_path holds 107 bytes: the client's control.sock lies deepest.
        if len(os.path.join(self.work, "web-rename", "A-home", "control.sock").encode()) > 103:
            raise Refused("--work is too long a path for the client's control socket; give a shorter one")
        os.mkdir(self.work, 0o700)

    @staticmethod
    def sign_in(who):
        try:
            who.sign_in()
            # files.go answers only a whole sign-in (no second step open).
            who.list("")
            return who.json("GET", "/auth/me")["user"]["username"]
        except urllib.error.HTTPError as e:
            raise Refused("sign-in of %s refused: %d" % (who.user, e.code)) from None
        except OSError as e:
            raise Refused("Hearth does not answer at %s: %s" % (who.url, e)) from None
        except KeyError:
            return who.user

    @staticmethod
    def must_be_empty(who):
        """Empty: nothing but the empty folders every new account gets
        (internal/starterfolders), no trash, nothing shared with it."""
        files, folders = [], []
        for c in who.list(""):
            (folders if c["isDir"] else files).append(c["path"])
        for f in folders:
            files += [c["path"] for c in who.list(f.strip("/"))]
        trash = [t["name"] for t in who.trash()]
        shared = who.json("GET", "/shares/with-me")["shares"] or []
        if files or trash or shared:
            raise Refused("the account %s is not empty (%d things in its folders, %d in the trash, %d shared with it): "
                          "make a new one for this run" % (who.user, len(files), len(trash), len(shared)))

    def one(self, name):
        say("CASE %s" % name)
        t0 = time.time()
        g = Ground(self, name)
        try:
            CASES[name](g)
            say("PASS %s (%.0f s%s)" % (name, time.time() - t0, ", %d notes" % g.notes if g.notes else ""))
            self.passed.append(name)
            good = True
        except (S.Failure, Line) as e:
            say("FAIL %s after %.0f s: %s" % (name, time.time() - t0, e))
            good = False
        except Exception:  # noqa: BLE001  (an error of the script fails the case too)
            say("FAIL %s after %.0f s: an error of this script:\n%s" % (name, time.time() - t0, traceback.format_exc()))
            good = False
        except BaseException:
            g.down()
            raise
        if not good:
            self.failed.append(name)
            g.evidence()
        g.down()
        if good and not self.args.keep:
            self.clear(g)
        else:
            say("  left in place: %s (devices stopped, still connected) and %s* in the accounts" % (g.work, g.top))
            with contextlib.suppress(Exception):
                self.left_out += [c["path"].strip("/") for c in self.web.list("") if c["path"].strip("/").startswith(g.top)]
        self.acts_to = lambda text: None
        g.acts_file.close()

    def clear(self, g):
        """A passed case's things, and only those: its names in both
        accounts, its devices, its folder. The trash can be emptied whole:
        both accounts were empty when the run began."""
        try:
            for d in g.devs:
                if d.connected:
                    d.disconnect()
            for who in (self.web, self.web2):
                for c in who.list(""):
                    if c["path"].strip("/").startswith(g.top) and not c.get("foreign"):
                        who.delete(c["path"].lstrip("/"))
                if not self.failed:
                    who.empty_trash()
            shutil.rmtree(g.work)
        except Exception as e:  # noqa: BLE001
            say("  (clearing up after %s: %s)" % (g.name, e))

    def all(self, names):
        t0 = time.time()
        for n in names:
            self.one(n)
        say("%d passed%s; %d failed%s; %.0f s" % (len(self.passed), ": " + ", ".join(self.passed) if self.passed else "",
                                                  len(self.failed), ": " + ", ".join(self.failed) if self.failed else "", time.time() - t0))
        if not self.failed and not self.args.keep:
            with contextlib.suppress(OSError):
                os.rmdir(self.work)
        return 1 if self.failed else 0


def load_e2e(folder):
    global S
    sys.dont_write_bytecode = True  # nothing is left in that folder
    sys.path.insert(0, os.path.abspath(folder))
    import sync_e2e
    S = sync_e2e


def main():
    ap = argparse.ArgumentParser(description="hearth-sync and people in Hearth's web interface at the same time")
    ap.add_argument("--e2e", required=True, help="the folder that holds sync_e2e.py (hearth-sync's tools/e2e)")
    ap.add_argument("--url", required=True, help="Hearth's public address, exactly (http is for localhost only)")
    ap.add_argument("--user", required=True)
    ap.add_argument("--password-file", required=True)
    ap.add_argument("--user2", required=True)
    ap.add_argument("--password-file2", required=True)
    ap.add_argument("--bin", required=True, help="the built hearth-sync")
    ap.add_argument("--work", required=True, help="a folder on a disk; the script makes one of its own in it")
    ap.add_argument("--case", action="append", choices=list(CASES), help="repeatable; all but restart otherwise")
    ap.add_argument("--throwaway", action="store_true", help="the Hearth at --url, not on this machine, is a throwaway one")
    ap.add_argument("--keep", action="store_true", help="leave passed cases in place too")
    ap.add_argument("--restart-command", help="for --case restart: restarts the server, returns when told to")
    ap.add_argument("--settle-timeout", type=int, default=420)
    ap.add_argument("--big-mib", type=int, default=1536)
    ap.add_argument("--web-mib", type=int, default=1024)
    ap.add_argument("--restart-mib", type=int, default=600)
    ap.add_argument("--rename-files", type=int, default=200)
    ap.add_argument("--many-folders", type=int, default=30)
    ap.add_argument("--many-each", type=int, default=100)
    ap.add_argument("--lock-seconds", type=int, default=150)
    args = ap.parse_args()
    names = list(dict.fromkeys(args.case)) if args.case else [c for c in CASES if c not in NOT_BY_DEFAULT]
    if "restart" in names and not args.restart_command:
        ap.error("--case restart needs --restart-command")
    host = (urllib.parse.urlsplit(args.url).hostname or "").lower()
    if host not in ("localhost", "127.0.0.1", "::1") and not args.throwaway:
        ap.error("this is for a throwaway Hearth only: say --throwaway if %s is one" % host)
    args.bin = os.path.abspath(args.bin)
    args.url = args.url.rstrip("/")
    load_e2e(args.e2e)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    try:
        run = Run(args)
    except (Refused, Line, S.Failure) as e:
        say("not started: %s" % e)
        return 2
    say("working in %s; cases: %s" % (run.work, ", ".join(names)))
    return run.all(names)


if __name__ == "__main__":
    sys.exit(main())
