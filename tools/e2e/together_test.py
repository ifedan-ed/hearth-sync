#!/usr/bin/env python3
"""Tests of together.py's own comparing code, on plain folders: no Hearth,
no client.   python3 together_test.py"""
import os
import sys
import tempfile
import types
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import together as T  # noqa: E402

COPY = " (conflict e2e-A, 2027-01-02 05.00.01)"


def put(root, rel, data):
    p = os.path.join(root, rel)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "wb") as f:
        f.write(data)


class Names(unittest.TestCase):
    def test_copies(self):
        ok = [("d/a.txt", "d/a" + COPY + ".txt"), ("a.tar.gz", "a.tar" + COPY + ".gz"), ("d/notes.", "d/notes." + COPY),
              (".bashrc", ".bashrc" + COPY), ("a.txt", "a (conflict e2e-B, 2027-01-02 05.00.01 2).txt"),
              ("x" * 246 + ".txt", "x" * 207 + COPY + ".txt")]
        for original, copy in ok:
            self.assertTrue(T.is_copy_of(copy, original), copy)
        bad = [("d/a.txt", "a" + COPY + ".txt"), ("a.txt", "ab" + COPY + ".txt"), ("ab.txt", "a" + COPY + ".txt"),
               ("a.txt", "a" + COPY + ".doc"), ("a.txt", "a (conflict other, 2027-01-02 05.00.01).txt"), ("a.txt", "a.txt")]
        for original, copy in bad:
            self.assertFalse(T.is_copy_of(copy, original), copy)

    def test_restored(self):
        self.assertEqual(T.RESTORED.match("a.tar (restored 2026-11-29 14.05).gz").group("stem", "ext"), ("a.tar", ".gz"))
        self.assertIsNone(T.RESTORED.match("a.txt"))

    def test_secrets(self):
        T.SECRETS.add("p w/1")
        self.assertEqual(T.clean("x p w/1 y p%20w/1"), "x [secret] y [secret]")


class Trees(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = self.tmp.name
        put(self.root, ".hearthsync/root", b"r")
        put(self.root, "t1/a.txt", b"a")
        put(self.root, "t1/sub/cafe\u0301.txt", b"b")
        put(self.root, "t1/half.hearthtmp", b"x")
        put(self.root, "other/c.txt", b"c")
        os.symlink("a.txt", os.path.join(self.root, "t1/link"))

    def tearDown(self):
        self.tmp.cleanup()

    def test_eye_is_snapshot(self):
        eye = T.Eye(self.root)
        self.assertEqual(eye.tree(), T.S.snapshot(self.root))
        self.assertEqual(eye.tree("t1"), T.only(T.S.snapshot(self.root), "t1"))
        put(self.root, "t1/a.txt", b"z")  # the same size
        self.assertEqual(eye.tree("t1")[0]["t1/a.txt"], T.sha(b"z"))
        os.remove(os.path.join(self.root, "t1/a.txt"))
        self.assertNotIn("t1/a.txt", eye.tree("t1")[0])

    def check(self, *copies, files=None, folders=()):
        files = files if files is not None else {"t1/a.txt": T.sha(b"a"), "t1/sub/caf\u00e9.txt": T.sha(b"b")}
        return T.complaints(T.Eye(self.root).tree("t1"), files, folders, copies)

    def test_right(self):
        self.assertEqual(self.check(), [])

    def test_lost_and_altered(self):
        put(self.root, "t1/a.txt", b"other")
        self.assertIn("other content: t1/a.txt", self.check()[0])
        os.remove(os.path.join(self.root, "t1/a.txt"))
        self.assertIn("nowhere", self.check()[0])
        put(self.root, "t1/b.txt", b"a")
        got = self.check()
        self.assertEqual(len(got), 2)
        self.assertIn("its content is at ['t1/b.txt']", got[0])

    def test_folders(self):
        os.mkdir(os.path.join(self.root, "t1/extra"))
        self.assertEqual(self.check(), ["folder not expected: t1/extra"])
        self.assertEqual(self.check(folders=["t1/extra", "t1/no/deep"]), ["missing folder: t1/no", "missing folder: t1/no/deep"])

    def test_copies(self):
        want = ("t1/a.txt", T.sha(b"mine"))
        self.assertIn("no conflict copy", self.check(want)[0])
        put(self.root, "t1/a" + COPY + ".txt", b"mine")
        self.assertEqual(self.check(want), [])
        self.assertEqual(len(self.check()), 1)           # a copy nobody expects
        put(self.root, "t1/a (conflict e2e-A, 2027-01-02 05.00.01 2).txt", b"mine")
        self.assertEqual(len(self.check(want)), 1)       # one copy for each losing version
        self.assertEqual(self.check(want, want), [])
        put(self.root, "t1/a (conflict e2e-A, 2027-01-02 05.00.01 2).txt", b"half")
        self.assertEqual(len(self.check(want)), 1)


class Guard(unittest.TestCase):
    def ground(self, destroyed):
        g = T.Ground.__new__(T.Ground)
        g.name, g.destroyed, g.info = "x", destroyed, lambda text: None
        return g

    def test_guard(self):
        said = []
        d = types.SimpleNamespace(name="A", cmd=said.append)
        s = {"state": "stopped", "mass_change": [{"count": 60}, {"count": 40}]}
        self.ground(100).approve(d, s)
        self.assertEqual(said, ["approve"])
        with self.assertRaises(T.S.Failure):
            self.ground(99).approve(d, s)
        self.ground(0).approve(d, {"state": "up_to_date", "mass_change": []})
        self.assertEqual(said, ["approve"])


class Large(unittest.TestCase):
    def test_maker(self):
        m = T.Maker(7, 25 * T.MIB)
        with tempfile.TemporaryDirectory() as d:
            T.Maker(7, 25 * T.MIB).write(d + "/f")
            self.assertEqual(T.S.file_sha(d + "/f"), m.sha())
            self.assertEqual(os.path.getsize(d + "/f"), 25 * T.MIB)
        self.assertNotEqual(T.Maker(8, 25 * T.MIB).chunk(0), m.chunk(0))


if __name__ == "__main__":
    T.load_e2e(sys.argv.pop(1) if len(sys.argv) > 1 and os.path.isdir(sys.argv[1]) else os.path.dirname(os.path.abspath(__file__)))
    unittest.main()
